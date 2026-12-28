export const REPO_URL = 'https://github.com/Panda2Chan/filex';
export const RELEASE_TAG = 'v0.2.0';
export const RELEASE_URL = `${REPO_URL}/releases/tag/${RELEASE_TAG}`;
export const AUTHOR_URL = 'https://github.com/Panda2Chan';

export type AssetId = 'win-nsis' | 'win-msi' | 'win-cli' | 'mac-dmg' | 'mac-cli';

export interface ReleaseAsset {
  id: AssetId;
  name: string;
  size: string;
  recommended?: boolean;
  url: string;
}

export const WINDOWS_ASSETS: ReleaseAsset[] = [
  {
    id: 'win-nsis',
    name: 'FileX_0.2.0_x64-setup.exe',
    size: '4.63 MB',
    recommended: true,
    url: `${REPO_URL}/releases/download/${RELEASE_TAG}/FileX_0.2.0_x64-setup.exe`,
  },
  {
    id: 'win-msi',
    name: 'FileX_0.2.0_x64_en-US.msi',
    size: '6.77 MB',
    url: `${REPO_URL}/releases/download/${RELEASE_TAG}/FileX_0.2.0_x64_en-US.msi`,
  },
  {
    id: 'win-cli',
    name: 'filex-cli-service-win64.zip',
    size: '1.81 MB',
    url: `${REPO_URL}/releases/download/${RELEASE_TAG}/filex-cli-service-win64.zip`,
  },
];

export const MACOS_ASSETS: ReleaseAsset[] = [
  {
    id: 'mac-dmg',
    name: 'FileX_0.2.0_aarch64.dmg',
    size: '5.07 MB',
    recommended: true,
    url: `${REPO_URL}/releases/download/${RELEASE_TAG}/FileX_0.2.0_aarch64.dmg`,
  },
  {
    id: 'mac-cli',
    name: 'filex-cli-service-macos-arm64.tar.gz',
    size: '1.62 MB',
    url: `${REPO_URL}/releases/download/${RELEASE_TAG}/filex-cli-service-macos-arm64.tar.gz`,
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
  itemsCountRaw?: string;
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
    itemsCountRaw: '42,180',
  },
  {
    id: '2',
    name: 'target',
    path: 'D:\\Workspace\\filex',
    kind: 'dir',
    sizeBytes: 1_120_000_000,
    sizeLabel: '1.05 GB',
    ratio: 74,
    itemsCountRaw: '6,178',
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
  version: string;
  installDate: string;
  platform: 'Win32' | 'MSIX / Store' | 'portable';
  totalSize: string;
  executable: string;
  installDir: string;
  registryKey?: string;
  uninstallCmd?: string;
  quietUninstallCmd?: string;
  residuals: { labelKey: string; path: string; size: string }[];
}

export const DEMO_APP_PROFILES: DemoAppProfile[] = [
  {
    id: 'vscode',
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
      { labelKey: 'vscode_roaming', path: 'C:\\Users\\Dev\\AppData\\Roaming\\Code', size: '1.28 GB' },
      { labelKey: 'vscode_ext', path: 'C:\\Users\\Dev\\.vscode\\extensions', size: '684 MB' },
    ],
  },
  {
    id: 'wechat',
    version: '4.0.3',
    installDate: '2026-09-05',
    platform: 'Win32',
    totalSize: '586 MB',
    executable: 'C:\\Program Files\\Tencent\\WeChat\\WeChat.exe',
    installDir: 'C:\\Program Files\\Tencent\\WeChat',
    registryKey: 'HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\WeChat',
    uninstallCmd: '"C:\\Program Files\\Tencent\\WeChat\\Uninstall.exe"',
    residuals: [
      { labelKey: 'wechat_files', path: 'C:\\Users\\Dev\\Documents\\WeChat Files', size: '18.4 GB' },
      { labelKey: 'wechat_appdata', path: 'C:\\Users\\Dev\\AppData\\Roaming\\Tencent\\WeChat', size: '420 MB' },
    ],
  },
  {
    id: 'portable',
    version: '4.24',
    installDate: '2026-11-12',
    platform: 'portable',
    totalSize: '18.6 MB',
    executable: 'D:\\Tools\\WizTree\\WizTree64.exe',
    installDir: 'D:\\Tools\\WizTree',
    residuals: [
      { labelKey: 'portable_ini', path: 'D:\\Tools\\WizTree\\WizTree.ini', size: '24 KB' },
    ],
  },
];
