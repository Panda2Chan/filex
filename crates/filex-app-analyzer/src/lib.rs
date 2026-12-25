pub mod lnk_parser;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows_reg;

use std::path::{Path, PathBuf};

use filex_protocol::{AppKeyFile, AppKeyFileRole, InstalledApp};

/// 解析命令行字符串，拆分为可执行路径与附加参数
///
/// 例如 `"C:\\Program Files\\App\\unins000.exe" /SILENT` -> `("C:\\Program Files\\App\\unins000.exe", Some("/SILENT"))`
pub fn split_command_line(raw: &str) -> (String, Option<String>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (String::new(), None);
    }

    if let Some(after_quote) = trimmed.strip_prefix('"') {
        if let Some(end_quote) = after_quote.find('"') {
            let exe = after_quote[..end_quote].trim().to_string();
            let rest = after_quote[end_quote + 1..].trim();
            let args = if rest.is_empty() {
                None
            } else {
                Some(rest.to_string())
            };
            return (exe, args);
        }
    }

    // 兼容未加引号但路径中包含 `.exe` 后缀的 Windows 卸载命令
    let lower = trimmed.to_lowercase();
    if let Some(exe_idx) = lower.find(".exe") {
        let split_at = exe_idx + 4;
        let exe = trimmed[..split_at].trim().to_string();
        let rest = trimmed[split_at..].trim();
        let args = if rest.is_empty() {
            None
        } else {
            Some(rest.to_string())
        };
        return (exe, args);
    }

    match trimmed.split_once(char::is_whitespace) {
        Some((exe, rest)) => {
            let rest = rest.trim();
            (
                exe.to_string(),
                if rest.is_empty() {
                    None
                } else {
                    Some(rest.to_string())
                },
            )
        }
        None => (trimmed.to_string(), None),
    }
}

/// 判断可执行文件路径是否为卸载程序或系统通用命令宿主（不应被识别为应用的主启动程序）
pub fn is_uninstaller_exe(path: &str) -> bool {
    let trimmed = path.trim().trim_matches('"');
    let file_name = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed);
    if file_name.is_empty() {
        return false;
    }
    let lower = file_name.to_lowercase();
    if matches!(
        lower.as_str(),
        "msiexec.exe"
            | "cmd.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "rundll32.exe"
            | "wscript.exe"
            | "cscript.exe"
    ) {
        return true;
    }

    let stem = lower
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(&lower);
    stem.contains("unins")
        || stem.contains("卸载")
        || stem == "remove"
        || stem.starts_with("remove_")
        || stem.starts_with("remove-")
        || stem.ends_with("_remove")
        || stem.ends_with("-remove")
}

/// 从 Windows `DisplayIcon` 中提取去掉引号和图标索引后缀（如 `,0`）后的原始文件路径
pub fn extract_icon_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    let without_index = match trimmed.rsplit_once(',') {
        Some((left, right)) if right.trim().parse::<i32>().is_ok() => left.trim().trim_matches('"'),
        _ => trimmed,
    };
    if without_index.is_empty() {
        None
    } else {
        Some(without_index.to_string())
    }
}

/// 清理 Windows `DisplayIcon` 中的图标索引后缀（例如 `C:\App\app.exe,0` -> `C:\App\app.exe`）
///
/// 若 `DisplayIcon` 指向的是卸载器（如 `Uninstall xxx.exe` / `unins000.exe`）或系统宿主，则返回 `None`，
/// 防止将卸载程序误判为应用主启动入口。
pub fn normalize_icon_executable(raw: &str) -> Option<String> {
    let path = extract_icon_path(raw)?;
    if path.to_lowercase().ends_with(".exe") && !is_uninstaller_exe(&path) {
        Some(path)
    } else {
        None
    }
}

/// 扫描本机已安装应用并聚合关键文件（主启动文件、卸载程序、安装目录、数据目录）
pub fn discover_installed_apps(query: Option<&str>) -> Vec<InstalledApp> {
    #[cfg(windows)]
    let mut apps = windows_reg::scan_windows_apps();

    #[cfg(target_os = "macos")]
    let mut apps = macos::scan_macos_apps();

    #[cfg(not(any(windows, target_os = "macos")))]
    let mut apps: Vec<InstalledApp> = Vec::new();

    if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
        let q_lower = q.to_lowercase();
        apps.retain(|app| {
            app.name.to_lowercase().contains(&q_lower)
                || app
                    .publisher
                    .as_deref()
                    .map(|p| p.to_lowercase().contains(&q_lower))
                    .unwrap_or(false)
                || app
                    .executable_path
                    .as_deref()
                    .map(|p| p.to_lowercase().contains(&q_lower))
                    .unwrap_or(false)
        });
    }

    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps
}

