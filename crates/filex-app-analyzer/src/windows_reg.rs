#![cfg(windows)]

//! Windows 已安装应用关键文件提取器（M3 增强版）
//!
//! 聚合来源：
//! 1. 注册表 Uninstall 键（HKLM 64/32 位 + HKCU）
//! 2. 开始菜单 `.lnk` 快捷方式（使用 `lnk_parser` 反哺缺失的主启动 `.exe` 并发现绿色便携版软件）
//! 3. UWP / MSIX 应用注册表包列表（`AppModel\Repository\Packages`）
//! 4. 自动探测 `%APPDATA%` / `%LOCALAPPDATA%` / `%PROGRAMDATA%` 中的关联数据目录

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use filex_protocol::{AppKeyFile, AppKeyFileRole, InstalledApp};
use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
};

use crate::lnk_parser::parse_lnk_file;
use crate::{
    extract_icon_path, format_install_date, is_uninstaller_exe, normalize_icon_executable,
    split_command_line,
};

const UNINSTALL_PATHS: &[(HKEY, &str, &str)] = &[
    (
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        "registry-hklm",
    ),
    (
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        "registry-wow64",
    ),
    (
        HKEY_CURRENT_USER,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        "registry-hkcu",
    ),
];

pub fn scan_windows_apps() -> Vec<InstalledApp> {
    let mut apps = Vec::new();
    let mut seen_names = HashSet::new();

    for &(root_key, sub_path, source) in UNINSTALL_PATHS {
        let Some(parent_key) = open_key_read(root_key, sub_path) else {
            continue;
        };

        let mut index = 0u32;
        loop {
            let mut name_buf = [0u16; 256];
            let mut name_len = name_buf.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    parent_key,
                    index,
                    windows::core::PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    windows::core::PWSTR::null(),
                    None,
                    None,
                )
            };
            index += 1;
            if status != ERROR_SUCCESS {
                break;
            }

            let subkey_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let Some(app_key) = open_key_read(parent_key, &subkey_name) else {
                continue;
            };

            if let Some(app) = parse_uninstall_entry(app_key, sub_path, &subkey_name, source) {
                let dedup_key = app.name.to_lowercase();
                if seen_names.insert(dedup_key) {
                    apps.push(app);
                }
            }

            unsafe {
                let _ = RegCloseKey(app_key);
            }
        }

        unsafe {
            let _ = RegCloseKey(parent_key);
        }
    }

    // 2. 扫描开始菜单 .lnk 快捷方式：补齐注册表应用缺失的主启动 exe，并纳入便携版软件
    merge_start_menu_shortcuts(&mut apps, &mut seen_names);

    // 2.5 剔除已卸载但遗留在注册表中的孤立死项（安装目录、主程序、卸载器均已不存在）
    apps.retain(|app| !is_ghost_uninstalled_entry(app));

    // 3. 扫描 UWP / MSIX 应用（HKCU AppModel Repository）
    append_uwp_msix_apps(&mut apps, &mut seen_names);

    apps
}

