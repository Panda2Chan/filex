import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type {
  AppKeyFile,
  CommandItem,
  FilePreview,
  IndexStats,
  InstalledApp,
  RuntimeStatus,
  SearchQuery,
  SearchResponse,
  ShortcutUpdateResult,
  SpaceKillersReport,
  StorageOverview,
  SuggestedRoot,
  UpdateInfo,
  UpdateProgressPayload,
} from '../types';

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && Boolean(window.__TAURI_INTERNALS__);
}

// 浏览器独立预览时的内置样例数据（仅当非 Tauri 环境打开 Vite 页面时生效）
const DEMO_HITS = [
  {
    id: 1,
    name: 'Code.exe',
    path: 'C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe',
    parent_path: 'C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code',
    kind: 'file' as const,
    size: 168_420_000,
    direct_children: 0,
    descendant_count: 0,
    modified_unix_ms: Date.now() - 86_400_000 * 3,
    extension: 'exe',
    score: 980,
    parent_size_ratio: 0.42,
  },
  {
    id: 2,
    name: 'node_modules',
    path: 'D:\\Workspace\\filex\\apps\\filex-desktop\\node_modules',
    parent_path: 'D:\\Workspace\\filex\\apps\\filex-desktop',
    kind: 'directory' as const,
    size: 1_520_000_000,
    direct_children: 386,
    descendant_count: 42_180,
    modified_unix_ms: Date.now() - 3_600_000,
    extension: null,
    score: 860,
    parent_size_ratio: 0.89,
  },
  {
    id: 3,
    name: 'unins000.exe',
    path: 'C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code\\unins000.exe',
    parent_path: 'C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code',
    kind: 'file' as const,
    size: 3_420_000,
    direct_children: 0,
    descendant_count: 0,
    modified_unix_ms: Date.now() - 86_400_000 * 3,
    extension: 'exe',
    score: 740,
    parent_size_ratio: 0.01,
  },
];

const DEMO_APPS: InstalledApp[] = [
  {
    id: 'demo:vscode',
    name: 'Visual Studio Code',
    publisher: 'Microsoft Corporation',
    version: '1.99.2',
    install_date: '2026-10-18',
    install_location: 'C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code',
    executable_path: 'C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe',
    uninstall_command: '"C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code\\unins000.exe" /SILENT',
    quiet_uninstall_command: '"C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code\\unins000.exe" /VERYSILENT',
    uninstaller_path: 'C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code\\unins000.exe',
    registry_key_path: 'HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{771FD6B0-FA20-440A-A002-3B3BAC16DC50}_is1',
    install_size: 412_000_000,
    is_portable: false,
    has_uninstaller: true,
    source: 'preview-mock',
    key_files: [
      {
        role: 'executable',
        label: '主启动程序',
        path: 'C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe',
        size: 168_420_000,
        exists: true,
        command_args: null,
      },
      {
        role: 'uninstaller',
        label: '卸载程序',
        path: 'C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code\\unins000.exe',
        size: 3_420_000,
        exists: true,
        command_args: '/SILENT',
      },
      {
        role: 'install_dir',
        label: '安装目录',
        path: 'C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code',
        size: null,
        exists: true,
        command_args: null,
      },
      {
        role: 'data_dir',
        label: '配置 / 缓存目录',
        path: 'C:\\Users\\Dev\\AppData\\Roaming\\Code',
        size: null,
        exists: true,
        command_args: null,
      },
    ],
  },
];

