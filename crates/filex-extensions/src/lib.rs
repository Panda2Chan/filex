//! FileX 统一命令/动作扩展框架（面向未来开源插件生态与 Pro 扩展能力）
//!
//! 任何扩展只需实现 `CommandProvider` 并注册到 `ExtensionRegistry`，即可无缝接入
//! 主搜索栏的实时推荐与键盘流操作。

pub mod calculator;

use filex_protocol::{format_bytes, ActionKind, CommandItem, InstalledApp};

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

        let mut scored: Vec<(u32, &InstalledApp)> = ctx
            .apps
            .iter()
            .filter_map(|app| {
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
                let boost = ctx
                    .frecency_boost
                    .map(|f| {
                        let key = app
                            .executable_path
                            .as_deref()
                            .unwrap_or(&app.name);
                        f(key, &q)
                    })
                    .unwrap_or(0);
                Some((base + boost, app))
            })
            .collect();

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.len().cmp(&b.1.name.len())));

        scored
            .into_iter()
            .take(2)
            .map(|(score, app)| {
                let size_part = app
                    .install_size
                    .map(|s| format!(" · {}", format_bytes(s)))
                    .unwrap_or_default();
                let exe_hint = app
                    .executable_path
                    .as_deref()
                    .unwrap_or("查看主程序与卸载入口");
                CommandItem {
                    id: format!("app-quick:{}", app.id),
                    provider: self.id().into(),
                    title: app.name.clone(),
                    subtitle: format!("{exe_hint}{size_part}"),
                    badge: "应用直达".into(),
                    action_kind: ActionKind::InspectApp,
                    action_target: app.name.clone(),
                    copy_text: app.executable_path.clone(),
                    score,
                }
            })
            .collect()
    }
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
}
