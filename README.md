<p align="center">
  <img src="./docs/assets/filex-mark.svg" alt="FileX Logo" width="96" />
</p>

<h1 align="center">FileX</h1>

<p align="center">
  <b>现代化、极速、轻量的本地文件搜索、应用解剖与磁盘空间透视工具</b>
</p>

<p align="center">
  <a href="https://filex.panchan.top"><img src="https://img.shields.io/badge/Website-filex.panchan.top-F6821F?style=flat-square&logo=cloudflare&logoColor=white" alt="Website" /></a>
  <a href="https://github.com/Panda2Chan/filex/releases"><img src="https://img.shields.io/github/v/release/Panda2Chan/filex?style=flat-square&color=38BDF8&label=Release" alt="Release" /></a>
  <a href="https://github.com/Panda2Chan/filex/actions"><img src="https://img.shields.io/github/actions/workflow/status/Panda2Chan/filex/ci.yml?style=flat-square&label=CI" alt="CI" /></a>
  <img src="https://img.shields.io/badge/Rust-Core_Engine-000000?style=flat-square&logo=rust" alt="Rust" />
  <img src="https://img.shields.io/badge/Tauri_2.0-React_19-24C8DB?style=flat-square&logo=tauri&logoColor=white" alt="Tauri 2.0" />
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue?style=flat-square" alt="MIT License" /></a>
</p>

<p align="center">
  🌐 <b>官方网站与在线交互演示</b>：<a href="https://filex.panchan.top"><b>https://filex.panchan.top</b></a>
</p>

<p align="center">
  把 <b>Everything（秒级索引）</b> + <b>Spotlight / Raycast（快捷键全键盘流）</b> + <b>WizTree（文件夹体积 & Treemap）</b> + <b>应用关键文件 / 卸载残留工作台</b> 融进一个 <b>~8 MB</b> 的原生桌面工具。
</p>

---

## 为什么做 FileX？

经典的 Windows Everything 极快，但在日常重度使用中依然存在几个明显痛点：

- 界面偏传统，缺少类 macOS Spotlight / Raycast 的现代悬浮命令面板与全键盘体验；
- 搜索结果里查看**文件夹汇总体积**与全盘空间占用不够直观，需要再切去 WizTree / SpaceSniffer；
- 想快速找到某个软件的**主启动 `.exe`、卸载程序、注册表键与 `AppData` 缓存目录**，往往还要切去注册表或第三方卸载器；
- 日常还经常伴随算式换算、实时预览图片/代码/日志、清理 `node_modules` / 重复大文件等高频动作。

**FileX** 使用 **Rust 核心引擎 + Tauri 2.0 + React 19 + Tailwind CSS** 从零打造，编译后桌面端主程序仅约 **7.9 MB**，静默常驻后台（macOS 隐藏 Dock 栏 + 纯色菜单栏图标，Windows 隐藏任务栏 + 系统托盘），随时按下全局快捷键呼之即来。

---

## 核心特性

### 1. 极速本地检索 + Frecency 智能排序
- **Windows NTFS 零 syscall 扫描**：纯 Rust 解析 NTFS 引导扇区（BPB）、USA 扇区尾恢复、变长 Data Runs 与 `$DATA (0x80)`，顺序批量直读 `$MFT` 一次性获取文件名、父子关系与精确体积（非 NTFS 分区与 macOS 自动走多线程降级扫描）。
- **USN Journal 实时增量维护**：后台监听 `FSCTL_READ_USN_JOURNAL`，文件增删改或跨目录移动时以 `O(depth)` 增量同步全部祖先文件夹总体积。
- **类 Everything 过滤语法**：支持中文/英文子串与子序列模糊匹配，以及 `ext:exe,dll`、`type:dir`、`size:>100mb`、`path:downloads` 组合筛选（可直接按**文件夹总大小**筛选）。
- **Frecency 越用越懂你**：本地持久化打开频次、时间衰减与查询词关联权重，常用应用和文件自动排到最前。

