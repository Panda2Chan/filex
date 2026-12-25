//! FileX 统一命令/动作扩展框架（面向未来开源插件生态与 Pro 扩展能力）
//!
//! 任何扩展只需实现 `CommandProvider` 并注册到 `ExtensionRegistry`，即可无缝接入
//! 主搜索栏的实时推荐与键盘流操作。

pub mod calculator;

use filex_protocol::{format_bytes, ActionKind, AppKeyFileRole, CommandItem, InstalledApp};

/// 传递给各个 Provider 的只读查询上下文
pub struct CommandContext<'a> {
    pub apps: &'a [InstalledApp],
    /// 可选的 Frecency 加权回调 `(key, query_lower) -> boost_score`
    pub frecency_boost: Option<&'a (dyn Fn(&str, &str) -> u32 + Sync)>,
}

/// 可插拔命令扩展协议
pub trait CommandProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn query(&self, raw: &str, ctx: &CommandContext<'_>) -> Vec<CommandItem>;
}

/// 扩展注册中心：聚合所有内置与外部 Provider 的命中结果
pub struct ExtensionRegistry {
    providers: Vec<Box<dyn CommandProvider>>,
}

impl Default for ExtensionRegistry {
    fn default() -> Self {
        Self::with_builtins()
    }
}

impl ExtensionRegistry {
    pub fn with_builtins() -> Self {
        let mut reg = Self {
            providers: Vec::new(),
        };
        reg.register(CalculatorProvider);
        reg.register(SystemActionProvider);
        reg.register(AppQuickMatchProvider);
        reg
    }

    pub fn register<P: CommandProvider + 'static>(&mut self, provider: P) {
        self.providers.push(Box::new(provider));
    }

    pub fn query(&self, raw: &str, ctx: &CommandContext<'_>, limit: usize) -> Vec<CommandItem> {
        let mut items = Vec::new();
        for provider in &self.providers {
            items.extend(provider.query(raw, ctx));
        }
        items.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.cmp(&b.title)));
        items.truncate(limit);
        items
    }
}

/// 内置 Provider 1：实时算式与存储单位换算
pub struct CalculatorProvider;

impl CommandProvider for CalculatorProvider {
    fn id(&self) -> &'static str {
        "builtin.calculator"
    }

    fn query(&self, raw: &str, _ctx: &CommandContext<'_>) -> Vec<CommandItem> {
        let Some(calc) = calculator::evaluate_query(raw) else {
            return Vec::new();
        };
        vec![CommandItem {
            id: format!("calc:{}", calc.expression),
            provider: self.id().into(),
            title: format!("= {}", calc.formatted),
            subtitle: format!("计算结果（{}）· 回车或点击复制", calc.expression),
            badge: "计算器".into(),
            action_kind: ActionKind::CopyText,
            action_target: calc.raw_copy.clone(),
            copy_text: Some(calc.raw_copy),
            score: 1200,
        }]
    }
}

/// 内置 Provider 2：FileX 系统与视图快捷指令（支持 `>` 前缀或中英文关键词）
pub struct SystemActionProvider;

