import type { AssetId } from '../data/releases';
import type { Locale } from './locale';

export interface SiteMessages {
  meta: {
    htmlLang: string;
    title: string;
    description: string;
  };
  nav: {
    capabilities: string;
    apps: string;
    architecture: string;
    download: string;
    github: string;
    downloadCta: (tag: string) => string;
    switchToLabel: string;
    switchTitle: string;
  };
  hero: {
    badge: (tag: string) => string;
    headlineLine1: string;
    headlineLine2: string;
    subcopy: (winSetupSize: string) => string;
    downloadPrimary: (os: 'mac' | 'win', size: string) => string;
    viewSource: string;
    osSupportPrefix: string;
    viewAllDownloads: string;
  };
  metrics: {
    winInstallerLabel: string;
    searchLatencyLabel: string;
    macDmgLabel: string;
    rustTestsLabel: string;
  };
  capabilities: {
    title: string;
    subtitle: string;
    bento1Tag: string;
    bento1Title: string;
    bento1BodyPre: string;
    bento1BodyMid1: string;
    bento1BodyMid2: string;
    bento1BodyPost: string;
    syntaxExamples: { expr: string; result: string }[];
    bento2Tag: string;
    bento2Title: string;
    bento2Body: string;
    bento2PreviewHeader: string;
    bento3Tag: string;
    bento3Title: string;
    bento3Body: string;
    shortcuts: [string, string][];
    bento4Tag: string;
    bento4Title: string;
    bento4BodyPre: string;
    bento4BodyMid: string;
    bento4BodyPost: string;
    bento4Cards: { title: string; stat: string; note: string }[];
  };
  workbench: {
    title: string;
    subtitlePre: string;
    subtitlePost: string;
    installDate: string;
    coreSize: string;
    launch: string;
    runAsAdmin: string;
    mainExecutable: string;
    installDir: string;
    registryKey: string;
    copy: string;
    copied: string;
    uninstallEntry: string;
    quietUninstall: string;
    residualsHeader: string;
    platformPortable: string;
    appNames: Record<string, string>;
    appPublishers: Record<string, string>;
    residualLabels: Record<string, string>;
  };
  demo: {
    placeholder: string;
    liveBadge: string;
    tabs: {
      search: string;
      apps: string;
      storage: string;
    };
    engineBadge: string;
    tryLabel: string;
    resetLabel: string;
    calcSubtitle: string;
    calcBadge: string;
    noMatches: string;
    summarySize: string;
    itemsCountLabel: string;
    itemsSuffix: (count: string) => string;
    enterOpen: string;
    tabDrill: string;
    selectToPreview: string;
    appExtraData: string;
    appTags: {
      executable: string;
      uninstaller: string;
      registry: string;
      residuals: string;
    };
    storageTotal: string;
    hoverBlockHint: string;
    footerShortcuts: [string, string, string];
    ipcReady: string;
  };
  architecture: {
    title: string;
    subtitle: string;
    colScenario: string;
    colFilex: string;
    colLegacy: string;
    rows: (winSetupSize: string) => { feature: string; filex: string; legacy: string }[];
    winServiceTitle: string;
    winServiceComment1: string;
    winServiceComment2: string;
    winServiceDesc: string;
    macGatekeeperTitle: string;
    macGatekeeperDesc: string;
    copy: string;
    copied: string;
  };
  download: {
    title: (tag: string) => string;
    subtitle: string;
    allReleases: string;
    winSub: string;
    macSub: string;
    recommended: string;
    assets: Record<AssetId, { label: string; desc: string }>;
  };
  footer: {
    tagline: string;
    githubRepo: string;
    releases: string;
    issues: string;
  };
}