/// 递归扫描公用与当前用户开始菜单下的 `.lnk` 快捷方式
fn merge_start_menu_shortcuts(apps: &mut Vec<InstalledApp>, seen_names: &mut HashSet<String>) {
    let mut shortcut_dirs = Vec::new();
    if let Ok(pd) = std::env::var("PROGRAMDATA") {
        shortcut_dirs.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(ad) = std::env::var("APPDATA") {
        shortcut_dirs.push(PathBuf::from(ad).join(r"Microsoft\Windows\Start Menu\Programs"));
    }

    let mut name_to_idx: HashMap<String, usize> = apps
        .iter()
        .enumerate()
        .map(|(i, a)| (a.name.to_lowercase(), i))
        .collect();

    for root in shortcut_dirs {
        collect_lnk_recursive(&root, 0, &mut |lnk_path| {
            let Some(stem) = lnk_path.file_stem().and_then(|s| s.to_str()) else {
                return;
            };
            let stem_lower = stem.to_lowercase();
            // 跳过明显是卸载/帮助文档的快捷方式，避免干扰主启动入口
            if stem_lower.contains("uninstall")
                || stem_lower.contains("卸载")
                || stem_lower.contains("readme")
                || stem_lower.contains("help")
            {
                return;
            }

            let Some(parsed) = parse_lnk_file(lnk_path) else {
                return;
            };
            let Some(target) = parsed.target_path else {
                return;
            };
            if !target.to_lowercase().ends_with(".exe") || is_uninstaller_exe(&target) {
                return;
            }
            // 跳过目标已失效的断链快捷方式（常见于已卸载软件的残留 .lnk）
            if !Path::new(&target).exists() {
                return;
            }

            // 尝试与已有注册表应用匹配（先按名称，再按安装目录匹配），反哺主 exe 与快捷方式路径
            let matched_idx = name_to_idx.get(&stem_lower).copied().or_else(|| {
                let target_parent = Path::new(&target)
                    .parent()
                    .map(|p| normalize_win_dir_key(&p.to_string_lossy()))?;
                apps.iter().position(|a| {
                    a.executable_path.is_none()
                        && a.install_location
                            .as_deref()
                            .map(|loc| normalize_win_dir_key(loc) == target_parent)
                            .unwrap_or(false)
                })
            });

            if let Some(idx) = matched_idx {
                let app = &mut apps[idx];
                if app.executable_path.is_none() {
                    app.executable_path = Some(target.clone());
                    app.key_files.insert(
                        0,
                        build_key_file(
                            AppKeyFileRole::Executable,
                            "主启动程序（来自开始菜单）",
                            &target,
                            parsed.arguments.clone(),
                        ),
                    );
                }
                let lnk_str = lnk_path.to_string_lossy().into_owned();
                if !app.key_files.iter().any(|k| k.path == lnk_str) {
                    app.key_files.push(build_key_file(
                        AppKeyFileRole::Shortcut,
                        "开始菜单快捷方式",
                        &lnk_str,
                        parsed.arguments,
                    ));
                }
                return;
            }

            // 未出现在 Uninstall 注册表的便携版软件，直接新建应用卡片
            if seen_names.insert(stem_lower.clone()) {
                let install_dir = Path::new(&target)
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned());
                let uninstaller = install_dir
                    .as_deref()
                    .and_then(|d| find_uninstaller_exe(Path::new(d)));
                let mut key_files = vec![build_key_file(
                    AppKeyFileRole::Executable,
                    "主启动程序",
                    &target,
                    parsed.arguments.clone(),
                )];
                if let Some(ref uninst) = uninstaller {
                    key_files.push(build_key_file(
                        AppKeyFileRole::Uninstaller,
                        "卸载程序",
                        uninst,
                        None,
                    ));
                }
                if let Some(ref dir) = install_dir {
                    key_files.push(build_key_file(
                        AppKeyFileRole::InstallDir,
                        "所在目录",
                        dir,
                        None,
                    ));
                }
                key_files.push(build_key_file(
                    AppKeyFileRole::Shortcut,
                    "开始菜单快捷方式",
                    &lnk_path.to_string_lossy(),
                    parsed.arguments,
                ));

                let idx = apps.len();
                let has_uninstaller = uninstaller.is_some();
                apps.push(InstalledApp {
                    id: format!("lnk:{}", lnk_path.to_string_lossy()),
                    name: stem.to_string(),
                    publisher: None,
                    version: None,
                    install_date: None,
                    install_location: install_dir,
                    executable_path: Some(target),
                    uninstall_command: uninstaller.clone(),
                    quiet_uninstall_command: None,
                    uninstaller_path: uninstaller,
                    registry_key_path: None,
                    install_size: None,
                    is_portable: true,
                    has_uninstaller,
                    source: "start-menu-lnk".into(),
                    key_files,
                });
                name_to_idx.insert(stem_lower, idx);
            }
        });
    }
}