### 2. 类 Spotlight / Raycast 全键盘悬浮体验
- **全局热键 + 多屏鼠标跟随**：默认 `Alt + Space`（macOS `Option + Space`），冲突时自动顺延并支持底栏一键换键；多屏混合 DPI 下精准跟随鼠标所在显示器弹出。
- **全键盘闭环**：`↑↓`（含 `Ctrl+P/N`）无缝贯通「直达应用 / 计算器 / 快捷指令 / 文件列表」，`Enter` 打开/启动，`Tab` 解剖应用或钻取目录空间，`⌘/Ctrl + 1/2/3` 切视图，`Esc` 清空/隐藏，并完整兼容中文输入法组合态。
- **右侧实时内容预览**：选中图片（≤6 MB）直接高清缩略预览，选中代码 / Markdown / JSON / 超大日志安全截取前 16 KB 毫秒呈现（JSON 自动格式化）。
- **内置扩展底座（`filex-extensions`）**：在主搜索框直接支持实时算式（`(3.5 + 1.5) * 12`、`20% * 500`）、存储换算（`256gb to mb`）、系统指令（`>storage` / `>apps` / `>reindex`）及应用直达。

### 3. 应用关键文件解剖 & 卸载残留工作台
- **多源聚合**：
  - **Windows**：综合 `HKLM / WOW6432Node / HKCU` Uninstall 注册表、开始菜单 `.lnk`（纯 Rust `[MS-SHLLINK]` 二进制解析器，同时发现免安装便携软件）与 `UWP / MSIX` 应用包；
  - **macOS**：自动解析 `/Applications` 与 `~/Applications` 下的 `.app` Bundle 及其关联配置/缓存目录。
- **一屏定位全部关键资产**：主启动 `.exe`、安装目录、开始菜单快捷方式、Windows 注册表 Uninstall 键路径、安装日期、标准卸载与静默卸载命令（`QuietUninstallString`），并直接复用 `FileIndex` **0ms 回填目录精确体积**。
- **卸载 + 残留清理闭环**：支持管理员启动（UAC RunAs）、二次确认拉起卸载程序，以及一键深度扫描 `AppData` / `LocalAppData` / `ProgramData` / `Temp` / `Library/Caches` 残留并安全移入系统回收站（废纸篓）。

### 4. 磁盘空间分析、Treemap 与空间杀手
- **交互式 Squarified Treemap**：零依赖平方化矩形树图，支持「分屏 / 全景树图 / 仅列表」三态切换，与排行列表双向联动高亮，点击色块逐层钻取。
- **隐形空间杀手视图**：
  - **缓存黑洞快筛**：自动识别 `node_modules`、`target`、`dist`、`.cache`、`Caches`、`Logs` 等目录并去重嵌套计费；
  - **两阶段零误报重复大文件猎手**：按大小分桶 → 首尾 8 KB 采样 → 流式标准 SHA-256 精确核验，一键算出冗余可省空间并安全移入回收站；
  - **全盘 Top 大文件排行**。

---

## 仓库分层架构

```text
filex/
├── crates/
│   ├── filex-protocol/      # 前后端与跨进程 IPC 共享协议（搜索/体积/应用/预览/去重/扩展）
│   ├── filex-ipc/           # 跨进程传输层（Windows Named Pipe / Unix Socket，4B 长度前缀 JSON 帧）
│   ├── filex-core-index/    # 紧凑内存目录树、NTFS $MFT 解析器、USN 实时监听、Frecency、空间杀手
│   ├── filex-app-analyzer/  # 应用解剖（Windows 注册表 + .lnk 解析器 + UWP/MSIX + 残留扫描 / macOS）
│   ├── filex-extensions/    # 统一 CommandProvider 扩展底座（计算器、存储换算、指令、应用直达）
│   └── filex-cli/           # 命令行引擎工具（scan / search / storage / apps）
└── apps/
    ├── filex-service/       # 后台常驻索引服务 & Windows Service (SCM) 托管（免 UAC 弹窗）
    ├── filex-desktop/       # Tauri 2.0 + React 19 + TypeScript + Tailwind CSS v4 桌面端（内置自动更新）
    └── filex-web/           # 官方落地页与在线交互演示网站（https://filex.panchan.top）
```