impl CommandProvider for SystemActionProvider {
    fn id(&self) -> &'static str {
        "builtin.system"
    }

    fn query(&self, raw: &str, _ctx: &CommandContext<'_>) -> Vec<CommandItem> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let is_cmd_mode = trimmed.starts_with('>');
        let q = trimmed.trim_start_matches('>').trim().to_lowercase();

        let catalog = [
            (
                "sys:storage",
                "打开磁盘空间分析（Treemap / 目录占比）",
                "查看各盘符余量与大目录体积排行",
                ActionKind::SwitchView,
                "storage",
                &["storage", "disk", "treemap", "空间", "磁盘", "体积", "大文件"][..],
            ),
            (
                "sys:apps",
                "打开应用关键文件面板",
                "一键查找软件主启动 exe、卸载程序与数据目录",
                ActionKind::SwitchView,
                "apps",
                &["apps", "app", "uninstall", "应用", "软件", "卸载", "启动文件"][..],
            ),
            (
                "sys:reindex",
                "立即重建当前索引",
                "重新扫描索引根目录并刷新全部文件夹大小",
                ActionKind::Reindex,
                "",
                &["reindex", "refresh", "scan", "重建索引", "刷新索引"][..],
            ),
            (
                "sys:pin",
                "切换悬浮窗置顶锁定",
                "锁定后点击其他窗口不会自动隐藏 FileX",
                ActionKind::TogglePin,
                "",
                &["pin", "top", "锁定", "置顶"][..],
            ),
            (
                "sys:settings",
                "打开 FileX 设置（快捷键 / 索引策略 / 窗口行为）",
                "自定义全局唤起快捷键、管理索引范围与后台静默扫描策略",
                ActionKind::SwitchView,
                "settings",
                &["settings", "config", "shortcut", "hotkey", "设置", "快捷键", "偏好"][..],
            ),
        ];

        let mut results = Vec::new();
        for (id, title, subtitle, action_kind, target, keywords) in catalog {
            let matched = if is_cmd_mode && q.is_empty() {
                true
            } else {
                keywords
                    .iter()
                    .any(|kw| kw.contains(&q) || q.contains(kw))
            };
            if matched {
                results.push(CommandItem {
                    id: id.into(),
                    provider: self.id().into(),
                    title: title.into(),
                    subtitle: subtitle.into(),
                    badge: "指令".into(),
                    action_kind,
                    action_target: target.into(),
                    copy_text: None,
                    score: if is_cmd_mode { 1100 } else { 880 },
                });
            }
        }
        results
    }
}

/// 内置 Provider 3：在全局搜索栏直接置顶匹配到的本机应用（无需切 Tab 即可直达启动或关键文件）
pub struct AppQuickMatchProvider;

impl CommandProvider for AppQuickMatchProvider {
    fn id(&self) -> &'static str {
        "builtin.app-quick"
    }

    fn query(&self, raw: &str, ctx: &CommandContext<'_>) -> Vec<CommandItem> {
        let q = raw.trim().to_lowercase();
        // 避免语法查询（如 ext:exe）或单字符输入污染推荐
        if q.len() < 2 || q.starts_with('>') || q.contains(':') {
            return Vec::new();
        }

        let mut scored: Vec<(u32, &InstalledApp, Option<&str>)> = ctx
            .apps
            .iter()
            .filter_map(|app| {
                // 若存在 key_files 且既无有效主程序、也无有效快捷方式或安装目录，则跳过已卸载残留项
                if !app.key_files.is_empty() {
                    let has_any_valid_entry = app.key_files.iter().any(|k| {
                        k.exists
                            && matches!(
                                k.role,
                                AppKeyFileRole::Executable
                                    | AppKeyFileRole::Shortcut
                                    | AppKeyFileRole::InstallDir
                            )
                    });
                    if !has_any_valid_entry {
                        return None;
                    }
                }

                let name_lower = app.name.to_lowercase();
                let base = if name_lower == q {
                    1050
                } else if name_lower.starts_with(&q) {
                    960
                } else if name_lower.contains(&q) {
                    840
                } else {
                    return None;
                };

                let launch_target = resolve_safe_launch_target(app);
                // 过滤掉既不能直达启动也没有可检视安装目录的无效条目
                if launch_target.is_none() && app.install_location.is_none() {
                    return None;
                }

                let launch_bonus = if launch_target.is_some() { 20 } else { 0 };
                let boost = ctx
                    .frecency_boost
                    .map(|f| {
                        let key = launch_target.unwrap_or(&app.name);
                        f(key, &q)
                    })
                    .unwrap_or(0);
                Some((base + launch_bonus + boost, app, launch_target))
            })
            .collect();

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.len().cmp(&b.1.name.len())));

        scored
            .into_iter()
            .take(2)
            .map(|(score, app, launch_target)| {
                let size_part = app
                    .install_size
                    .map(|s| format!(" · {}", format_bytes(s)))
                    .unwrap_or_default();
                let exe_hint = launch_target.unwrap_or("查看主程序与卸载入口");
                CommandItem {
                    id: format!("app-quick:{}", app.id),
                    provider: self.id().into(),
                    title: app.name.clone(),
                    subtitle: format!("{exe_hint}{size_part}"),
                    badge: "应用直达".into(),
                    action_kind: ActionKind::InspectApp,
                    action_target: app.name.clone(),
                    copy_text: launch_target.map(str::to_string),
                    score,
                }
            })
            .collect()
    }
}