fn collect_lnk_recursive(dir: &Path, depth: usize, on_lnk: &mut impl FnMut(&Path)) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_lnk_recursive(&path, depth + 1, on_lnk);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            .unwrap_or(false)
        {
            on_lnk(&path);
        }
    }
}

/// 扫描 HKCU AppModel 仓库识别 UWP / MSIX 应用，并提供 PowerShell 安全卸载命令
fn append_uwp_msix_apps(apps: &mut Vec<InstalledApp>, seen_names: &mut HashSet<String>) {
    let sub_path = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
    let Some(parent_key) = open_key_read(HKEY_CURRENT_USER, sub_path) else {
        return;
    };

    let mut index = 0u32;
    loop {
        let mut name_buf = [0u16; 256];
        let mut name_len = name_buf.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                parent_key,
                index,
                windows::core::PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                windows::core::PWSTR::null(),
                None,
                None,
            )
        };
        index += 1;
        if status != ERROR_SUCCESS {
            break;
        }

        let pkg_full_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        // 跳过纯运行时框架包（如 VCLibs / UI.Xaml / .NET Native）
        if pkg_full_name.contains(".VCLibs")
            || pkg_full_name.contains(".NET.Native")
            || pkg_full_name.contains("Microsoft.UI.Xaml")
            || pkg_full_name.contains("Microsoft.WindowsAppRuntime")
        {
            continue;
        }

        let Some(pkg_key) = open_key_read(parent_key, &pkg_full_name) else {
            continue;
        };
        let display_name = read_reg_string(pkg_key, "DisplayName")
            .filter(|s| !s.starts_with("@{") && !s.trim().is_empty())
            .unwrap_or_else(|| {
                pkg_full_name
                    .split('_')
                    .next()
                    .unwrap_or(&pkg_full_name)
                    .to_string()
            });
        let pkg_root = read_reg_string(pkg_key, "PackageRootFolder");
        unsafe {
            let _ = RegCloseKey(pkg_key);
        }

        if !seen_names.insert(display_name.to_lowercase()) {
            continue;
        }

        let uninstall_cmd = format!(
            "powershell.exe -NoProfile -Command \"Remove-AppxPackage -Package '{pkg_full_name}'\""
        );
        let exe_path = pkg_root
            .as_deref()
            .and_then(|d| find_primary_exe(Path::new(d), &display_name));

        let mut key_files = Vec::new();
        if let Some(ref exe) = exe_path {
            key_files.push(build_key_file(
                AppKeyFileRole::Executable,
                "主启动程序",
                exe,
                None,
            ));
        }
        key_files.push(AppKeyFile {
            role: AppKeyFileRole::Uninstaller,
            label: "PowerShell 卸载命令 (MSIX/UWP)".into(),
            path: "powershell.exe".into(),
            size: None,
            exists: true,
            command_args: Some(format!(
                "-NoProfile -Command \"Remove-AppxPackage -Package '{pkg_full_name}'\""
            )),
        });
        if let Some(ref root) = pkg_root {
            key_files.push(build_key_file(
                AppKeyFileRole::InstallDir,
                "包安装目录 (WindowsApps)",
                root,
                None,
            ));
        }

        apps.push(InstalledApp {
            id: format!("uwp:{pkg_full_name}"),
            name: display_name,
            publisher: None,
            version: pkg_full_name.split('_').nth(1).map(|s| s.to_string()),
            install_date: None,
            install_location: pkg_root,
            executable_path: exe_path,
            uninstall_command: Some(uninstall_cmd.clone()),
            quiet_uninstall_command: Some(uninstall_cmd),
            uninstaller_path: Some("powershell.exe".into()),
            registry_key_path: Some(format!("HKCU\\{sub_path}\\{pkg_full_name}")),
            install_size: None,
            is_portable: false,
            has_uninstaller: true,
            source: "uwp-msix".into(),
            key_files,
        });
    }

    unsafe {
        let _ = RegCloseKey(parent_key);
    }
}