/// 利用外部提供的目录体积查询回调（如 `FileIndex::get_by_path`），0ms 为应用的安装目录与数据目录补齐精确总大小
pub fn enrich_apps_with_size_lookup<F>(apps: &mut [InstalledApp], lookup_dir_size: F)
where
    F: Fn(&Path) -> Option<u64>,
{
    for app in apps.iter_mut() {
        let mut install_dir_size: Option<u64> = None;
        for kf in &mut app.key_files {
            if kf.size.is_none()
                && matches!(kf.role, AppKeyFileRole::InstallDir | AppKeyFileRole::DataDir)
            {
                if let Some(sz) = lookup_dir_size(Path::new(&kf.path)) {
                    kf.size = Some(sz);
                    if kf.role == AppKeyFileRole::InstallDir {
                        install_dir_size = Some(sz);
                    }
                }
            }
        }
        if app.install_size.is_none() {
            app.install_size = install_dir_size;
        }
    }
}

/// 格式化 Windows 注册表 `InstallDate`（如 `20251225` -> `2025-12-25`）
pub fn format_install_date(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.len() == 8 && s.chars().all(|c| c.is_ascii_digit()) {
        return Some(format!("{}-{}-{}", &s[0..4], &s[4..6], &s[6..8]));
    }
    if !s.is_empty() && s.len() <= 20 {
        return Some(s.to_string());
    }
    None
}