fn is_uninstaller_or_system_exe(path: &str) -> bool {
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

fn resolve_safe_launch_target(app: &InstalledApp) -> Option<&str> {
    if let Some(exe) = app.executable_path.as_deref() {
        if !is_uninstaller_or_system_exe(exe) {
            let marked_missing = app
                .key_files
                .iter()
                .any(|k| k.role == AppKeyFileRole::Executable && k.path == exe && !k.exists);
            if !marked_missing {
                return Some(exe);
            }
        }
    }
    app.key_files
        .iter()
        .find(|k| {
            k.exists
                && matches!(k.role, AppKeyFileRole::Executable | AppKeyFileRole::Shortcut)
                && !is_uninstaller_or_system_exe(&k.path)
        })
        .map(|k| k.path.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_routes_calculator_system_and_apps() {
        let reg = ExtensionRegistry::with_builtins();
        let apps = vec![InstalledApp {
            id: "demo:code".into(),
            name: "Visual Studio Code".into(),
            publisher: Some("Microsoft".into()),
            version: Some("1.99".into()),
            install_date: Some("2025-12-01".into()),
            install_location: Some(r"C:\Apps\VSCode".into()),
            executable_path: Some(r"C:\Apps\VSCode\Code.exe".into()),
            uninstall_command: None,
            quiet_uninstall_command: None,
            uninstaller_path: None,
            registry_key_path: None,
            install_size: Some(400 * 1024 * 1024),
            is_portable: false,
            has_uninstaller: false,
            source: "test".into(),
            key_files: vec![],
        }];
        let ctx = CommandContext {
            apps: &apps,
            frecency_boost: None,
        };

        let calc_hits = reg.query("1024 * 32", &ctx, 4);
        assert_eq!(calc_hits[0].title, "= 32768");
        assert_eq!(calc_hits[0].action_kind, ActionKind::CopyText);

        let sys_hits = reg.query(">storage", &ctx, 4);
        assert_eq!(sys_hits[0].action_kind, ActionKind::SwitchView);
        assert_eq!(sys_hits[0].action_target, "storage");

        let app_hits = reg.query("visual", &ctx, 4);
        assert_eq!(app_hits[0].action_kind, ActionKind::InspectApp);
        assert_eq!(app_hits[0].title, "Visual Studio Code");
    }

    #[test]
    fn quick_match_skips_uninstaller_and_ghost_apps() {
        use filex_protocol::AppKeyFile;

        let reg = ExtensionRegistry::with_builtins();
        let apps = vec![InstalledApp {
            id: "registry:ghost".into(),
            name: "抖音直播伴侣".into(),
            publisher: Some("ByteDance".into()),
            version: None,
            install_date: None,
            install_location: Some(r"C:\Apps\LiveCompanion".into()),
            executable_path: Some(r"C:\Apps\LiveCompanion\uninstall.exe".into()),
            uninstall_command: Some(r"C:\Apps\LiveCompanion\uninstall.exe".into()),
            quiet_uninstall_command: None,
            uninstaller_path: Some(r"C:\Apps\LiveCompanion\uninstall.exe".into()),
            registry_key_path: None,
            install_size: None,
            is_portable: false,
            has_uninstaller: true,
            source: "registry-hkcu".into(),
            key_files: vec![
                AppKeyFile {
                    role: AppKeyFileRole::Executable,
                    label: "主启动程序".into(),
                    path: r"C:\Apps\LiveCompanion\uninstall.exe".into(),
                    size: None,
                    exists: false,
                    command_args: None,
                },
                AppKeyFile {
                    role: AppKeyFileRole::InstallDir,
                    label: "安装目录".into(),
                    path: r"C:\Apps\LiveCompanion".into(),
                    size: None,
                    exists: false,
                    command_args: None,
                },
            ],
        }];
        let ctx = CommandContext {
            apps: &apps,
            frecency_boost: None,
        };
        assert!(reg.query("抖音", &ctx, 4).is_empty());
    }
}