fn parse_uninstall_entry(
    key: HKEY,
    parent_sub_path: &str,
    subkey_id: &str,
    source: &str,
) -> Option<InstalledApp> {
    let name = read_reg_string(key, "DisplayName")?.trim().to_string();
    if name.is_empty() {
        return None;
    }

    // 过滤系统补丁组件（SystemComponent = 1）
    if read_reg_dword(key, "SystemComponent") == Some(1) {
        return None;
    }

    let publisher = read_reg_string(key, "Publisher").filter(|s| !s.trim().is_empty());
    let version = read_reg_string(key, "DisplayVersion").filter(|s| !s.trim().is_empty());
    let install_date = read_reg_string(key, "InstallDate").and_then(|d| format_install_date(&d));
    let mut install_location = read_reg_string(key, "InstallLocation")
        .map(|s| expand_windows_env_vars(s.trim().trim_matches('"')))
        .filter(|s| !s.is_empty());
    let display_icon = read_reg_string(key, "DisplayIcon").map(|s| expand_windows_env_vars(&s));
    let quiet_uninstall_command = read_reg_string(key, "QuietUninstallString")
        .map(|s| expand_windows_env_vars(&s))
        .filter(|s| !s.trim().is_empty());
    let uninstall_command = read_reg_string(key, "UninstallString")
        .map(|s| expand_windows_env_vars(&s))
        .filter(|s| !s.trim().is_empty())
        .or_else(|| quiet_uninstall_command.clone());
    let hive_prefix = if source == "registry-hkcu" {
        "HKCU"
    } else {
        "HKLM"
    };
    let registry_key_path = Some(format!("{hive_prefix}\\{parent_sub_path}\\{subkey_id}"));
    // 注册表 EstimatedSize 单位为 KB
    let install_size = read_reg_dword(key, "EstimatedSize").map(|kb| kb as u64 * 1024);

    let mut executable_path = display_icon
        .as_deref()
        .and_then(normalize_icon_executable)
        .filter(|exe| Path::new(exe).exists());

    // 若 InstallLocation 缺失，尝试从 DisplayIcon（哪怕是 .ico 或卸载器）反推安装目录
    if install_location.is_none() {
        let icon_parent = executable_path
            .as_deref()
            .and_then(|p| Path::new(p).parent().map(|d| d.to_string_lossy().into_owned()))
            .or_else(|| {
                display_icon
                    .as_deref()
                    .and_then(extract_icon_path)
                    .and_then(|p| {
                        Path::new(&p)
                            .parent()
                            .map(|d| d.to_string_lossy().into_owned())
                    })
            });
        if let Some(dir) = icon_parent {
            if !is_windows_system_dir(&dir) {
                install_location = Some(dir);
            }
        }
    }

    // 若 DisplayIcon 未给出主 exe，则在安装目录下按启发式规则搜索主程序与卸载程序
    let mut uninstaller_path: Option<String> = None;
    let mut uninstaller_args: Option<String> = None;
    if let Some(ref cmd) = uninstall_command {
        let (exe, args) = split_command_line(cmd);
        if !exe.is_empty() {
            uninstaller_path = Some(exe);
            uninstaller_args = args;
        }
    }

    if let (Some(ref exe), Some(ref uninst)) = (&executable_path, &uninstaller_path) {
        if exe.eq_ignore_ascii_case(uninst) {
            executable_path = None;
        }
    }

    if let Some(ref dir) = install_location {
        let dir_path = Path::new(dir);
        if executable_path.is_none() && dir_path.is_dir() {
            executable_path = find_primary_exe(dir_path, &name);
        }
        if uninstaller_path.is_none() && dir_path.is_dir() {
            uninstaller_path = find_uninstaller_exe(dir_path);
        }
    }

    let mut key_files = Vec::new();
    if let Some(ref exe) = executable_path {
        key_files.push(build_key_file(
            AppKeyFileRole::Executable,
            "主启动程序",
            exe,
            None,
        ));
    }
    if let Some(ref uninst) = uninstaller_path {
        key_files.push(build_key_file(
            AppKeyFileRole::Uninstaller,
            "卸载程序",
            uninst,
            uninstaller_args,
        ));
    }
    if let Some(ref dir) = install_location {
        key_files.push(build_key_file(
            AppKeyFileRole::InstallDir,
            "安装目录",
            dir,
            None,
        ));
    }

    for data_dir in probe_windows_data_dirs(&name, publisher.as_deref()) {
        key_files.push(build_key_file(
            AppKeyFileRole::DataDir,
            "配置 / 缓存目录",
            &data_dir.to_string_lossy(),
            None,
        ));
    }

    let has_uninstaller = uninstaller_path.is_some() || uninstall_command.is_some();

    Some(InstalledApp {
        id: format!("{source}:{subkey_id}"),
        name,
        publisher,
        version,
        install_date,
        install_location,
        executable_path,
        uninstall_command,
        quiet_uninstall_command,
        uninstaller_path,
        registry_key_path,
        install_size,
        is_portable: false,
        has_uninstaller,
        source: source.to_string(),
        key_files,
    })
}