---

## 快速开始

### 直接下载安装包

前往官网 **[https://filex.panchan.top](https://filex.panchan.top)**（自动同步最新版本直链）或 [GitHub Releases](https://github.com/Panda2Chan/filex/releases) 下载对应平台的预构建安装包：
- **Windows**：`.msi` / `.exe` 桌面安装器，以及包含 `filex-service.exe` 与 `filex.exe` 的便携包；
- **macOS (Apple Silicon)**：`.dmg` 桌面镜像与 CLI/服务包。

### Windows 启用免 UAC 全盘 `$MFT` 秒扫服务（推荐）

Windows 桌面安装包已内置 `filex-service.exe`，打开 **FileX 设置 → 索引与后台** 点击 **「一键启用 Windows 极速全盘服务」**（仅需确认一次 UAC）即可注册并启动 `FileXIndexService`；卸载 FileX 时安装器会自动停止并删除该服务，不留任何系统痕迹。

如需命令行手动管理，也可以管理员身份执行：

```powershell
filex-service.exe install
```

### macOS 开源未公证版本首次打开指引

由于开源构建未配备 Apple 付费开发者公证证书，通过浏览器下载并拖入 `/Applications` 后，首次打开若系统提示「无法验证开发者」或「已损坏，无法打开」，执行以下任一方式即可放行：

1. 在终端移除浏览器下载隔离属性（推荐，一次生效）：
   ```bash
   xattr -cr /Applications/FileX.app
   ```
2. 或打开「系统设置 → 隐私与安全性」，在底部找到 `FileX` 并点击 **仍要打开**。

### 从源码构建与开发

环境要求：Rust 1.85+、Node.js 22+、`pnpm` 10+。

```bash
# 1. 运行全部核心 crate 单元测试（27 项单测）
cargo test --workspace --exclude filex-desktop

# 2. 使用命令行工具体验核心索引与体积聚合
cargo run -p filex-cli -- scan .
cargo run -p filex-cli -- search . "type:dir size:>1mb" --sort size
cargo run -p filex-cli -- storage .
cargo run -p filex-cli -- apps

# 3. 启动桌面悬浮窗开发模式
cd apps/filex-desktop
pnpm install
pnpm tauri dev
```

---

## 快捷键速查

| 快捷键 | 说明 |
| --- | --- |
| `Alt + Space`（macOS `Option + Space`） | 全局唤起 / 隐藏悬浮窗（点击底栏热键可一键切换） |
| `↑` / `↓` 或 `Ctrl + P / N` | 在直达应用、计算结果、文件列表或目录子项间导航 |
| `Enter` | 打开文件 / 启动应用 / 钻取目录 / 复制计算结果 |
| `Tab` | 直达应用跳关键文件解剖 / 目录跳空间钻取 / 文件在系统目录定位 |
| `⌘ / Ctrl + 1 / 2 / 3` | 快速切换「全局搜索 / 应用关键文件 / 磁盘空间分析」 |
| `⌘ / Ctrl + Shift + C` | 复制当前选中项完整路径或计算结果 |
| `Backspace` | 在磁盘空间分析视图返回上一级目录 |
| `Esc` | 清空搜索词，再次按下隐藏悬浮窗 |

---

## 工程规范与零残留承诺

FileX 严格遵循 [工程规范与零残留标准](./docs/ENGINEERING_STANDARDS.md)：
- **纯内存索引**：不在磁盘生成大型索引数据库，关闭进程即释放内存。
- **彻底无痕卸载**：Windows NSIS 卸载时会自动停止并移除已启用的 `FileXIndexService` 服务，并默认彻底清理 `%APPDATA%\FileX`、`%LOCALAPPDATA%\com.filex.desktop`（WebView2 缓存）及临时文件，避免给用户造成磁盘负担（自动更新覆盖升级时保留用户配置）。

---

## 开源协议

本项目基于 [MIT License](./LICENSE) 开源。
