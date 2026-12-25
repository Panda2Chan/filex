export const REPO_URL = 'https://github.com/Panda2Chan/filex';
export const RELEASE_TAG = 'v0.1.5';
export const RELEASE_URL = `${REPO_URL}/releases/tag/${RELEASE_TAG}`;
export const AUTHOR_URL = 'https://github.com/Panda2Chan';

export interface ReleaseAsset {
  name: string;
  label: string;
  size: string;
  recommended?: boolean;
  url: string;
  desc: string;
}

export const WINDOWS_ASSETS: ReleaseAsset[] = [
  {
    name: 'FileX_0.1.5_x64-setup.exe',
    label: 'Windows 安装器 (NSIS · x64)',
    size: '4.54 MB',
    recommended: true,
    url: `${REPO_URL}/releases/download/${RELEASE_TAG}/FileX_0.1.5_x64-setup.exe`,
    desc: '内置 filex-service 极速后台服务，支持一键启用 $MFT 秒扫、一键自动更新与零残留无痕卸载',
  },
  {
    name: 'FileX_0.1.5_x64_en-US.msi',
    label: 'Windows 安装包 (MSI · x64)',
    size: '6.65 MB',
    url: `${REPO_URL}/releases/download/${RELEASE_TAG}/FileX_0.1.5_x64_en-US.msi`,
    desc: '内置 filex-service 后台服务，适合企业组策略与标准 MSI 静默部署场景',
  },
  {
    name: 'filex-cli-service-win64.zip',
    label: '免 UAC 后台服务 + CLI 独立包',
    size: '1.76 MB',
    url: `${REPO_URL}/releases/download/${RELEASE_TAG}/filex-cli-service-win64.zip`,
    desc: '独立版 filex-service.exe 与 filex.exe，支持动态全盘发现与 NTFS $MFT 秒扫',
  },
];

export const MACOS_ASSETS: ReleaseAsset[] = [
  {
    name: 'FileX_0.1.5_aarch64.dmg',
    label: 'macOS 安装镜像 (Apple Silicon)',
    size: '4.93 MB',
    recommended: true,
    url: `${REPO_URL}/releases/download/${RELEASE_TAG}/FileX_0.1.5_aarch64.dmg`,
    desc: '原生 ARM64 · 完整 Bundle 签名 · 内置设置中心、一键自动更新与渐进式静默秒搜',
  },
  {
    name: 'filex-cli-service-macos-arm64.tar.gz',
    label: 'macOS 守护服务 + CLI 工具包',
    size: '1.53 MB',
    url: `${REPO_URL}/releases/download/${RELEASE_TAG}/filex-cli-service-macos-arm64.tar.gz`,
    desc: '支持 Unix Socket 跨进程 IPC 与实时增量同步',
  },
];

export interface DemoFile {
  id: string;
  name: string;
  path: string;
  kind: 'file' | 'dir';
  ext?: string;
  sizeBytes: number;
  sizeLabel: string;
  ratio: number;
  itemsCount?: string;
}

export const DEMO_FILES: DemoFile[] = [
  {
    id: '1',
    name: 'node_modules',
    path: 'D:\\Workspace\\filex\\apps\\filex-desktop',
    kind: 'dir',
    sizeBytes: 1_520_000_000,
    sizeLabel: '1.42 GB',
    ratio: 88,
    itemsCount: '42,180 项',
  },
  {
    id: '2',
    name: 'target',
    path: 'D:\\Workspace\\filex',
    kind: 'dir',
    sizeBytes: 1_120_000_000,
    sizeLabel: '1.05 GB',
    ratio: 74,
    itemsCount: '6,178 项',
  },
  {
    id: '3',
    name: 'Code.exe',
    path: 'C:\\Users\\PanChan\\AppData\\Local\\Programs\\VS Code',
    kind: 'file',
    ext: 'exe',
    sizeBytes: 168_420_000,
    sizeLabel: '160.6 MB',
    ratio: 42,
  },
  {
    id: '4',
    name: 'product-launch-footage.mp4',
    path: 'C:\\Users\\PanChan\\Downloads',
    kind: 'file',
    ext: 'mp4',
    sizeBytes: 428_000_000,
    sizeLabel: '408.2 MB',
    ratio: 64,
  },
  {
    id: '5',
    name: 'unins000.exe',
    path: 'C:\\Users\\PanChan\\AppData\\Local\\Programs\\VS Code',
    kind: 'file',
    ext: 'exe',
    sizeBytes: 3_420_000,
    sizeLabel: '3.26 MB',
    ratio: 8,
  },
];

export interface DemoAppProfile {
  id: string;
  name: string;
  publisher: string;
  version: string;
  installDate: string;
  platform: 'Win32' | 'MSIX / Store' | '便携版';
  totalSize: string;
  executable: string;
  installDir: string;
  registryKey?: string;
  uninstallCmd?: string;
  quietUninstallCmd?: string;
  residuals: { label: string; path: string; size: string }[];
}

export const DEMO_APP_PROFILES: DemoAppProfile[] = [
  {
    id: 'vscode',
    name: 'Visual Studio Code',
    publisher: 'Microsoft Corporation',
    version: '1.99.2',
    installDate: '2026-10-18',
    platform: 'Win32',
    totalSize: '412 MB',
    executable: 'C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe',
    installDir: 'C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code',
    registryKey:
      'HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{771FD6B0-FA20-440A}_is1',
    uninstallCmd: '"C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code\\unins000.exe" /SILENT',
    quietUninstallCmd:
      '"C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code\\unins000.exe" /VERYSILENT',
    residuals: [
      { label: 'Roaming 配置目录 (AppData)', path: 'C:\\Users\\Dev\\AppData\\Roaming\\Code', size: '1.28 GB' },
      { label: '插件扩展目录', path: 'C:\\Users\\Dev\\.vscode\\extensions', size: '684 MB' },
    ],
  },
  {
    id: 'wechat',
    name: 'WeChat 微信桌面版',
    publisher: 'Tencent Technology',
    version: '4.0.3',
    installDate: '2026-09-05',
    platform: 'Win32',
    totalSize: '586 MB',
    executable: 'C:\\Program Files\\Tencent\\WeChat\\WeChat.exe',
    installDir: 'C:\\Program Files\\Tencent\\WeChat',
    registryKey: 'HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\WeChat',
    uninstallCmd: '"C:\\Program Files\\Tencent\\WeChat\\Uninstall.exe"',
    residuals: [
      { label: '聊天媒体与缓存目录', path: 'C:\\Users\\Dev\\Documents\\WeChat Files', size: '18.4 GB' },
      { label: 'AppData 配置缓存', path: 'C:\\Users\\Dev\\AppData\\Roaming\\Tencent\\WeChat', size: '420 MB' },
    ],
  },
  {
    id: 'portable',
    name: 'WizTree Portable',
    publisher: 'Antibody Software（来自开始菜单 .lnk）',
    version: '4.24',
    installDate: '2026-11-12',
    platform: '便携版',
    totalSize: '18.6 MB',
    executable: 'D:\\Tools\\WizTree\\WizTree64.exe',
    installDir: 'D:\\Tools\\WizTree',
    residuals: [
      { label: '配置文件目录', path: 'D:\\Tools\\WizTree\\WizTree.ini', size: '24 KB' },
    ],
  },
];