fn build_key_file(
    role: AppKeyFileRole,
    label: &str,
    path: &str,
    command_args: Option<String>,
) -> AppKeyFile {
    let p = Path::new(path);
    let meta = std::fs::metadata(p).ok();
    let size = meta.as_ref().and_then(|m| if m.is_file() { Some(m.len()) } else { None });
    AppKeyFile {
        role,
        label: label.to_string(),
        path: path.to_string(),
        size,
        exists: meta.is_some(),
        command_args,
    }
}

fn find_primary_exe(install_dir: &Path, app_name: &str) -> Option<String> {
    let entries = std::fs::read_dir(install_dir).ok()?;
    let app_lower = app_name.to_lowercase();
    let mut best: Option<(u32, PathBuf)> = None;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
            continue;
        };
        if !ext.eq_ignore_ascii_case("exe") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_lowercase();

        // 跳过卸载、升级、崩溃上报等辅助 exe
        if is_uninstaller_exe(&path.to_string_lossy())
            || stem.contains("unins")
            || stem.contains("setup")
            || stem.contains("update")
            || stem.contains("crash")
            || stem.contains("helper")
        {
            continue;
        }

        let mut score = 10u32;
        if app_lower.contains(&stem) || stem.contains(&app_lower) {
            score += 100;
        }
        if let Ok(meta) = entry.metadata() {
            if meta.len() > 1024 * 1024 {
                score += 20;
            }
        }
        if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
            best = Some((score, path));
        }
    }

    best.map(|(_, p)| p.to_string_lossy().into_owned())
}

fn find_uninstaller_exe(install_dir: &Path) -> Option<String> {
    let entries = std::fs::read_dir(install_dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_lowercase();
        if name.ends_with(".exe") && (name.contains("unins") || name.contains("remove")) {
            return Some(path.to_string_lossy().into_owned());
        }
    }
    None
}

fn probe_windows_data_dirs(app_name: &str, publisher: Option<&str>) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let bases = ["APPDATA", "LOCALAPPDATA", "PROGRAMDATA"];
    let mut candidates = vec![app_name.to_string()];
    if let Some(first_word) = app_name.split_whitespace().next() {
        if first_word.len() >= 3 && first_word != app_name {
            candidates.push(first_word.to_string());
        }
    }
    if let Some(pub_name) = publisher {
        if pub_name.len() >= 3 {
            candidates.push(pub_name.to_string());
        }
    }

    for env_key in bases {
        let Ok(base) = std::env::var(env_key) else {
            continue;
        };
        for cand in &candidates {
            let p = PathBuf::from(&base).join(cand);
            if p.is_dir() && !found.contains(&p) {
                found.push(p);
                break;
            }
        }
    }

    found
}

