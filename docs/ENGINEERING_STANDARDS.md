# FileX 工程规范与零残留标准

本文档定义 FileX 在安装、运行、更新与卸载全生命周期内的硬性工程标准，所有新功能、依赖与构建脚本改动必须严格遵守。

---

## 一、零残留无痕安装与彻底卸载规范（P0 强约束）

FileX 的定位是极轻、极净、零负担的本地工具，任何情况下都**不得给用户系统留下隐蔽垃圾、孤立服务、残留缓存或超大磁盘占用**。

### 1.1 磁盘写入严格白名单

除程序安装目录（`$INSTDIR`）外，FileX 仅允许在以下位置写入数据，严禁在 `C:\`、`ProgramData`、`System32`、桌面/文档或任意注册表位置写入未登记的持久文件：

| 平台 | 路径 | 用途 | 体量上限 |
| --- | --- | --- | --- |
| Windows | `%APPDATA%\FileX\settings.json` | 索引范围、快捷键、窗口偏好设置 | < 16 KB |
| Windows | `%APPDATA%\FileX\frecency.json` | 本地高频使用排序权重（最多 2000 条） | < 256 KB |
| Windows（可选） | `%APPDATA%\FileX\index.bin` | LZ4 压缩紧凑索引快照（用于冷启动 <200ms 秒开，设置页可随时关闭并立即删除） | 典型 3–15 MB |
| Windows | `%LOCALAPPDATA%\com.filex.desktop\` | Tauri / WebView2 运行缓存（系统组件产生） | 系统管理 |
| Windows（可选） | SCM 服务 `FileXIndexService` | 仅在用户主动启用“极速全盘服务”时注册，直接指向 `$INSTDIR\filex-service.exe`，**严禁**复制副本到系统目录 | 0 额外副本 |
| macOS | `~/.config/filex/settings.json` | 用户偏好设置 | < 16 KB |
| macOS | `~/.config/filex/frecency.json` | 本地高频使用排序权重 | < 256 KB |
| macOS（可选） | `~/.config/filex/index.bin` | LZ4 压缩紧凑索引快照（设置页可随时关闭并立即删除） | 典型 3–15 MB |
| macOS | `~/Library/{Caches,WebKit}/com.filex.desktop` | WKWebView 系统缓存 | 系统管理 |

### 1.2 索引内存优先与紧凑快照原则（不制造磁盘负担）

- 文件索引（`FileIndex`）采用紧凑父指针树结构**常驻内存**，**严禁**写入数百 MB 的 SQLite / 倒排索引库或无上限运行日志、崩溃转储、缩略图缓存。
- 仅在内置引擎且用户开启「持久化压缩索引快照」时，允许在用户配置目录原子写入单个 LZ4 压缩快照 `index.bin`（关闭开关时必须立即删除，卸载时随 `%APPDATA%\FileX` 一并彻底清理）；连接 Windows `filex-service` 时直接由 `$MFT` 秒级常驻内存，不重复落盘快照。

### 1.3 卸载必须彻底无痕（与自动更新严格区分）

Windows NSIS 安装器通过 `apps/filex-desktop/src-tauri/windows/hooks.nsh` 强制执行以下生命周期契约：

1. **真正卸载（`$UpdateMode != 1`）**：
   - **卸载前（`NSIS_HOOK_PREUNINSTALL`）**：
     - 检测 Windows 服务 `FileXIndexService` 是否已注册；
     - 若未注册：**零弹窗、零操作**；
     - 若已注册：自动停止并彻底删除 `FileXIndexService`（若当前非管理员则申请一次提权），确保无残留系统服务且不锁死 `$INSTDIR\filex-service.exe`。
   - **核心卸载**：删除 `$INSTDIR` 主程序目录（含 `FileX.exe`、`filex-service.exe`）、桌面与开始菜单快捷方式、注册表卸载项。
   - **卸载后（`NSIS_HOOK_POSTUNINSTALL`）**：
     - **默认无条件彻底清理**（不依赖容易被忽略的未勾选复选框）：
       - `%APPDATA%\FileX`
       - `%LOCALAPPDATA%\FileX`
       - `%APPDATA%\com.filex.desktop`
       - `%LOCALAPPDATA%\com.filex.desktop`
       - `%TEMP%\filex-*` 临时文件
2. **自动覆盖更新（`$UpdateMode == 1`）**：
   - **更新前（`NSIS_HOOK_PREUNINSTALL`）**：仅停止运行中的 `FileXIndexService` 解除文件锁，**不删除**服务注册，**不删除** `%APPDATA%\FileX` 用户配置。
   - **更新后（`NSIS_HOOK_POSTINSTALL`）**：若 `FileXIndexService` 原已注册，自动重新启动服务，做到无感升级。

### 1.4 变更自检清单（PR / 提交前必查）

- [ ] 本次改动是否新增了本地文件、缓存目录、注册表键、计划任务或系统服务？
- [ ] 若新增，是否已登记到 1.1 白名单并评估磁盘占用上限？
- [ ] `apps/filex-desktop/src-tauri/windows/hooks.nsh` 是否已覆盖对应的卸载清理逻辑，且在 `$UpdateMode == 1` 升级时不误删用户配置？
- [ ] 若新增了常驻子进程或系统服务，卸载前是否会先停止并释放文件句柄？

---

## 二、渐进式无感建索原则

- **启动秒开**：首次或重启打开时，禁止阻塞等待全盘遍历完成才开放搜索；应先在 1 秒内完成高频用户目录索引并并发加载应用列表。
- **后台静默扩展**：在用户未手动关闭的前提下，第 2 阶段自动在后台静默逐盘扫描全部本地磁盘（数据盘优先，系统盘殿后），每完成一盘立即合入搜索结果；若已启用 `filex-service`，则优先通过 NTFS `$MFT` + `USN Journal` 实现 1～2 秒全盘直出与实时增量更新。
- **低侵扰**：后台扫描不弹窗、不抢焦点、不中断用户输入，所有阶段性工作均需带代数（`generation`）防竞态校验。