export const MESSAGES: Record<Locale, SiteMessages> = {
  en: {
    meta: {
      htmlLang: 'en',
      title: 'FileX — Instant Local File Search, App Workbench & Disk Treemap',
      description:
        'Open-source ~5 MB local file search & disk analyzer built with Rust + Tauri 2.0. NTFS $MFT + USN on Windows, native FSEvents on macOS, <200ms LZ4 cold-start snapshots, and zero-trace uninstall.',
    },
    nav: {
      capabilities: 'Capabilities',
      apps: 'App Workbench',
      architecture: 'Architecture',
      download: 'Download',
      github: 'GitHub',
      downloadCta: (tag) => `Download ${tag}`,
      switchToLabel: '中文',
      switchTitle: 'Switch to Chinese',
    },
    hero: {
      badge: (tag) => `${tag} Open Source · Windows & macOS`,
      headlineLine1: 'Find files, inspect apps, map disks',
      headlineLine2: 'in one keystroke.',
      subcopy: (winSetupSize) =>
        `Native local search & disk analyzer built with Rust and Tauri 2.0. Sub-200ms LZ4 snapshot cold start, native NTFS $MFT & macOS FSEvents live sync, app workbench, and Treemap — all in a ${winSetupSize} installer.`,
      downloadPrimary: (os, size) =>
        `Download for ${os === 'mac' ? 'macOS' : 'Windows'} (${size})`,
      viewSource: 'View Source',
      osSupportPrefix: 'Supports Windows 10/11 (x64) & macOS (Apple Silicon) ·',
      viewAllDownloads: 'All installers & CLI packages →',
    },
    metrics: {
      winInstallerLabel: 'Windows Installer (with service)',
      searchLatencyLabel: 'In-memory search latency (10k+ files)',
      macDmgLabel: 'macOS Apple Silicon DMG',
      rustTestsLabel: 'Cross-platform Rust core tests',
    },
    capabilities: {
      title: 'Four-layer Rust engine engineered for millisecond response',
      subtitle:
        'A compact zero-GC in-memory directory tree powers instant search, live folder size aggregation, native OS watchers, and LZ4 snapshots — unifying four fragmented utilities into one shortcut.',
      bento1Tag: 'LZ4 Instant Snapshot · NTFS $MFT + USN · macOS FSEvents',
      bento1Title: 'Cold-start in <200ms, live-synced on every file change',
      bento1BodyPre:
        'Restores compressed binary snapshots instantly on launch and silently reconciles in the background. On Windows, enable the bundled ',
      bento1BodyMid1: ' for direct NTFS ',
      bento1BodyMid2: ' & USN Journal sync; on macOS, native Apple FSEvents updates ancestors in ',
      bento1BodyPost: ' with zero elevated permissions.',
      syntaxExamples: [
        {
          expr: 'type:dir size:>100mb',
          result: 'Directories only · aggregated size > 100 MB · instant tree lookup',
        },
        {
          expr: 'ext:exe,msi path:downloads',
          result: 'Installers only · path contains downloads · ranked by Frecency',
        },
        {
          expr: '256gb to mb',
          result: 'Built-in extension engine outputs = 262144 MB · press Enter to copy',
        },
      ],
      bento2Tag: 'Frecency Ranking + Safe Live Preview',
      bento2Title: 'Gets smarter as you work, preview without opening',
      bento2Body:
        'Local time-decayed frequency boosts automatically promote your most-used files and apps, paired with safe side-pane previews for images up to 6 MB and syntax-ready text/JSON.',
      bento2PreviewHeader: 'config.json · live formatted preview',
      bento3Tag: 'Keyboard-First · Custom Hotkey Recorder · Single Instance',
      bento3Title: 'Hands on keyboard, follows your cursor across displays',
      bento3Body:
        'Unified Settings modal with preset hotkeys and custom shortcut recording, multi-monitor mixed-DPI cursor following, single-instance guard, and clean menu-bar / tray background mode.',
      shortcuts: [
        ['Alt + Space', 'Global toggle'],
        ['↑ / ↓', 'Navigate apps & files'],
        ['Enter', 'Launch / Open directly'],
        ['Tab', 'Inspect app / Drill dir'],
      ],
      bento4Tag: 'Squarified Treemap + Low-RAM Heavy Dir Summary + SHA-256 Dedup',
      bento4Title: 'Spot cache bloat & exact duplicate files at a glance',
      bento4BodyPre: 'Summarizes exact total sizes of ',
      bento4BodyMid: ' and ',
      bento4BodyPost:
        ' without stuffing millions of dependency files into RAM — while still supporting on-demand drill-down and two-phase SHA-256 duplicate detection.',
      bento4Cards: [
        { title: 'Smart Cache Summary', stat: 'Deps / Build / Logs', note: 'Exact size · on-demand drill-down' },
        { title: 'Exact SHA-256 Dedup', stat: '≥1 / 10 / 50 MB', note: 'Ranked by reclaimable space' },
        { title: 'Safe System Trash', stat: 'Two-step confirm', note: 'Blocks root deletion' },
      ],
    },
    workbench: {
      title: 'Executables, registry keys, uninstallers & leftovers — one workbench',
      subtitlePre:
        'Windows app binaries, uninstall commands, and AppData caches are scattered across half a dozen folders. FileX aggregates Uninstall registry entries, Start Menu ',
      subtitlePost: ' shortcuts, and MSIX packages into a single inspectable view.',
      installDate: 'Installed',
      coreSize: 'Core',
      launch: 'Launch',
      runAsAdmin: 'Run as Admin',
      mainExecutable: 'Main Executable',
      installDir: 'Install Directory',
      registryKey: 'Windows Uninstall Registry Key',
      copy: 'Copy',
      copied: 'Copied',
      uninstallEntry: 'Uninstall Entry (confirmation protected)',
      quietUninstall: 'Has QuietUninstallString',
      residualsHeader: 'Associated data & post-uninstall leftovers (moves safely to Trash)',
      platformPortable: 'Portable',
      appNames: {
        vscode: 'Visual Studio Code',
        wechat: 'WeChat Desktop',
        portable: 'WizTree Portable',
      },
      appPublishers: {
        vscode: 'Microsoft Corporation',
        wechat: 'Tencent Technology',
        portable: 'Antibody Software (from Start Menu .lnk)',
      },
      residualLabels: {
        vscode_roaming: 'Roaming Config (AppData)',
        vscode_ext: 'Extensions Directory',
        wechat_files: 'Chat Media & Cache Directory',
        wechat_appdata: 'AppData Config Cache',
        portable_ini: 'Configuration File',
      },
    },
    demo: {
      placeholder: 'Try typing type:dir, ext:exe, or 256gb to mb...',
      liveBadge: 'Live Demo',
      tabs: {
        search: 'Search',
        apps: 'App Workbench',
        storage: 'Disk Treemap',
      },
      engineBadge: '156 µs · NTFS $MFT / FSEvents',
      tryLabel: 'Try:',
      resetLabel: 'Reset',
      calcSubtitle: 'Instant calculation · Press Enter to copy',
      calcBadge: 'Calc',
      noMatches: 'No matching files — try one of the quick presets above',
      summarySize: 'Total size',
      itemsCountLabel: 'Contains',
      itemsSuffix: (count) => `${count} items`,
      enterOpen: 'Enter Open',
      tabDrill: 'Tab Drill',
      selectToPreview: 'Select an item on the left to preview',
      appExtraData: '412 MB + 1.96 GB app data',
      appTags: {
        executable: 'Main Executable',
        uninstaller: 'Uninstaller',
        registry: 'Uninstall Registry Key',
        residuals: 'AppData Leftover Scan',
      },
      storageTotal: 'Total 92.4 GB',
      hoverBlockHint: 'Hover any block to inspect folder share',
      footerShortcuts: ['Alt+Space Toggle', '↑↓ Select', '⌘1/2/3 Views'],
      ipcReady: 'Live Sync Ready',
    },
    architecture: {
      title: 'Why replace 4 separate desktop utilities with one',
      subtitle:
        'Everything, Raycast, WizTree, and an app uninstaller unified in one ultra-light native binary.',
      colScenario: 'Workflow',
      colFilex: 'FileX (Unified Rust + Tauri 2.0)',
      colLegacy: 'Traditional fragmented stack',
      rows: (winSetupSize) => [
        {
          feature: 'Floating launcher & modern dark UI',
          filex: 'Native keyboard-first palette + multi-monitor cursor follow',
          legacy: 'Dated Win32 table UI; requires an extra launcher app',
        },
        {
          feature: 'Live folder sizes & Treemap',
          filex: 'In-memory O(depth) updates + low-RAM heavy-dir summary & drill-down',
          legacy: 'Switch to WizTree / SpaceSniffer and rescan from scratch',
        },
        {
          feature: 'App exe / uninstaller / leftover cleanup',
          filex: 'Registry + .lnk + MSIX workbench with safe system Trash removal',
          legacy: 'Jump to Control Panel or third-party uninstaller tools',
        },
        {
          feature: 'Binary size & built-in updates',
          filex: `Rust + Tauri 2.0 — ${winSetupSize} installer with Ed25519 one-click auto-update`,
          legacy: 'Electron tools frequently weigh 80–150 MB each',
        },
        {
          feature: 'Cold start, RAM & zero-trace uninstall',
          filex: '<200ms LZ4 snapshot load, native USN/FSEvents live sync, zero-trace uninstall',
          legacy: 'Slow cold rescans, bloated RAM, or leftover services after uninstall',
        },
      ],
      winServiceTitle: 'Windows Bundled Fast Service (1-Click in Settings · Zero-Trace Uninstall)',
      winServiceComment1:
        '# Recommended: Open FileX Settings → Indexing → Enable Fast Service (1x UAC)',
      winServiceComment2: '# Or install standalone via CLI (auto-discovers all local volumes):',
      winServiceDesc:
        'Auto-discovers all local NTFS volumes and runs a silent LocalSystem Named Pipe service so FileX never triggers UAC prompts again. Automatically stopped and completely removed when uninstalling FileX.',
      macGatekeeperTitle: 'macOS First-Launch Guide (Open-Source Ad-Hoc Signed Build)',
      macGatekeeperDesc:
        'After dragging FileX.app into Applications, if macOS warns about an unverified developer, run this command to clear the quarantine flag (or click "Open Anyway" in System Settings → Privacy & Security).',
      copy: 'Copy',
      copied: 'Copied',
    },
    download: {
      title: (tag) => `Download FileX ${tag}`,
      subtitle:
        'Automatically synced with GitHub Releases. Built publicly on official GitHub Runners and open-sourced under the MIT License.',
      allReleases: 'View all releases on GitHub',
      winSub: 'Windows 10 / 11 · Native NTFS $MFT & USN Journal engine',
      macSub: 'Apple Silicon (M1–M4) · Native FSEvents live sync & clean menu bar',
      recommended: 'Recommended',
      assets: {
        'win-nsis': {
          label: 'Windows Installer (NSIS · x64)',
          desc: 'Bundled filex-service for 1-click NTFS $MFT indexing, LZ4 snapshot cold start, auto-updater & zero-trace uninstall',
        },
        'win-msi': {
          label: 'Windows Package (MSI · x64)',
          desc: 'Bundled filex-service, ideal for enterprise Group Policy and silent MSI deployments',
        },
        'win-cli': {
          label: 'Standalone Service + CLI (ZIP)',
          desc: 'Portable filex-service.exe & filex.exe with dynamic volume discovery and NTFS $MFT search',
        },
        'mac-dmg': {
          label: 'macOS Disk Image (Apple Silicon)',
          desc: 'Native ARM64 · built-in FSEvents live watcher, <200ms LZ4 snapshot cold start & one-click auto-updater',
        },
        'mac-cli': {
          label: 'macOS Daemon + CLI (tar.gz)',
          desc: 'Standalone filex-service & filex CLI with Unix Socket IPC and native FSEvents sync',
        },
      },
    },
    footer: {
      tagline: '· MIT Open Source · Built with Rust & Tauri 2.0',
      githubRepo: 'GitHub',
      releases: 'Releases',
      issues: 'Issues',
    },
  },

  zh: {
    meta: {
      htmlLang: 'zh-CN',
      title: 'FileX — 极速本地文件搜索、应用解剖与磁盘空间透视工具',
      description:
        '基于 Rust + Tauri 2.0 打造的 ~5 MB 开源本地搜索与磁盘空间分析工具。Windows 支持 NTFS $MFT + USN，macOS 原生接入 FSEvents，<200ms LZ4 快照冷启动秒开，卸载零残留。',
    },
    nav: {
      capabilities: '核心能力',
      apps: '应用解剖',
      architecture: '架构对比',
      download: '下载安装',
      github: 'GitHub',
      downloadCta: (tag) => `下载 ${tag}`,
      switchToLabel: 'EN',
      switchTitle: 'Switch to English',
    },
    hero: {
      badge: (tag) => `${tag} 开源发布 · Windows / macOS`,
      headlineLine1: '找文件、扒软件、看磁盘',
      headlineLine2: '一敲即现。',
      subcopy: (winSetupSize) =>
        `基于 Rust 与 Tauri 2.0 打造的原生桌面检索工具。LZ4 压缩快照 <200ms 冷启动秒开，融合 NTFS $MFT / macOS FSEvents 实时同步、应用解剖清理与磁盘 Treemap，安装包仅 ${winSetupSize}。`,
      downloadPrimary: (os, size) => `下载 ${os === 'mac' ? 'macOS 版' : 'Windows 版'} (${size})`,
      viewSource: '查看源码',
      osSupportPrefix: '支持 Windows 10/11 (x64) 与 macOS (Apple Silicon) ·',
      viewAllDownloads: '查看全部安装包与 CLI 服务包 →',
    },
    metrics: {
      winInstallerLabel: 'Windows 安装器（含内置后台服务）',
      searchLatencyLabel: '万级内存索引实测检索耗时',
      macDmgLabel: 'macOS Apple Silicon DMG',
      rustTestsLabel: '跨平台 Rust 核心单元测试',
    },
    capabilities: {
      title: '为毫秒级响应设计的四层 Rust 核心引擎',
      subtitle:
        '零 GC 轻量内存目录树直接承接磁盘索引、体积汇总、原生增量监听与 LZ4 快照持久化，把多个割裂的系统工具收拢为一次按键。',
      bento1Tag: 'LZ4 压缩快照秒开 · NTFS $MFT + USN · macOS FSEvents',
      bento1Title: '冷启动 <200ms 秒开，文件增删改实时同步',
      bento1BodyPre:
        '启动毫秒级恢复本地 LZ4 快照并后台静默校准。Windows 一键启用内置 ',
      bento1BodyMid1: ' 直读 NTFS ',
      bento1BodyMid2: ' 与 USN 日志；macOS 原生接入 FSEvents，文件变更沿父链 ',
      bento1BodyPost: ' 实时更新目录体积，免提权零轮询。',
      syntaxExamples: [
        {
          expr: 'type:dir size:>100mb',
          result: '仅匹配目录 · 聚合总大小 > 100 MB · 零遍历直出',
        },
        {
          expr: 'ext:exe,msi path:downloads',
          result: '筛选安装包 · 路径含 downloads · Frecency 优先置顶',
        },
        {
          expr: '256gb to mb',
          result: '内置扩展引擎即时输出 = 262144 MB · 回车复制',
        },
      ],
      bento2Tag: 'Frecency 智能习惯 + 安全内容预览',
      bento2Title: '越用越懂你，不用打开就能看清内容',
      bento2Body:
        '本地持久化频次与时间衰减权重，高频应用与文件自动置顶；右侧直接预览 6 MB 内高清图片与 16 KB 安全截断代码/JSON。',
      bento2PreviewHeader: 'config.json · 自动格式化预览',
      bento3Tag: '纯键盘闭环 · 自定义热键录制 · 单例防多开',
      bento3Title: '手不离键盘，大屏副屏指哪弹哪',
      bento3Body:
        '内置统一设置中心，支持预设直选与自定义快捷键录制并持久化保存；多屏混合 DPI 光标跟随、全局单例防重复多开，后台隐藏 Dock 与任务栏。',
      shortcuts: [
        ['Alt + Space', '全局唤起 / 隐藏'],
        ['↑ / ↓', '贯通应用与文件'],
        ['Enter', '直接启动 / 打开'],
        ['Tab', '解剖软件 / 钻取目录'],
      ],
      bento4Tag: 'Squarified Treemap + 重型目录低内存汇总 + SHA-256 去重',
      bento4Title: '一眼揪出缓存黑洞与重复大文件',
      bento4BodyPre: '后台并行汇总 ',
      bento4BodyMid: ' 与 ',
      bento4BodyPost:
        ' 的精确总体积而不把数百万依赖碎文件灌进内存，同时支持空间分析点击按需下钻，并内置两阶段 SHA-256 零误报大文件去重。',
      bento4Cards: [
        { title: '重型目录体积汇总', stat: '依赖 / 构建 / 日志', note: '极低内存 · 支持按需钻取' },
        { title: 'SHA-256 精确去重', stat: '≥1 / 10 / 50 MB', note: '按冗余空间降序排列' },
        { title: '原生安全回收站', stat: '二次确认防护', note: '硬拦截根目录误删' },
      ],
    },
    workbench: {
      title: '找启动文件、看注册表、清卸载残留，一个面板收口',
      subtitlePre:
        'Windows 软件的安装路径、卸载命令与缓存数据常年散落在五六个目录里。FileX 聚合 Uninstall 注册表、开始菜单 ',
      subtitlePost: ' 与 MSIX 仓库，一键解剖全量关键文件。',
      installDate: '安装日期',
      coreSize: '主体',
      launch: '直接启动',
      runAsAdmin: '管理员运行',
      mainExecutable: '主启动程序',
      installDir: '安装目录',
      registryKey: 'Windows 注册表 Uninstall 键',
      copy: '复制',
      copied: '已复制',
      uninstallEntry: '卸载入口（带二次确认防护）',
      quietUninstall: '含 QuietUninstallString',
      residualsHeader: '关联数据与卸载后残留扫描（移至系统回收站，可随时还原）',
      platformPortable: '便携版',
      appNames: {
        vscode: 'Visual Studio Code',
        wechat: 'WeChat 微信桌面版',
        portable: 'WizTree Portable',
      },
      appPublishers: {
        vscode: 'Microsoft Corporation',
        wechat: 'Tencent Technology',
        portable: 'Antibody Software（来自开始菜单 .lnk）',
      },
      residualLabels: {
        vscode_roaming: 'Roaming 配置目录 (AppData)',
        vscode_ext: '插件扩展目录',
        wechat_files: '聊天媒体与缓存目录',
        wechat_appdata: 'AppData 配置缓存',
        portable_ini: '配置文件目录',
      },
    },
    demo: {
      placeholder: '试着输入 type:dir、ext:exe 或 256gb to mb...',
      liveBadge: '在线试玩',
      tabs: {
        search: '全局搜索',
        apps: '应用关键文件',
        storage: '磁盘 Treemap',
      },
      engineBadge: '156 µs · NTFS $MFT / FSEvents',
      tryLabel: '点选体验:',
      resetLabel: '全部重置',
      calcSubtitle: '实时计算结果 · Enter 一键复制',
      calcBadge: '计算器',
      noMatches: '无匹配文件，试试点上方快捷演示词',
      summarySize: '汇总体积',
      itemsCountLabel: '包含条目',
      itemsSuffix: (count) => `${count} 项`,
      enterOpen: 'Enter 打开',
      tabDrill: 'Tab 钻取',
      selectToPreview: '选择左侧条目预览',
      appExtraData: '412 MB + 1.96 GB 关联数据',
      appTags: {
        executable: '主启动程序',
        uninstaller: '卸载程序',
        registry: '注册表 Uninstall 键',
        residuals: 'AppData 残留扫描',
      },
      storageTotal: '合计 92.4 GB',
      hoverBlockHint: '悬停任意色块查看目录体积占比',
      footerShortcuts: ['Alt+Space 显隐', '↑↓ 选择', '⌘1/2/3 切视图'],
      ipcReady: '实时同步就绪',
    },
    architecture: {
      title: '为什么值得用它替代 4 个分散小工具',
      subtitle: '在保持原生级轻量和极速的前提下，把高频桌面文件流整合进统一架构。',
      colScenario: '高频场景',
      colFilex: 'FileX（一体化 Rust + Tauri）',
      colLegacy: '传统分散方案',
      rows: (winSetupSize) => [
        {
          feature: '悬浮命令面板 & 现代暗色 UI',
          filex: '原生全键盘悬浮窗 + 多屏鼠标跟随',
          legacy: '传统 Win32 表格，需额外叠装启动器',
        },
        {
          feature: '文件夹实时汇总体积 & Treemap',
          filex: '内存目录树 O(depth) 增量更新 + 重型目录低内存汇总与按需下钻',
          legacy: '需再切去 WizTree / SpaceSniffer 重新扫盘',
        },
        {
          feature: '应用主 exe / 卸载程序 / 残留清理',
          filex: '注册表 + .lnk + MSIX 聚合，安全移至回收站',
          legacy: '需再切去控制面板或第三方卸载软件',
        },
        {
          feature: '安装包体积与自动更新',
          filex: `Rust + Tauri 2.0，${winSetupSize} 含内置后台服务与 Ed25519 一键更新`,
          legacy: 'Electron 类效率工具动辄 80~150 MB',
        },
        {
          feature: '冷启动秒开、低内存与零残留卸载',
          filex: 'LZ4 快照 <200ms 秒开 + Win USN / Mac FSEvents 实时监听；卸载自动清零残留',
          legacy: '每次打开重扫卡顿、内存膨胀，或卸载后残留系统服务与目录垃圾',
        },
      ],
      winServiceTitle: 'Windows 内置极速全盘服务（设置页一键启用 · 卸载零残留）',
      winServiceComment1: '# 推荐：打开 FileX 设置 → 索引与后台 → 一键启用极速服务 (仅 1 次 UAC)',
      winServiceComment2: '# 命令行独立部署（自动发现全部本地磁盘并立即启动）：',
      winServiceDesc:
        '自动发现全部本地盘符并以 LocalSystem 权限静默托管 Named Pipe 索引服务，之后普通权限启动 FileX 永不弹 UAC；卸载 FileX 时自动停止并彻底清除服务与全部配置快照。',
      macGatekeeperTitle: 'macOS 开源未公证版本首次打开指引',
      macGatekeeperDesc:
        '将 DMG 中的 FileX.app 拖入 Applications 后，如系统提示“已损坏”或“无法验证开发者”，在终端执行此行移除下载隔离属性（或在 系统设置 → 隐私与安全性 点击“仍要打开”）即可。',
      copy: '复制',
      copied: '已复制',
    },
    download: {
      title: (tag) => `下载 FileX ${tag}`,
      subtitle:
        '页面自动同步 GitHub Releases 最新版本直链，所有安装包均由官方 Runner 公开构建，MIT 协议免费开源。',
      allReleases: '前往 GitHub Releases 查看全部版本',
      winSub: '支持 Windows 10 / 11 · 原生 NTFS $MFT 与 USN 引擎',
      macSub: '支持 M1 / M2 / M3 / M4 · 原生 FSEvents 实时监听 & 纯色菜单栏',
      recommended: '推荐',
      assets: {
        'win-nsis': {
          label: 'Windows 安装器 (NSIS · x64)',
          desc: '内置 filex-service 极速后台服务，支持 $MFT 秒扫、LZ4 快照秒开、一键自动更新与零残留卸载',
        },
        'win-msi': {
          label: 'Windows 安装包 (MSI · x64)',
          desc: '内置 filex-service 后台服务，适合企业组策略与标准 MSI 静默部署场景',
        },
        'win-cli': {
          label: '免 UAC 后台服务 + CLI 独立包',
          desc: '独立版 filex-service.exe 与 filex.exe，支持动态全盘发现与 NTFS $MFT 秒扫',
        },
        'mac-dmg': {
          label: 'macOS 安装镜像 (Apple Silicon)',
          desc: '原生 ARM64 · 内置 FSEvents 实时监听、LZ4 快照 <200ms 秒开与一键自动更新',
        },
        'mac-cli': {
          label: 'macOS 守护服务 + CLI 工具包',
          desc: '支持 Unix Socket 跨进程 IPC 与原生 FSEvents 实时增量同步',
        },
      },
    },
    footer: {
      tagline: '· MIT Open Source · Built with Rust & Tauri 2.0',
      githubRepo: 'GitHub 仓库',
      releases: 'Releases',
      issues: '反馈问题',
    },
  },
};