fn open_key_read(root: HKEY, sub_path: &str) -> Option<HKEY> {
    let wide = to_wide_null(sub_path);
    let mut out = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(root, PCWSTR(wide.as_ptr()), 0, KEY_READ, &mut out)
    };
    if status == ERROR_SUCCESS {
        Some(out)
    } else {
        None
    }
}

fn read_reg_string(key: HKEY, value_name: &str) -> Option<String> {
    let wide_name = to_wide_null(value_name);
    let mut value_type = REG_VALUE_TYPE(0);
    let mut byte_len = 0u32;

    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(wide_name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut byte_len),
        )
    };
    if status != ERROR_SUCCESS || byte_len == 0 {
        return None;
    }
    if value_type != REG_SZ && value_type != REG_EXPAND_SZ {
        return None;
    }

    let mut buf = vec![0u16; (byte_len as usize + 1) / 2];
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(wide_name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut byte_len),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }

    let actual_len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..actual_len]))
}

fn read_reg_dword(key: HKEY, value_name: &str) -> Option<u32> {
    let wide_name = to_wide_null(value_name);
    let mut value_type = REG_VALUE_TYPE(0);
    let mut value = 0u32;
    let mut byte_len = std::mem::size_of::<u32>() as u32;

    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(wide_name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(&mut value as *mut u32 as *mut u8),
            Some(&mut byte_len),
        )
    };
    if status == ERROR_SUCCESS && value_type == REG_DWORD {
        Some(value)
    } else {
        None
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn normalize_win_dir_key(path: &str) -> String {
    let mut s = path.trim().replace('/', "\\").to_lowercase();
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s
}

fn is_windows_system_dir(dir: &str) -> bool {
    let norm = normalize_win_dir_key(dir);
    norm.ends_with(r"\windows")
        || norm.ends_with(r"\windows\system32")
        || norm.ends_with(r"\windows\syswow64")
}

fn is_system_tool_path(path: &str) -> bool {
    let lower = Path::new(path.trim().trim_matches('"'))
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_lowercase();
    matches!(
        lower.as_str(),
        "msiexec.exe"
            | "cmd.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "rundll32.exe"
            | "wscript.exe"
            | "cscript.exe"
    )
}

/// 判断注册表项是否属于“已卸载但未删干净注册表键”的孤立幽灵项
fn is_ghost_uninstalled_entry(app: &InstalledApp) -> bool {
    if !app.source.starts_with("registry") {
        return false;
    }
    if let Some(ref exe) = app.executable_path {
        if !is_uninstaller_exe(exe) && Path::new(exe).exists() {
            return false;
        }
    }
    if app
        .key_files
        .iter()
        .any(|k| k.role == AppKeyFileRole::Shortcut && k.exists)
    {
        return false;
    }
    if let Some(ref dir) = app.install_location {
        if Path::new(dir).is_dir() {
            return false;
        }
    }
    if let Some(ref uninst) = app.uninstaller_path {
        if !is_system_tool_path(uninst) && Path::new(uninst).exists() {
            return false;
        }
    }

    if app.install_location.is_some() {
        return true;
    }
    if let Some(ref uninst) = app.uninstaller_path {
        if !is_system_tool_path(uninst) {
            return true;
        }
    }
    app.key_files.is_empty() || app.key_files.iter().all(|k| !k.exists)
}

fn expand_windows_env_vars(raw: &str) -> String {
    if !raw.contains('%') {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var_name = &after[..end];
            if !var_name.is_empty() {
                if let Ok(val) = std::env::var(var_name) {
                    out.push_str(&val);
                    rest = &after[end + 1..];
                    continue;
                }
            }
            out.push('%');
            out.push_str(var_name);
            out.push('%');
            rest = &after[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}
