#![cfg(target_os = "macos")]

//! macOS 应用包扫描器（用于在 macOS 开发机上本地联调 FileX 应用解剖与关键文件面板）

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use filex_protocol::{AppKeyFile, AppKeyFileRole, InstalledApp};

pub fn scan_macos_apps() -> Vec<InstalledApp> {
    let mut search_dirs = vec![PathBuf::from("/Applications")];
    if let Ok(home) = std::env::var("HOME") {
        search_dirs.push(PathBuf::from(&home).join("Applications"));
    }

    let mut apps = Vec::new();
    let mut seen = HashSet::new();

    for dir in search_dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let is_app = path
                .extension()
                .and_then(|s| s.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("app"))
                .unwrap_or(false);
            if !is_app || !path.is_dir() {
                continue;
            }

            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Unknown")
                .to_string();
            if !seen.insert(name.to_lowercase()) {
                continue;
            }

            apps.push(inspect_macos_bundle(&path, name));
        }
    }

    apps
}

fn inspect_macos_bundle(app_path: &Path, name: String) -> InstalledApp {
    let macos_bin_dir = app_path.join("Contents").join("MacOS");
    let executable_path = find_primary_macos_binary(&macos_bin_dir, &name);
    let uninstaller_path = find_bundle_uninstaller(app_path);
    let install_location = Some(app_path.to_string_lossy().into_owned());

    let mut key_files = Vec::new();
    if let Some(ref exe) = executable_path {
        let size = std::fs::metadata(exe).ok().map(|m| m.len());
        key_files.push(AppKeyFile {
            role: AppKeyFileRole::Executable,
            label: "主可执行文件".into(),
            path: exe.clone(),
            size,
            exists: true,
            command_args: None,
        });
    }

    if let Some(ref uninst) = uninstaller_path {
        let size = std::fs::metadata(uninst).ok().map(|m| m.len());
        key_files.push(AppKeyFile {
            role: AppKeyFileRole::Uninstaller,
            label: "内置卸载程序".into(),
            path: uninst.clone(),
            size,
            exists: true,
            command_args: None,
        });
    }

    key_files.push(AppKeyFile {
        role: AppKeyFileRole::InstallDir,
        label: "应用包目录".into(),
        path: app_path.to_string_lossy().into_owned(),
        size: None,
        exists: true,
        command_args: None,
    });

    if let Ok(home) = std::env::var("HOME") {
        let app_support = PathBuf::from(&home)
            .join("Library/Application Support")
            .join(&name);
        if app_support.exists() {
            key_files.push(AppKeyFile {
                role: AppKeyFileRole::DataDir,
                label: "配置 / 数据目录".into(),
                path: app_support.to_string_lossy().into_owned(),
                size: None,
                exists: true,
                command_args: None,
            });
        }
    }

    let has_uninstaller = uninstaller_path.is_some();
    let install_date = std::fs::metadata(app_path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| {
            // 简洁精确的 YYYY-MM-DD（基于 Unix 天数，避免引入 chrono 依赖）
            unix_days_to_ymd((d.as_secs() / 86_400) as i64)
        });

    InstalledApp {
        id: format!("macos:{}", app_path.to_string_lossy()),
        name,
        publisher: None,
        version: None,
        install_date,
        install_location,
        executable_path,
        uninstall_command: uninstaller_path.clone(),
        quiet_uninstall_command: None,
        uninstaller_path,
        registry_key_path: None,
        install_size: None,
        is_portable: false,
        has_uninstaller,
        source: "macos-bundle".into(),
        key_files,
    }
}

/// Howard Hinnant 算法：将自 1970-01-01 起的 Unix 天数转换为 YYYY-MM-DD
fn unix_days_to_ymd(days: i64) -> String {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}")
}

fn find_primary_macos_binary(bin_dir: &Path, app_name: &str) -> Option<String> {
    let entries = std::fs::read_dir(bin_dir).ok()?;
    let lower = app_name.to_lowercase();
    let mut fallback: Option<PathBuf> = None;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_lowercase();
        if fname == lower || fname.replace(' ', "") == lower.replace(' ', "") {
            return Some(path.to_string_lossy().into_owned());
        }
        if fallback.is_none() {
            fallback = Some(path);
        }
    }

    fallback.map(|p| p.to_string_lossy().into_owned())
}

fn find_bundle_uninstaller(app_path: &Path) -> Option<String> {
    let resources = app_path.join("Contents").join("Resources");
    let entries = std::fs::read_dir(resources).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_lowercase();
        if name.contains("uninstall") {
            return Some(path.to_string_lossy().into_owned());
        }
    }
    None
}