export const filexApi = {
  async getRuntimeStatus(): Promise<RuntimeStatus> {
    if (!isTauriRuntime()) {
      return {
        mode: 'embedded',
        ipc_endpoint: '\\\\.\\pipe\\filex-index-v1',
        service_connected: false,
        watcher: {
          active: true,
          backend: 'preview-mock',
          watched_roots: ['C:\\Users\\Dev'],
          events_applied: 12,
          last_event_unix_ms: Date.now(),
        },
        pinned: false,
        auto_hide_on_blur: true,
        autostart_enabled: false,
        index_all_volumes: true,
        background_deep_index: true,
        index_heavy_dirs: false,
        persist_index_snapshot: true,
        snapshot_size_bytes: 3_600_000,
        snapshot_saved_unix_ms: Date.now(),
        loaded_from_snapshot: true,
        background_scan_status: null,
        service_bundled: false,
        service_installed: false,
        config_dir: 'C:\\Users\\Dev\\AppData\\Roaming\\FileX',
        active_shortcut: 'Option+Space',
        active_shortcut_preset: 'alt+space',
        indexing_initial: false,
        indexing_deep: false,
        app_version: '0.2.2',
      };
    }
    return invoke<RuntimeStatus>('get_runtime_status');
  },

  async setGlobalShortcut(preset: string): Promise<ShortcutUpdateResult> {
    if (!isTauriRuntime()) return { preset, label: preset };
    return invoke<ShortcutUpdateResult>('set_global_shortcut', { preset });
  },

  async setAutoHideOnBlur(enabled: boolean): Promise<boolean> {
    if (!isTauriRuntime()) return enabled;
    return invoke<boolean>('set_auto_hide_on_blur', { enabled });
  },

  async setAutostart(enabled: boolean): Promise<boolean> {
    if (!isTauriRuntime()) return enabled;
    return invoke<boolean>('set_autostart', { enabled });
  },

  async setIndexPreferences(
    indexAllVolumes: boolean,
    backgroundDeepIndex: boolean,
    indexHeavyDirs?: boolean,
    persistIndexSnapshot?: boolean,
  ): Promise<RuntimeStatus> {
    if (!isTauriRuntime()) {
      const base = await this.getRuntimeStatus();
      return {
        ...base,
        index_all_volumes: indexAllVolumes,
        background_deep_index: backgroundDeepIndex,
        index_heavy_dirs: indexHeavyDirs ?? base.index_heavy_dirs,
        persist_index_snapshot: persistIndexSnapshot ?? base.persist_index_snapshot,
      };
    }
    return invoke<RuntimeStatus>('set_index_preferences', {
      indexAllVolumes,
      backgroundDeepIndex,
      indexHeavyDirs,
      persistIndexSnapshot,
    });
  },

  async openConfigDir(): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke<void>('open_config_dir');
  },

  async onWindowShown(handler: () => void): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return listen('filex://shown', () => handler());
  },

  async onIndexReady(handler: (stats: IndexStats) => void): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return listen<IndexStats>('filex://index-ready', (ev) => handler(ev.payload));
  },

  async onIndexProgress(handler: (deepIndexing: boolean) => void): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return listen<boolean>('filex://index-progress', (ev) => handler(Boolean(ev.payload)));
  },

  async onBgScanStatus(handler: (status: string | null) => void): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return listen<string | null>('filex://bg-scan-status', (ev) =>
      handler(typeof ev.payload === 'string' && ev.payload ? ev.payload : null),
    );
  },

  async installBackgroundService(): Promise<RuntimeStatus> {
    if (!isTauriRuntime()) return this.getRuntimeStatus();
    return invoke<RuntimeStatus>('install_background_service');
  },

  async uninstallBackgroundService(): Promise<RuntimeStatus> {
    if (!isTauriRuntime()) return this.getRuntimeStatus();
    return invoke<RuntimeStatus>('uninstall_background_service');
  },

  async checkForUpdate(): Promise<UpdateInfo> {
    if (!isTauriRuntime()) {
      return {
        current_version: '0.2.2',
        available: false,
        latest_version: null,
        notes: null,
        pub_date: null,
      };
    }
    return invoke<UpdateInfo>('check_for_update');
  },

  async downloadAndInstallUpdate(): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke<void>('download_and_install_update');
  },

  async onUpdateAvailable(handler: (info: UpdateInfo) => void): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return listen<UpdateInfo>('filex://update-available', (ev) => handler(ev.payload));
  },

  async onUpdateProgress(handler: (progress: UpdateProgressPayload) => void): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return listen<UpdateProgressPayload>('filex://update-progress', (ev) => handler(ev.payload));
  },

  async onOpenUpdateCheck(handler: () => void): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return listen('filex://open-update-check', () => handler());
  },

  async getSuggestedRoots(): Promise<SuggestedRoot[]> {
    if (!isTauriRuntime()) {
      return [
        { label: '下载 (Downloads)', path: '/Users/demo/Downloads' },
        { label: '桌面 (Desktop)', path: '/Users/demo/Desktop' },
      ];
    }
    return invoke<SuggestedRoot[]>('get_suggested_roots');
  },

  async reconnectService(): Promise<RuntimeStatus> {
    if (!isTauriRuntime()) {
      return this.getRuntimeStatus();
    }
    return invoke<RuntimeStatus>('reconnect_service');
  },

  async setWindowPin(pinned: boolean): Promise<boolean> {
    if (!isTauriRuntime()) return pinned;
    return invoke<boolean>('set_window_pin', { pinned });
  },

  async getIndexStats(): Promise<IndexStats> {
    if (!isTauriRuntime()) {
      return {
        roots: ['C:\\Users\\Dev'],
        scanner_backend: 'browser-preview',
        total_entries: 184_220,
        total_files: 162_100,
        total_dirs: 22_120,
        total_size: 92_400_000_000,
        scan_duration_ms: 420,
        last_updated_unix_ms: Date.now(),
      };
    }
    return invoke<IndexStats>('get_index_stats');
  },

  async searchEntries(query: SearchQuery): Promise<SearchResponse> {
    if (!isTauriRuntime()) {
      const q = query.raw.trim().toLowerCase();
      const filtered = DEMO_HITS.filter(
        (h) => !q || h.name.toLowerCase().includes(q) || h.path.toLowerCase().includes(q),
      );
      return {
        hits: filtered,
        total_matched: filtered.length,
        elapsed_us: 320,
        indexed_entries: 184_220,
      };
    }
    return invoke<SearchResponse>('search_entries', { query });
  },

  async queryCommands(raw: string): Promise<CommandItem[]> {
    if (!isTauriRuntime()) {
      const q = raw.trim().toLowerCase();
      if (!q) return [];
      if (q.startsWith('>')) {
        return [
          {
            id: 'preview:storage',
            provider: 'builtin.system',
            title: '打开磁盘空间分析（Treemap / 目录占比）',
            subtitle: '查看各盘符余量与大目录体积排行',
            badge: '指令',
            action_kind: 'switch_view',
            action_target: 'storage',
            copy_text: null,
            score: 1100,
          },
        ];
      }
      if (q.includes('code') || q.includes('visual')) {
        return [
          {
            id: 'preview:vscode',
            provider: 'builtin.app-quick',
            title: 'Visual Studio Code',
            subtitle: 'C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe · 393 MB',
            badge: '应用直达',
            action_kind: 'inspect_app',
            action_target: 'Visual Studio Code',
            copy_text: 'C:\\Users\\Dev\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe',
            score: 960,
          },
        ];
      }
      return [];
    }
    return invoke<CommandItem[]>('query_commands', { raw });
  },

  async getStorageOverview(path?: string, limit = 60): Promise<StorageOverview> {
    if (!isTauriRuntime()) {
      return {
        current_path: path || 'C:\\Users\\Dev',
        parent_path: path ? 'C:\\Users' : null,
        total_size: 92_400_000_000,
        children: [
          {
            id: 10,
            name: 'AppData',
            path: 'C:\\Users\\Dev\\AppData',
            kind: 'directory',
            size: 48_600_000_000,
            share_of_parent: 0.526,
            file_count: 84_210,
            dir_count: 9_120,
          },
          {
            id: 11,
            name: 'Downloads',
            path: 'C:\\Users\\Dev\\Downloads',
            kind: 'directory',
            size: 27_900_000_000,
            share_of_parent: 0.302,
            file_count: 412,
            dir_count: 26,
          },
          {
            id: 12,
            name: 'Projects',
            path: 'C:\\Users\\Dev\\Projects',
            kind: 'directory',
            size: 15_900_000_000,
            share_of_parent: 0.172,
            file_count: 77_478,
            dir_count: 12_974,
          },
        ],
        disks: [
          {
            name: 'Windows (C:)',
            mount_point: 'C:\\',
            file_system: 'NTFS',
            total_bytes: 512_000_000_000,
            used_bytes: 342_000_000_000,
            available_bytes: 170_000_000_000,
          },
          {
            name: 'Workspace (D:)',
            mount_point: 'D:\\',
            file_system: 'NTFS',
            total_bytes: 1_024_000_000_000,
            used_bytes: 410_000_000_000,
            available_bytes: 614_000_000_000,
          },
        ],
      };
    }
    return invoke<StorageOverview>('get_storage_overview', {
      path: path ?? null,
      limit,
    });
  },

  async reindexPaths(roots: string[]): Promise<IndexStats> {
    if (!isTauriRuntime()) {
      return this.getIndexStats();
    }
    return invoke<IndexStats>('reindex_paths', { roots });
  },

  async listInstalledApps(query?: string, refresh = false): Promise<InstalledApp[]> {
    if (!isTauriRuntime()) {
      const q = (query ?? '').trim().toLowerCase();
      return DEMO_APPS.filter((app) => !q || app.name.toLowerCase().includes(q));
    }
    return invoke<InstalledApp[]>('list_installed_apps', {
      query: query ?? null,
      refresh,
    });
  },

  async openPath(path: string): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke<void>('open_path', { path });
  },

  async revealInFolder(path: string): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke<void>('reveal_in_folder', { path });
  },

  async runAsAdmin(path: string): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke<void>('run_as_admin', { path });
  },

  async runUninstallCommand(path: string, args: string | null): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke<void>('run_uninstall_command', { path, args });
  },

  async recordOpenUsage(key: string, query?: string): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke<void>('record_open_usage', { key, query: query ?? null });
  },

  async previewFile(path: string): Promise<FilePreview> {
    if (!isTauriRuntime()) {
      return {
        path,
        kind: 'text',
        language: 'ts',
        content: '// 浏览器预览模式样例\nexport const FileX = "Fast Local Search & Disk Inspector";',
        truncated: false,
        total_bytes: 96,
        line_count: 2,
      };
    }
    return invoke<FilePreview>('preview_file', { path });
  },

  async getSpaceKillers(minDupMb = 1, limit = 25): Promise<SpaceKillersReport> {
    if (!isTauriRuntime()) {
      return {
        largest_files: [],
        cache_hotspots: [
          {
            id: 901,
            name: 'node_modules',
            path: 'D:\\Workspace\\filex\\node_modules',
            category: '依赖目录',
            size: 1_520_000_000,
            file_count: 42_180,
          },
        ],
        duplicate_groups: [],
        total_cache_bytes: 1_520_000_000,
        total_duplicate_wasted_bytes: 0,
        scanned_candidates: 0,
        elapsed_ms: 12,
      };
    }
    return invoke<SpaceKillersReport>('get_space_killers', {
      minDupMb,
      limit,
    });
  },

  async scanResiduals(
    appName: string,
    publisher: string | null,
    installLocation: string | null,
  ): Promise<AppKeyFile[]> {
    if (!isTauriRuntime()) return [];
    return invoke<AppKeyFile[]>('scan_residuals', {
      appName,
      publisher,
      installLocation,
    });
  },

  async moveToTrash(path: string): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke<void>('move_to_trash', { path });
  },

  async openSystemAppsSettings(): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke<void>('open_system_apps_settings');
  },

  async hideMainWindow(): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke<void>('hide_main_window');
  },
};