/// 深度扫描指定应用的关联配置、缓存与卸载后残留目录，并估算每项精确体积
pub fn scan_app_residuals(
    app_name: &str,
    publisher: Option<&str>,
    install_location: Option<&str>,
) -> Vec<AppKeyFile> {
    let mut candidates: Vec<(AppKeyFileRole, String, PathBuf)> = Vec::new();
    let mut name_tokens = Vec::new();
    let trimmed = app_name.trim();
    if trimmed.len() >= 2 {
        name_tokens.push(trimmed.to_string());
        let compact = trimmed.replace(' ', "");
        if compact.len() >= 3 && compact != trimmed {
            name_tokens.push(compact);
        }
        if let Some(first) = trimmed.split_whitespace().next() {
            if first.len() >= 4 && first != trimmed {
                name_tokens.push(first.to_string());
            }
        }
    }
    if let Some(pub_name) = publisher.map(str::trim).filter(|s| s.len() >= 4) {
        if !name_tokens.iter().any(|t| t.eq_ignore_ascii_case(pub_name)) {
            name_tokens.push(pub_name.to_string());
        }
    }

    if let Some(loc) = install_location.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(loc);
        if p.exists() {
            candidates.push((AppKeyFileRole::InstallDir, "安装目录（检查残留）".into(), p));
        }
    }

    #[cfg(windows)]
    {
        let roots = [
            ("APPDATA", "Roaming 配置目录 (AppData)"),
            ("LOCALAPPDATA", "Local 缓存/数据目录"),
            ("PROGRAMDATA", "公共配置目录 (ProgramData)"),
            ("TEMP", "临时目录残留 (Temp)"),
        ];
        for (env_key, label) in roots {
            let Ok(base) = std::env::var(env_key) else {
                continue;
            };
            for tok in &name_tokens {
                let p = PathBuf::from(&base).join(tok);
                if p.exists() {
                    candidates.push((AppKeyFileRole::DataDir, label.into(), p));
                    break;
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            let lib = PathBuf::from(&home).join("Library");
            let roots = [
                (lib.join("Application Support"), "应用支持数据 (Application Support)"),
                (lib.join("Caches"), "应用缓存目录 (Caches)"),
                (lib.join("Logs"), "运行日志目录 (Logs)"),
                (lib.join("Containers"), "沙盒容器目录 (Containers)"),
                (lib.join("Preferences"), "偏好设置文件 (Preferences)"),
            ];

            for (dir, label) in roots {
                let Ok(entries) = std::fs::read_dir(&dir) else {
                    continue;
                };
                for entry in entries.flatten() {
                    let path = entry.path();
                    let fname = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or_default()
                        .to_lowercase();
                    let matched = name_tokens.iter().any(|tok| {
                        let tl = tok.to_lowercase();
                        tl.len() >= 3 && (fname == tl || fname.contains(&tl))
                    });
                    if matched {
                        candidates.push((AppKeyFileRole::DataDir, label.into(), path));
                    }
                }
            }
        }
    }

    let mut seen = std::collections::HashSet::new();
    let mut results = Vec::new();
    for (role, label, path) in candidates {
        let key = path.to_string_lossy().to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        let size = Some(estimate_path_size(&path, 0));
        results.push(AppKeyFile {
            role,
            label,
            path: path.to_string_lossy().into_owned(),
            size,
            exists: true,
            command_args: None,
        });
    }

    results.sort_by(|a, b| b.size.unwrap_or(0).cmp(&a.size.unwrap_or(0)));
    results
}

fn estimate_path_size(path: &Path, depth: usize) -> u64 {
    if depth > 6 {
        return 0;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for (idx, entry) in entries.flatten().enumerate() {
        if idx >= 800 {
            break;
        }
        total = total.saturating_add(estimate_path_size(&entry.path(), depth + 1));
    }
    total
}

/// 若路径指向 macOS `.app` 包内部 `Contents/MacOS/` 下的可执行二进制，则返回所属 `.app` 根路径
///
/// 避免直接 `open .../Foo.app/Contents/MacOS/Foo` 触发系统弹出 Terminal 命令行窗口。
pub fn macos_bundle_root_for_binary(path: &Path) -> Option<std::path::PathBuf> {
    let mut current = path.parent()?;
    let mut saw_macos_dir = false;

    while let Some(name) = current.file_name().and_then(|s| s.to_str()) {
        if !saw_macos_dir {
            if name.eq_ignore_ascii_case("MacOS") {
                saw_macos_dir = true;
            }
        } else if name.eq_ignore_ascii_case("Contents") {
            let bundle = current.parent()?;
            let is_app = bundle
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("app"))
                .unwrap_or(false);
            if is_app {
                return Some(bundle.to_path_buf());
            }
            return None;
        }
        current = current.parent()?;
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_quoted_and_unquoted_uninstall_commands() {
        let (exe, args) =
            split_command_line(r#""C:\Program Files\Demo App\unins000.exe" /SILENT"#);
        assert_eq!(exe, r"C:\Program Files\Demo App\unins000.exe");
        assert_eq!(args.as_deref(), Some("/SILENT"));

        let (exe2, args2) =
            split_command_line(r"C:\Program Files\My App\uninstall.exe --force");
        assert_eq!(exe2, r"C:\Program Files\My App\uninstall.exe");
        assert_eq!(args2.as_deref(), Some("--force"));
    }

    #[test]
    fn normalizes_display_icon_exe() {
        assert_eq!(
            normalize_icon_executable(r#""C:\Tools\Code.exe",0"#).as_deref(),
            Some(r"C:\Tools\Code.exe")
        );
        assert_eq!(normalize_icon_executable(r"C:\Tools\icon.ico"), None);
        // 卸载程序绝不应被当作主启动入口
        assert_eq!(
            normalize_icon_executable(r#""C:\Apps\Live\Uninstall 抖音直播伴侣.exe",0"#),
            None
        );
        assert_eq!(
            normalize_icon_executable(r"C:\Apps\Demo\unins000.exe,0"),
            None
        );
        assert_eq!(
            normalize_icon_executable(r"C:\Windows\System32\msiexec.exe,0"),
            None
        );
        assert!(is_uninstaller_exe(r"C:\Apps\Demo\卸载工具.exe"));
    }

    #[test]
    fn resolves_macos_app_bundle_for_inner_binary_only() {
        assert_eq!(
            macos_bundle_root_for_binary(Path::new(
                "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
            )),
            Some(std::path::PathBuf::from("/Applications/Google Chrome.app"))
        );
        // 打开 Info.plist 或 Contents 目录时不应被误改成启动应用
        assert_eq!(
            macos_bundle_root_for_binary(Path::new(
                "/Applications/Google Chrome.app/Contents/Info.plist"
            )),
            None
        );
        assert_eq!(
            macos_bundle_root_for_binary(Path::new("/usr/local/bin/rg")),
            None
        );
    }
}
