use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use filex_app_analyzer::discover_installed_apps;
use filex_core_index::{inspect_storage, SmartScanner, VolumeScanner};
use filex_protocol::{format_bytes, EntryKind, SearchQuery, SortBy};

#[derive(Debug, Parser)]
#[command(name = "filex", version, about = "FileX M1 核心引擎命令行验证工具")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliSort {
    Relevance,
    Size,
    SizeAsc,
    Modified,
    Name,
}

impl From<CliSort> for SortBy {
    fn from(value: CliSort) -> Self {
        match value {
            CliSort::Relevance => SortBy::Relevance,
            CliSort::Size => SortBy::SizeDesc,
            CliSort::SizeAsc => SortBy::SizeAsc,
            CliSort::Modified => SortBy::ModifiedDesc,
            CliSort::Name => SortBy::NameAsc,
        }
    }
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// 扫描指定路径，输出索引统计与 Top 大目录
    Scan {
        /// 要扫描的目录或 Windows 盘符（如 C:\）
        path: PathBuf,
        /// 展示体积最大的前 N 个子项
        #[arg(short, long, default_value_t = 12)]
        top: usize,
    },
    /// 扫描并执行类 Everything 语法搜索（支持 ext:/size:/type:/path:）
    Search {
        /// 要索引的根目录
        path: PathBuf,
        /// 搜索表达式（例如 `ext:rs size:>10kb` 或 `type:dir size:>50mb`）
        query: String,
        #[arg(short, long, default_value_t = 20)]
        limit: usize,
        #[arg(short, long, value_enum, default_value_t = CliSort::Relevance)]
        sort: CliSort,
        /// 启用第一阶段快速剪枝模式（暂缓展开 node_modules / target 等依赖目录）
        #[arg(long, default_value_t = false)]
        fast: bool,
    },
    /// 查看磁盘分区与目录空间占比（WizTree 风格命令行视图）
    Storage {
        /// 目标目录
        path: PathBuf,
        #[arg(short, long, default_value_t = 15)]
        limit: usize,
    },
    /// 列出已安装应用及其关键文件（主启动程序、卸载入口、安装目录、数据目录）
    Apps {
        /// 可选关键词过滤
        query: Option<String>,
        #[arg(short, long, default_value_t = 20)]
        limit: usize,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Scan { path, top } => {
            let scanner = SmartScanner;
            let index = scanner.scan_roots(&[path.clone()])?;
            let stats = index.stats();

            println!("FileX 索引扫描完成");
            println!("  扫描引擎 : {}", stats.scanner_backend);
            println!("  扫描耗时 : {} ms", stats.scan_duration_ms);
            println!(
                "  条目统计 : {} 项（文件 {} / 目录 {}）",
                stats.total_entries, stats.total_files, stats.total_dirs
            );
            println!("  聚合体积 : {}", format_bytes(stats.total_size));
            println!();

            let overview = inspect_storage(&index, None, top);
            println!("Top {top} 空间占用 ({})", overview.current_path);
            for item in overview.children {
                let kind_tag = match item.kind {
                    EntryKind::Directory => "[DIR] ",
                    EntryKind::File => "[FILE]",
                    EntryKind::Symlink => "[LINK]",
                };
                println!(
                    "  {:>9}  {:>5.1}%  {}  {}  {}",
                    format_bytes(item.size),
                    item.share_of_parent * 100.0,
                    render_bar(item.share_of_parent, 16),
                    kind_tag,
                    item.name
                );
            }
        }
        Commands::Search {
            path,
            query,
            limit,
            sort,
            fast,
        } => {
            let scanner = SmartScanner;
            let index = if fast {
                scanner.scan_roots_fast(&[path])?
            } else {
                scanner.scan_roots(&[path])?
            };
            let stats = index.stats();
            let resp = index.search(&SearchQuery {
                raw: query.clone(),
                limit,
                sort_by: sort.into(),
            });

            println!(
                "搜索 \"{}\" -> 命中 {} / {} 条（索引耗时 {} ms，查询耗时 {} us）",
                query,
                resp.total_matched,
                resp.indexed_entries,
                stats.scan_duration_ms,
                resp.elapsed_us
            );
            println!();
            for hit in resp.hits {
                let kind_tag = if hit.kind == EntryKind::Directory {
                    "DIR "
                } else {
                    "FILE"
                };
                println!(
                    "  {:>9}  {}  {}  ({})",
                    format_bytes(hit.size),
                    kind_tag,
                    hit.name,
                    hit.parent_path
                );
            }
        }
        Commands::Storage { path, limit } => {
            let scanner = SmartScanner;
            let index = scanner.scan_roots(&[path])?;
            let overview = inspect_storage(&index, None, limit);

            println!("本机磁盘概览:");
            for disk in &overview.disks {
                let used_ratio = if disk.total_bytes > 0 {
                    disk.used_bytes as f32 / disk.total_bytes as f32
                } else {
                    0.0
                };
                println!(
                    "  {:<12} {:<6} {}  {} / {} (可用 {})",
                    disk.mount_point,
                    disk.file_system,
                    render_bar(used_ratio, 14),
                    format_bytes(disk.used_bytes),
                    format_bytes(disk.total_bytes),
                    format_bytes(disk.available_bytes),
                );
            }

            println!(
                "\n目录占用明细: {} (总计 {})\n",
                overview.current_path,
                format_bytes(overview.total_size)
            );
            for item in overview.children {
                println!(
                    "  {:>9}  {:>5.1}%  {}  {}  ({} 文件)",
                    format_bytes(item.size),
                    item.share_of_parent * 100.0,
                    render_bar(item.share_of_parent, 18),
                    item.name,
                    item.file_count
                );
            }
        }
        Commands::Apps { query, limit } => {
            let apps = discover_installed_apps(query.as_deref());
            println!("发现 {} 个应用（展示前 {} 个）\n", apps.len(), limit);
            for app in apps.into_iter().take(limit) {
                println!("* {} [{}]", app.name, app.source);
                for kf in app.key_files {
                    let status = if kf.exists { "存在" } else { "缺失" };
                    println!("    - {:<14} [{}] {}", kf.label, status, kf.path);
                }
            }
        }
    }

    Ok(())
}

fn render_bar(ratio: f32, width: usize) -> String {
    let filled = ((ratio.clamp(0.0, 1.0)) * width as f32).round() as usize;
    let empty = width.saturating_sub(filled);
    format!("[{}{}]", "#".repeat(filled), ".".repeat(empty))
}
