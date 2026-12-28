import { useCallback, useEffect, useRef, useState } from 'react';
import {
  AppWindow,
  ArrowUpDown,
  Download,
  FolderSearch,
  HardDrive,
  Pin,
  Radio,
  Search,
  Settings,
  X,
} from 'lucide-react';
import { AppsPane } from './components/AppsPane';
import { BrandMark } from './components/BrandMark';
import { SearchPane } from './components/SearchPane';
import { SettingsModal, type SettingsTab } from './components/SettingsModal';
import { StoragePane } from './components/StoragePane';
import { filexApi, isTauriRuntime } from './lib/bridge';
import { formatBytes, formatDurationUs } from './lib/format';
import type {
  CommandItem,
  IndexStats,
  InstalledApp,
  RuntimeStatus,
  SearchResponse,
  SortBy,
  StorageOverview,
  UpdateInfo,
  UpdateProgressPayload,
  ViewMode,
} from './types';

export function App() {
  const isMac =
    typeof navigator !== 'undefined' && /mac/i.test(navigator.platform || navigator.userAgent);
  const modLabel = isMac ? '⌘' : 'Ctrl+';

  const [view, setView] = useState<ViewMode>('search');
  const [query, setQuery] = useState('');
  const [sortBy, setSortBy] = useState<SortBy>('relevance');
  const [selectedIdx, setSelectedIdx] = useState(0);

  const [stats, setStats] = useState<IndexStats | null>(null);
  const [runtime, setRuntime] = useState<RuntimeStatus | null>(null);
  const [searchResp, setSearchResp] = useState<SearchResponse | null>(null);
  const [commands, setCommands] = useState<CommandItem[]>([]);
  const [apps, setApps] = useState<InstalledApp[]>([]);
  const [appsLoading, setAppsLoading] = useState(false);
  const [storage, setStorage] = useState<StorageOverview | null>(null);
  const [storagePath, setStoragePath] = useState<string | undefined>(undefined);
  const [indexing, setIndexing] = useState(false);
  const [deepIndexing, setDeepIndexing] = useState(false);
  const [bgScanStatus, setBgScanStatus] = useState<string | null>(null);
  const [serviceBusy, setServiceBusy] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsTab, setSettingsTab] = useState<SettingsTab>('shortcuts');
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [updateChecking, setUpdateChecking] = useState(false);
  const [updateInstalling, setUpdateInstalling] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<UpdateProgressPayload | null>(null);
  const [updateError, setUpdateError] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);

  const inputRef = useRef<HTMLInputElement>(null);
  const viewRef = useRef<ViewMode>(view);
  const queryRef = useRef(query);
  const sortByRef = useRef(sortBy);
  const statsRef = useRef<IndexStats | null>(stats);
  const searchSeqRef = useRef(0);
  const appsSeqRef = useRef(0);
  const storageSeqRef = useRef(0);
  const isComposingRef = useRef(false);

  viewRef.current = view;
  queryRef.current = query;
  sortByRef.current = sortBy;
  statsRef.current = stats;

  const normalizeRootKey = useCallback((raw: string) => {
    let s = raw.trim();
    if (s.startsWith('\\\\?\\UNC\\')) {
      s = `\\\\${s.slice(8)}`;
    } else if (s.startsWith('\\\\?\\')) {
      s = s.slice(4);
    }
    if (/^[a-zA-Z]:/.test(s)) {
      s = s.replace(/\//g, '\\').toLowerCase();
      while (s.length > 3 && s.endsWith('\\')) {
        s = s.slice(0, -1);
      }
      if (s.length === 2 && s.endsWith(':')) {
        s = `${s}\\`;
      }
      return s;
    }
    while (s.length > 1 && s.endsWith('/')) {
      s = s.slice(0, -1);
    }
    return s;
  }, []);

  const showToast = useCallback((message: string) => {
    setToast(message);
    window.setTimeout(() => {
      setToast((prev) => (prev === message ? null : prev));
    }, 2000);
  }, []);

  const loadStats = useCallback(async () => {
    try {
      const [nextStats, nextRuntime] = await Promise.all([
        filexApi.getIndexStats(),
        filexApi.getRuntimeStatus(),
      ]);
      setStats(nextStats);
      setRuntime(nextRuntime);
      setDeepIndexing(Boolean(nextRuntime.indexing_deep));
      setBgScanStatus(nextRuntime.background_scan_status ?? null);
    } catch (err) {
      console.error(err);
    }
  }, []);

  const openSettings = useCallback(
    (initialTab: SettingsTab = 'shortcuts') => {
      setSettingsTab(initialTab);
      setSettingsOpen(true);
      void loadStats();
    },
    [loadStats],
  );

  const handleSetPin = useCallback(
    async (nextPinned: boolean) => {
      try {
        const confirmed = await filexApi.setWindowPin(nextPinned);
        setRuntime((prev) => (prev ? { ...prev, pinned: confirmed } : prev));
        showToast(confirmed ? '已锁定悬浮窗（失焦不自动隐藏）' : '已解除锁定（失焦自动隐藏）');
      } catch (err) {
        showToast(`切换锁定失败: ${String(err)}`);
      }
    },
    [showToast],
  );

  const handleTogglePin = useCallback(async () => {
    await handleSetPin(!(runtime?.pinned ?? false));
  }, [handleSetPin, runtime?.pinned]);

  const handleToggleAutoHide = useCallback(
    async (enabled: boolean) => {
      try {
        const confirmed = await filexApi.setAutoHideOnBlur(enabled);
        setRuntime((prev) => (prev ? { ...prev, auto_hide_on_blur: confirmed } : prev));
        showToast(confirmed ? '已开启失焦自动隐藏' : '已关闭失焦自动隐藏');
      } catch (err) {
        showToast(`保存窗口偏好失败: ${String(err)}`);
      }
    },
    [showToast],
  );

  const handleToggleAutostart = useCallback(
    async (enabled: boolean) => {
      try {
        const confirmed = await filexApi.setAutostart(enabled);
        setRuntime((prev) => (prev ? { ...prev, autostart_enabled: confirmed } : prev));
        showToast(
          confirmed
            ? '已开启开机静默自启动（登录系统后自动驻留后台托盘/菜单栏）'
            : '已关闭开机自启动',
        );
      } catch (err) {
        showToast(`更新开机自启动失败: ${String(err)}`);
      }
    },
    [showToast],
  );

  const handleSetShortcut = useCallback(
    async (preset: string) => {
      const res = await filexApi.setGlobalShortcut(preset);
      setRuntime((prev) =>
        prev
          ? { ...prev, active_shortcut: res.label, active_shortcut_preset: res.preset }
          : prev,
      );
      showToast(`全局唤起快捷键已切换为 ${res.label}（已保存）`);
      return res;
    },
    [showToast],
  );

  const handleUpdateIndexPrefs = useCallback(
    async (
      indexAllVolumes: boolean,
      backgroundDeepIndex: boolean,
      indexHeavyDirs?: boolean,
      persistIndexSnapshot?: boolean,
    ) => {
      try {
        const nextRuntime = await filexApi.setIndexPreferences(
          indexAllVolumes,
          backgroundDeepIndex,
          indexHeavyDirs,
          persistIndexSnapshot,
        );
        setRuntime(nextRuntime);
        void loadStats();
        showToast('索引与快照策略已保存');
      } catch (err) {
        showToast(`更新索引策略失败: ${String(err)}`);
      }
    },
    [loadStats, showToast],
  );

  const handleOpenConfigDir = useCallback(async () => {
    try {
      await filexApi.openConfigDir();
    } catch (err) {
      showToast(`打开配置目录失败: ${String(err)}`);
    }
  }, [showToast]);

  const handleReconnectService = useCallback(async () => {
    try {
      const nextRuntime = await filexApi.reconnectService();
      setRuntime(nextRuntime);
      setBgScanStatus(nextRuntime.background_scan_status ?? null);
      const nextStats = await filexApi.getIndexStats();
      setStats(nextStats);
      showToast(
        nextRuntime.service_connected
          ? '已直连 FileX 后台常驻服务 (IPC)'
          : isMac && nextRuntime.watcher.active
            ? `当前使用内置引擎（原生 ${nextRuntime.watcher.backend} 实时监听中）`
            : '未检测到运行中的 filex-service，继续使用内置索引',
      );
    } catch (err) {
      showToast(`重连检测失败: ${String(err)}`);
    }
  }, [isMac, showToast]);

  const handleInstallService = useCallback(async () => {
    setServiceBusy(true);
    try {
      const nextRuntime = await filexApi.installBackgroundService();
      setRuntime(nextRuntime);
      setBgScanStatus(nextRuntime.background_scan_status ?? null);
      const nextStats = await filexApi.getIndexStats();
      setStats(nextStats);
      showToast(
        nextRuntime.service_connected
          ? '已启用并直连 Windows 极速全盘服务（$MFT + USN 实时增量）'
          : '后台服务已注册并启动，正在后台完成全盘 $MFT 建索...',
      );
    } catch (err) {
      showToast(`启用后台服务失败: ${String(err)}`);
    } finally {
      setServiceBusy(false);
    }
  }, [showToast]);

  const handleUninstallService = useCallback(async () => {
    setServiceBusy(true);
    try {
      const nextRuntime = await filexApi.uninstallBackgroundService();
      setRuntime(nextRuntime);
      setBgScanStatus(nextRuntime.background_scan_status ?? null);
      const nextStats = await filexApi.getIndexStats();
      setStats(nextStats);
      showToast('已停止并彻底卸载 Windows 后台服务，已切换回内置渐进式引擎');
    } catch (err) {
      showToast(`卸载后台服务失败: ${String(err)}`);
    } finally {
      setServiceBusy(false);
    }
  }, [showToast]);

  const runSearch = useCallback(
    async (raw: string, sort: SortBy) => {
      const seq = ++searchSeqRef.current;
      try {
        const [resp, cmdItems] = await Promise.all([
          filexApi.searchEntries({ raw, limit: 80, sort_by: sort }),
          filexApi.queryCommands(raw),
        ]);
        // 按递增请求序号防乱序覆盖，彻底杜绝较慢的旧搜索（如空查询）晚返回盖掉当前关键词结果
        if (seq !== searchSeqRef.current) {
          return;
        }
        setSearchResp(resp);
        setCommands(cmdItems);
        setSelectedIdx(0);
        // 若后台索引已就绪但前端统计仍停留在空状态，自动补拉一次最新统计与索引目录
        const curStats = statsRef.current;
        if (
          resp.indexed_entries > 0 &&
          (!curStats || curStats.total_entries === 0 || curStats.roots.length === 0)
        ) {
          void loadStats();
        }
      } catch (err) {
        console.error(err);
      }
    },
    [loadStats],
  );

  const loadApps = useCallback(async (raw: string, refresh = false) => {
    const seq = ++appsSeqRef.current;
    setAppsLoading(true);
    try {
      const list = await filexApi.listInstalledApps(raw, refresh);
      if (seq !== appsSeqRef.current) {
        return;
      }
      setApps(list);
      setSelectedIdx(0);
    } catch (err) {
      console.error(err);
    } finally {
      if (seq === appsSeqRef.current) {
        setAppsLoading(false);
      }
    }
  }, []);

  const loadStorage = useCallback(async (path?: string) => {
    const seq = ++storageSeqRef.current;
    try {
      const overview = await filexApi.getStorageOverview(path, 80);
      if (seq !== storageSeqRef.current) {
        return;
      }
      setStorage(overview);
      setSelectedIdx(0);
    } catch (err) {
      console.error(err);
    }
  }, []);

  const handleCheckUpdate = useCallback(
    async (openModal = true) => {
      if (openModal) {
        setSettingsTab('about');
        setSettingsOpen(true);
      }
      setUpdateChecking(true);
      setUpdateError(null);
      try {
        const info = await filexApi.checkForUpdate();
        setUpdateInfo(info);
      } catch (err) {
        setUpdateError(String(err));
      } finally {
        setUpdateChecking(false);
      }
    },
    [],
  );

  const handleInstallUpdate = useCallback(async () => {
    setUpdateInstalling(true);
    setUpdateError(null);
    setUpdateProgress({ stage: 'downloading', downloaded: 0, total: null, percent: 0 });
    try {
      await filexApi.downloadAndInstallUpdate();
    } catch (err) {
      setUpdateError(String(err));
      setUpdateInstalling(false);
    }
  }, []);

  // 监听内置更新事件（启动静默发现新版本、下载安装进度、托盘菜单“检查更新”）
  useEffect(() => {
    let disposed = false;
    let unlistenAvail: (() => void) | undefined;
    let unlistenProg: (() => void) | undefined;
    let unlistenOpen: (() => void) | undefined;
    void filexApi
      .onUpdateAvailable((info) => {
        setUpdateInfo(info);
      })
      .then((fn) => {
        if (disposed) fn();
        else unlistenAvail = fn;
      });
    void filexApi
      .onUpdateProgress((prog) => {
        setUpdateProgress(prog);
      })
      .then((fn) => {
        if (disposed) fn();
        else unlistenProg = fn;
      });
    void filexApi
      .onOpenUpdateCheck(() => {
        void handleCheckUpdate(true);
      })
      .then((fn) => {
        if (disposed) fn();
        else unlistenOpen = fn;
      });
    return () => {
      disposed = true;
      unlistenAvail?.();
      unlistenProg?.();
      unlistenOpen?.();
    };
  }, [handleCheckUpdate]);

  // 窗口通过快捷键或菜单栏图标唤起时，自动聚焦并全选搜索框，同时静默同步隐藏期间发生的实时文件变更
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void filexApi
      .onWindowShown(() => {
        inputRef.current?.focus();
        inputRef.current?.select();
        void loadStats();
        if (viewRef.current === 'search' && !isComposingRef.current) {
          void runSearch(queryRef.current, sortByRef.current);
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [loadStats, runSearch]);

  // 监听后台索引完成、逐盘静默进度与深度体积补全事件（保持稳定订阅，避免输入搜索词时反复解绑漏收事件）
  useEffect(() => {
    let disposed = false;
    let unlistenReady: (() => void) | undefined;
    let unlistenProgress: (() => void) | undefined;
    let unlistenBgScan: (() => void) | undefined;
    void filexApi
      .onIndexReady((readyStats) => {
        setStats(readyStats);
        setRuntime((prev) => (prev ? { ...prev, indexing_initial: false } : prev));
        if (readyStats.scanner_backend !== 'parallel-walk-fast') {
          setDeepIndexing(false);
        }
        if (viewRef.current === 'search' && !isComposingRef.current) {
          void runSearch(queryRef.current, sortByRef.current);
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlistenReady = fn;
      });
    void filexApi
      .onIndexProgress((running) => {
        setDeepIndexing(running);
      })
      .then((fn) => {
        if (disposed) fn();
        else unlistenProgress = fn;
      });
    void filexApi
      .onBgScanStatus((status) => {
        setBgScanStatus(status);
      })
      .then((fn) => {
        if (disposed) fn();
        else unlistenBgScan = fn;
      });
    return () => {
      disposed = true;
      unlistenReady?.();
      unlistenProgress?.();
      unlistenBgScan?.();
    };
  }, [runSearch]);

  // 启动时加载状态，并在后台异步索引刚完成时按当前搜索词刷新一次（绝不硬编码空词覆盖用户输入）
  useEffect(() => {
    void loadStats();
    const timer = window.setTimeout(() => {
      void loadStats();
      if (viewRef.current === 'search' && !isComposingRef.current) {
        void runSearch(queryRef.current, sortByRef.current);
      }
    }, 800);
    return () => window.clearTimeout(timer);
  }, [loadStats, runSearch]);

  // 根据当前视图响应搜索框变化（中文 IME 选词组合态暂缓发请求，上屏后立即精准检索）
  useEffect(() => {
    if (isComposingRef.current) {
      return;
    }
    const timer = window.setTimeout(() => {
      if (isComposingRef.current) {
        return;
      }
      if (view === 'search') {
        void runSearch(query, sortBy);
      } else if (view === 'apps') {
        void loadApps(query, false);
      }
    }, 45);
    return () => window.clearTimeout(timer);
  }, [view, query, sortBy, runSearch, loadApps]);

  useEffect(() => {
    if (view === 'storage') {
      void loadStorage(storagePath);
    }
  }, [view, storagePath, loadStorage]);

  const handleOpen = useCallback(
    async (path: string) => {
      try {
        await filexApi.openPath(path);
        // 记录 Frecency 偏好权重，让后续相同搜索词自动将该目标排到最前
        void filexApi.recordOpenUsage(path, query);
      } catch (err) {
        showToast(`打开失败: ${String(err)}`);
      }
    },
    [query, showToast],
  );

  const handleMoveToTrash = useCallback(
    async (path: string) => {
      try {
        await filexApi.moveToTrash(path);
        showToast('已安全移至系统回收站');
        void loadStats();
        if (view === 'storage') {
          void loadStorage(storagePath);
        }
      } catch (err) {
        showToast(`移至回收站失败: ${String(err)}`);
      }
    },
    [loadStats, loadStorage, showToast, storagePath, view],
  );

  const handleOpenSystemSettings = useCallback(async () => {
    try {
      await filexApi.openSystemAppsSettings();
    } catch (err) {
      showToast(`打开系统设置失败: ${String(err)}`);
    }
  }, [showToast]);

  const handleReveal = useCallback(
    async (path: string) => {
      try {
        await filexApi.revealInFolder(path);
      } catch (err) {
        showToast(`定位失败: ${String(err)}`);
      }
    },
    [showToast],
  );

  const handleCopy = useCallback(
    async (text: string) => {
      try {
        await navigator.clipboard.writeText(text);
        showToast('已复制路径到剪贴板');
      } catch {
        showToast('复制失败，请检查剪贴板权限');
      }
    },
    [showToast],
  );

  const handleOpenScopeModal = useCallback(() => {
    openSettings('indexing');
  }, [openSettings]);

  const handleApplyIndexRoots = useCallback(
    async (roots: string[]) => {
      setIndexing(true);
      try {
        const nextStats = await filexApi.reindexPaths(roots);
        setStats(nextStats);
        setRuntime((prev) => (prev ? { ...prev, indexing_initial: false } : prev));
        setSettingsOpen(false);
        await runSearch(query, sortBy);
        if (view === 'storage') {
          setStoragePath(undefined);
          await loadStorage(undefined);
        }
        showToast(
          `索引范围已更新：${nextStats.roots.length} 个目录 · ${nextStats.total_entries.toLocaleString()} 项`,
        );
      } catch (err) {
        showToast(`更新索引范围失败: ${String(err)}`);
      } finally {
        setIndexing(false);
      }
    },
    [loadStorage, query, runSearch, showToast, sortBy, view],
  );

  const handleSelectDisk = useCallback(
    async (mountPoint: string) => {
      const existingRoots = stats?.roots ?? [];
      const targetKey = normalizeRootKey(mountPoint);
      const alreadyIndexed = existingRoots.some((r) => normalizeRootKey(r) === targetKey);
      if (alreadyIndexed) {
        setStoragePath(mountPoint);
        await loadStorage(mountPoint);
        return;
      }

      // 将未索引的盘符追加进现有索引范围，避免覆盖清空用户已选的其他盘符
      const mergedRoots = [...existingRoots, mountPoint];
      setIndexing(true);
      try {
        const nextStats = await filexApi.reindexPaths(mergedRoots);
        setStats(nextStats);
        setRuntime((prev) => (prev ? { ...prev, indexing_initial: false } : prev));
        setStoragePath(mountPoint);
        await loadStorage(mountPoint);
        showToast(
          `已将 ${mountPoint} 加入索引：共 ${nextStats.total_entries.toLocaleString()} 项 (${nextStats.scan_duration_ms} ms)`,
        );
      } catch (err) {
        showToast(`扫描失败: ${String(err)}`);
      } finally {
        setIndexing(false);
      }
    },
    [loadStorage, normalizeRootKey, showToast, stats?.roots],
  );

  const handleReindex = useCallback(
    async (path: string) => {
      setIndexing(true);
      try {
        const nextStats = await filexApi.reindexPaths([path]);
        setStats(nextStats);
        setRuntime((prev) => (prev ? { ...prev, indexing_initial: false } : prev));
        setStoragePath(path);
        await loadStorage(path);
        showToast(`索引完成：${nextStats.total_entries.toLocaleString()} 项 (${nextStats.scan_duration_ms} ms)`);
      } catch (err) {
        showToast(`扫描失败: ${String(err)}`);
      } finally {
        setIndexing(false);
      }
    },
    [loadStorage, showToast],
  );

  const handleRunAsAdmin = useCallback(
    async (path: string) => {
      try {
        await filexApi.runAsAdmin(path);
        showToast('已请求以管理员身份运行');
      } catch (err) {
        showToast(`提权启动失败: ${String(err)}`);
      }
    },
    [showToast],
  );

  const handleRunUninstall = useCallback(
    async (path: string, args: string | null) => {
      try {
        await filexApi.runUninstallCommand(path, args);
        showToast('已拉起卸载程序');
      } catch (err) {
        showToast(`卸载触发失败: ${String(err)}`);
      }
    },
    [showToast],
  );

  const handleExecuteCommand = useCallback(
    async (cmd: CommandItem, secondary = false) => {
      switch (cmd.action_kind) {
        case 'copy_text':
          await handleCopy(cmd.copy_text ?? cmd.action_target);
          break;
        case 'switch_view':
          if (cmd.action_target === 'settings') {
            openSettings('shortcuts');
            setQuery('');
          } else if (cmd.action_target === 'storage' || cmd.action_target === 'apps') {
            setView(cmd.action_target);
            setQuery('');
          }
          break;
        case 'reindex':
          setIndexing(true);
          try {
            const next = await filexApi.reindexPaths(stats?.roots ?? []);
            setStats(next);
            showToast(`已重建索引：${next.total_entries.toLocaleString()} 项`);
          } finally {
            setIndexing(false);
          }
          break;
        case 'toggle_pin':
          await handleTogglePin();
          break;
        case 'inspect_app':
          // 默认主动作（Enter / 双击）：若已知主启动路径直接启动应用；按 Tab（secondary）则跳转应用关键文件解剖面板
          if (!secondary && cmd.copy_text) {
            await handleOpen(cmd.copy_text);
          } else {
            setView('apps');
            setQuery(cmd.action_target);
          }
          break;
        default:
          break;
      }
    },
    [handleCopy, handleOpen, handleTogglePin, openSettings, showToast, stats],
  );

  // 全键盘流导航（屏蔽中文 IME 选词组合态；设置弹窗打开时让出键盘控制权）
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.isComposing || e.keyCode === 229) {
        return;
      }

      const mod = e.metaKey || e.ctrlKey;
      if (mod && e.key === ',') {
        e.preventDefault();
        openSettings('shortcuts');
        return;
      }

      if (settingsOpen) {
        return;
      }

      const viewMod = mod || e.altKey;
      const isTypingInInput =
        document.activeElement instanceof HTMLInputElement ||
        document.activeElement instanceof HTMLTextAreaElement;

      const isDigit1 = e.code === 'Digit1' || e.key === '1';
      const isDigit2 = e.code === 'Digit2' || e.key === '2';
      const isDigit3 = e.code === 'Digit3' || e.key === '3';

      if ((viewMod || !isTypingInInput) && isDigit1) {
        e.preventDefault();
        setView('search');
        setSelectedIdx(0);
        inputRef.current?.focus();
        return;
      }
      if ((viewMod || !isTypingInInput) && isDigit2) {
        e.preventDefault();
        setView('apps');
        setSelectedIdx(0);
        inputRef.current?.focus();
        return;
      }
      if ((viewMod || !isTypingInInput) && isDigit3) {
        e.preventDefault();
        setView('storage');
        setSelectedIdx(0);
        inputRef.current?.blur();
        return;
      }

      if (e.key === 'Escape') {
        if (query) {
          setQuery('');
        } else {
          void filexApi.hideMainWindow();
        }
        return;
      }

      const isDown = e.key === 'ArrowDown' || (e.ctrlKey && e.key.toLowerCase() === 'n');
      const isUp = e.key === 'ArrowUp' || (e.ctrlKey && e.key.toLowerCase() === 'p');

      if (view === 'search') {
        const hits = searchResp?.hits ?? [];
        const total = commands.length + hits.length;
        if (isDown && total > 0) {
          e.preventDefault();
          setSelectedIdx((i) => Math.min(total - 1, i + 1));
          return;
        }
        if (isUp && total > 0) {
          e.preventDefault();
          setSelectedIdx((i) => Math.max(0, i - 1));
          return;
        }

        const activeCmd = selectedIdx < commands.length ? commands[selectedIdx] ?? null : null;
        const activeHit =
          selectedIdx >= commands.length ? hits[selectedIdx - commands.length] ?? null : null;

        if (e.key === 'Enter') {
          if (activeCmd) {
            e.preventDefault();
            void handleExecuteCommand(activeCmd, false);
          } else if (activeHit) {
            e.preventDefault();
            void handleOpen(activeHit.path);
          }
          return;
        }

        if (e.key === 'Tab') {
          if (activeCmd?.action_kind === 'inspect_app') {
            e.preventDefault();
            void handleExecuteCommand(activeCmd, true);
          } else if (activeHit) {
            e.preventDefault();
            if (activeHit.kind === 'directory') {
              setStoragePath(activeHit.path);
              setView('storage');
            } else {
              void handleReveal(activeHit.path);
            }
          }
          return;
        }

        if (mod && e.shiftKey && e.key.toLowerCase() === 'c') {
          if (activeCmd?.copy_text) {
            e.preventDefault();
            void handleCopy(activeCmd.copy_text);
          } else if (activeHit) {
            e.preventDefault();
            void handleCopy(activeHit.path);
          }
        }
      } else if (view === 'apps') {
        if (isDown && apps.length > 0) {
          e.preventDefault();
          setSelectedIdx((i) => Math.min(apps.length - 1, i + 1));
        } else if (isUp && apps.length > 0) {
          e.preventDefault();
          setSelectedIdx((i) => Math.max(0, i - 1));
        } else if (e.key === 'Enter' && apps[selectedIdx]) {
          const target = apps[selectedIdx].executable_path ?? apps[selectedIdx].install_location;
          if (target) {
            e.preventDefault();
            void handleOpen(target);
          }
        } else if (e.key === 'Tab' && apps[selectedIdx]) {
          const target = apps[selectedIdx].install_location ?? apps[selectedIdx].executable_path;
          if (target) {
            e.preventDefault();
            void handleReveal(target);
          }
        } else if (mod && e.shiftKey && e.key.toLowerCase() === 'c' && apps[selectedIdx]) {
          const target = apps[selectedIdx].executable_path ?? apps[selectedIdx].install_location;
          if (target) {
            e.preventDefault();
            void handleCopy(target);
          }
        }
      } else if (view === 'storage') {
        const children = storage?.children ?? [];
        if (isDown && children.length > 0) {
          e.preventDefault();
          setSelectedIdx((i) => Math.min(children.length - 1, i + 1));
        } else if (isUp && children.length > 0) {
          e.preventDefault();
          setSelectedIdx((i) => Math.max(0, i - 1));
        } else if (e.key === 'Enter' && !isTypingInInput && children[selectedIdx]) {
          e.preventDefault();
          const item = children[selectedIdx];
          if (item.kind === 'directory') {
            setStoragePath(item.path);
          } else {
            void handleReveal(item.path);
          }
        } else if (e.key === 'Backspace' && !isTypingInInput && storage?.parent_path) {
          e.preventDefault();
          setStoragePath(storage.parent_path);
        }
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    view,
    query,
    searchResp,
    commands,
    apps,
    storage,
    selectedIdx,
    settingsOpen,
    openSettings,
    handleOpen,
    handleReveal,
    handleCopy,
    handleExecuteCommand,
  ]);

  const cycleSort = () => {
    const order: SortBy[] = ['relevance', 'size_desc', 'modified_desc', 'name_asc'];
    const next = order[(order.indexOf(sortBy) + 1) % order.length];
    setSortBy(next);
  };

  const sortLabel: Record<SortBy, string> = {
    relevance: '按相关度',
    size_desc: '按体积降序',
    size_asc: '按体积升序',
    modified_desc: '按修改时间',
    name_asc: '按名称',
  };

  const insertSyntaxToken = (token: string) => {
    setQuery((prev) => {
      if (prev.includes(token)) return prev;
      return prev.trim() ? `${prev.trim()} ${token} ` : `${token} `;
    });
    inputRef.current?.focus();
  };

  return (
    <div className="h-screen w-screen flex flex-col bg-[#14161A] text-[#E6EAF0] border border-[#272B33] overflow-hidden select-none">
      {/* 顶部搜索与窗口拖拽区 */}
      <header
        data-tauri-drag-region
        className="flex items-center gap-3 px-4 h-14 border-b border-[#272B33] bg-[#16191E] shrink-0"
      >
        <div className="flex items-center gap-2 shrink-0" data-tauri-drag-region>
          <BrandMark className="w-7 h-7" />
        </div>

        <div className="flex-1 flex items-center gap-2.5 min-w-0">
          <Search className="w-4 h-4 text-[#7A8599] shrink-0" />
          <input
            ref={inputRef}
            autoFocus
            type="text"
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="off"
            spellCheck={false}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onCompositionStart={() => {
              isComposingRef.current = true;
            }}
            onCompositionEnd={(e) => {
              isComposingRef.current = false;
              const committed = e.currentTarget.value;
              setQuery(committed);
              if (viewRef.current === 'search') {
                void runSearch(committed, sortByRef.current);
              } else if (viewRef.current === 'apps') {
                void loadApps(committed, false);
              }
            }}
            placeholder={
              view === 'apps'
                ? '搜索已安装应用，快速查看主启动 exe 与卸载程序...'
                : '搜索文件或文件夹（支持 ext:exe  size:>100mb  type:dir）'
            }
            className="w-full bg-transparent text-[15px] text-[#E6EAF0] placeholder:text-[#606B7D] focus:outline-none select-text"
          />
          {query && (
            <button
              type="button"
              onClick={() => {
                isComposingRef.current = false;
                setQuery('');
                inputRef.current?.focus();
              }}
              className="p-1 text-[#7A8599] hover:text-[#E6EAF0] cursor-pointer"
              title="清空搜索"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          )}
        </div>

        {view === 'search' && searchResp && (
          <span className="hidden min-[640px]:inline text-[11px] text-[#7A8599] tabular-nums shrink-0 whitespace-nowrap">
            {searchResp.total_matched.toLocaleString()} 命中 · {formatDurationUs(searchResp.elapsed_us)}
          </span>
        )}

        <button
          type="button"
          onClick={() => openSettings('shortcuts')}
          className="p-1.5 rounded text-[#7A8599] hover:text-[#E6EAF0] hover:bg-[#242830] transition-colors cursor-pointer shrink-0 relative"
          title={`打开设置 (${modLabel},)`}
        >
          <Settings className="w-3.5 h-3.5" />
          {updateInfo?.available && (
            <span className="absolute top-1 right-1 w-1.5 h-1.5 rounded-full bg-[#38BDF8]" />
          )}
        </button>

        <button
          type="button"
          onClick={() => void handleTogglePin()}
          className={`p-1.5 rounded transition-colors cursor-pointer shrink-0 ${
            runtime?.pinned
              ? 'text-[#38BDF8] bg-[#38BDF8]/15'
              : 'text-[#7A8599] hover:text-[#E6EAF0] hover:bg-[#242830]'
          }`}
          title={runtime?.pinned ? '已置顶锁定（点击恢复失焦自动隐藏）' : '锁定悬浮窗（失焦不隐藏）'}
        >
          <Pin className="w-3.5 h-3.5" />
        </button>

        <button
          type="button"
          onClick={() => void filexApi.hideMainWindow()}
          className="p-1.5 rounded text-[#7A8599] hover:text-[#E6EAF0] hover:bg-[#242830] transition-colors cursor-pointer shrink-0"
          title="隐藏窗口 (Esc)"
        >
          <X className="w-4 h-4" />
        </button>
      </header>

      {/* 视图导航与排序条 */}
      <nav className="flex items-center justify-between gap-2 px-3.5 h-10 border-b border-[#272B33] bg-[#14161A] shrink-0 min-w-0 overflow-hidden whitespace-nowrap">
        <div className="flex items-center gap-1 min-w-0">
          <button
            type="button"
            onClick={() => setView('search')}
            className={`flex items-center gap-1.5 px-2.5 py-1 rounded text-xs transition-colors cursor-pointer shrink-0 whitespace-nowrap ${
              view === 'search'
                ? 'bg-[#21252D] text-[#E6EAF0] font-medium'
                : 'text-[#8A94A6] hover:text-[#E6EAF0]'
            }`}
          >
            <Search className="w-3.5 h-3.5 shrink-0" />
            全局搜索
            <kbd className="hidden min-[720px]:inline text-[10px] text-[#687385] font-mono ml-0.5">
              {modLabel}1
            </kbd>
          </button>

          <button
            type="button"
            onClick={() => setView('apps')}
            className={`flex items-center gap-1.5 px-2.5 py-1 rounded text-xs transition-colors cursor-pointer shrink-0 whitespace-nowrap ${
              view === 'apps'
                ? 'bg-[#21252D] text-[#E6EAF0] font-medium'
                : 'text-[#8A94A6] hover:text-[#E6EAF0]'
            }`}
          >
            <AppWindow className="w-3.5 h-3.5 shrink-0" />
            应用关键文件
            <kbd className="hidden min-[720px]:inline text-[10px] text-[#687385] font-mono ml-0.5">
              {modLabel}2
            </kbd>
          </button>

          <button
            type="button"
            onClick={() => setView('storage')}
            className={`flex items-center gap-1.5 px-2.5 py-1 rounded text-xs transition-colors cursor-pointer shrink-0 whitespace-nowrap ${
              view === 'storage'
                ? 'bg-[#21252D] text-[#E6EAF0] font-medium'
                : 'text-[#8A94A6] hover:text-[#E6EAF0]'
            }`}
          >
            <HardDrive className="w-3.5 h-3.5 shrink-0" />
            磁盘空间分析
            <kbd className="hidden min-[720px]:inline text-[10px] text-[#687385] font-mono ml-0.5">
              {modLabel}3
            </kbd>
          </button>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          {updateInfo?.available && updateInfo.latest_version && (
            <button
              type="button"
              onClick={() => openSettings('about')}
              className="flex items-center gap-1.5 px-2.5 py-1 rounded text-[11px] font-medium bg-[#38BDF8]/15 text-[#38BDF8] border border-[#38BDF8]/40 hover:bg-[#38BDF8]/25 transition-colors cursor-pointer whitespace-nowrap shrink-0"
              title="点击一键下载安装并重启到最新版本"
            >
              <Download className="w-3 h-3 shrink-0" />
              发现新版本 v{updateInfo.latest_version}
            </button>
          )}
          {view === 'search' && (
            <button
              type="button"
              onClick={cycleSort}
              className="flex items-center gap-1.5 px-2.5 py-1 rounded text-[11px] text-[#B6C0D0] bg-[#1B1E24] border border-[#272B33] hover:border-[#38BDF8]/50 cursor-pointer whitespace-nowrap shrink-0"
            >
              <ArrowUpDown className="w-3 h-3 text-[#38BDF8] shrink-0" />
              {sortLabel[sortBy]}
            </button>
          )}
          {!isTauriRuntime() && (
            <span className="text-[10px] px-2 py-0.5 rounded bg-[#F59E0B]/15 text-[#F59E0B] whitespace-nowrap shrink-0">
              浏览器预览模式
            </span>
          )}
        </div>
      </nav>

      {/* 主内容区域 */}
      <main className="flex flex-1 min-h-0 min-w-0 overflow-hidden relative">
        {view === 'search' && (
          <SearchPane
            hits={searchResp?.hits ?? []}
            commands={commands}
            selectedIndex={selectedIdx}
            indexedRoots={stats?.roots ?? []}
            deepIndexing={deepIndexing}
            onSelect={setSelectedIdx}
            onOpen={(p) => void handleOpen(p)}
            onReveal={(p) => void handleReveal(p)}
            onCopy={(t) => void handleCopy(t)}
            onInspectDir={(dir) => {
              setStoragePath(dir);
              setView('storage');
            }}
            onInsertSyntax={insertSyntaxToken}
            onExecuteCommand={(cmd, secondary) => void handleExecuteCommand(cmd, secondary)}
            onOpenScopeModal={handleOpenScopeModal}
          />
        )}

        {view === 'apps' && (
          <AppsPane
            apps={apps}
            selectedIndex={selectedIdx}
            loading={appsLoading}
            onSelect={setSelectedIdx}
            onRefresh={() => void loadApps(query, true)}
            onOpen={(p) => void handleOpen(p)}
            onReveal={(p) => void handleReveal(p)}
            onCopy={(t) => void handleCopy(t)}
            onRunAsAdmin={(p) => void handleRunAsAdmin(p)}
            onRunUninstall={(p, args) => void handleRunUninstall(p, args)}
            onMoveToTrash={handleMoveToTrash}
            onOpenSystemSettings={() => void handleOpenSystemSettings()}
          />
        )}

        {view === 'storage' && (
          <StoragePane
            overview={storage}
            indexedRoots={stats?.roots ?? []}
            selectedIndex={selectedIdx}
            indexing={indexing}
            onSelect={setSelectedIdx}
            onDrillDown={(p) => setStoragePath(p)}
            onNavigateUp={() => setStoragePath(storage?.parent_path ?? undefined)}
            onSelectDisk={(p) => void handleSelectDisk(p)}
            onReindexPath={(p) => void handleReindex(p)}
            onReveal={(p) => void handleReveal(p)}
            onMoveToTrash={handleMoveToTrash}
          />
        )}

        {toast && (
          <div className="absolute bottom-3 right-4 px-3 py-1.5 rounded bg-[#21252D] border border-[#38BDF8]/50 text-xs text-[#E6EAF0] shadow-lg max-w-[80%] truncate">
            {toast}
          </div>
        )}
      </main>

      {/* 底部快捷键与索引引擎状态栏 */}
      <footer className="flex items-center justify-between gap-2 px-3 h-8 border-t border-[#272B33] bg-[#121418] text-[11px] text-[#7A8599] shrink-0 overflow-hidden whitespace-nowrap">
        <div className="flex items-center gap-2 min-w-0 overflow-hidden">
          <button
            type="button"
            onClick={() => openSettings('shortcuts')}
            title="点击打开快捷键设置（支持预设直选与自定义录制）"
            className="flex items-center gap-1 px-1.5 py-0.5 rounded hover:bg-[#1E232B] transition-colors cursor-pointer shrink-0 whitespace-nowrap"
          >
            <kbd
              className={`font-mono ${
                runtime?.active_shortcut ? 'text-[#38BDF8]' : 'text-[#F59E0B]'
              }`}
            >
              {runtime?.active_shortcut ?? '热键未生效·点击设置'}
            </kbd>
            <span className="hidden min-[740px]:inline">显隐</span>
          </button>
          <span className="hidden min-[680px]:inline shrink-0">
            <kbd className="font-mono text-[#B6C0D0]">↑↓</kbd> 选择
          </span>
          <span className="hidden min-[780px]:inline shrink-0">
            <kbd className="font-mono text-[#B6C0D0]">Enter</kbd> 打开
          </span>
          <span className="hidden min-[880px]:inline shrink-0">
            <kbd className="font-mono text-[#B6C0D0]">Tab</kbd> 解剖/定位
          </span>
          <span className="hidden min-[980px]:inline shrink-0">
            <kbd className="font-mono text-[#B6C0D0]">{modLabel}1/2/3</kbd> 切视图
          </span>
        </div>

        <div className="flex items-center gap-2 tabular-nums shrink-0">
          <button
            type="button"
            onClick={() => void handleReconnectService()}
            title={
              runtime?.service_connected
                ? `已通过 ${runtime.ipc_endpoint} 直连后台常驻服务（点击刷新）`
                : isMac && runtime?.watcher.active
                  ? `内置引擎运行中（原生 ${runtime.watcher.backend} 实时增量监听，点击刷新状态）`
                  : `未连接后台服务，当前使用内置索引（点击尝试连接 ${runtime?.ipc_endpoint ?? 'IPC'}）`
            }
            className="flex items-center gap-1.5 px-1.5 py-0.5 rounded hover:bg-[#1E232B] transition-colors cursor-pointer shrink-0 whitespace-nowrap"
          >
            <span
              className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                runtime?.service_connected ? 'bg-emerald-400' : 'bg-[#38BDF8]'
              }`}
            />
            <span className={runtime?.service_connected ? 'text-emerald-300' : 'text-[#94A3B8]'}>
              {runtime?.service_connected ? 'IPC 服务' : '内置引擎'}
            </span>
          </button>

          {runtime?.watcher.active && (
            <span
              className="hidden min-[920px]:flex items-center gap-1 text-[#7A8599] shrink-0"
              title={`实时增量监听后端: ${runtime.watcher.backend}`}
            >
              <Radio className="w-3 h-3 text-emerald-400 shrink-0" />
              {runtime.watcher.backend}
              {runtime.watcher.events_applied > 0 ? ` (+${runtime.watcher.events_applied})` : ''}
            </span>
          )}

          {stats ? (
            <button
              type="button"
              onClick={handleOpenScopeModal}
              title={`当前索引目录：\n${stats.roots.join('\n') || '（暂无）'}${bgScanStatus ? `\n\n${bgScanStatus}` : ''}\n（点击管理索引范围与后台服务）`}
              className="flex items-center gap-1.5 px-1.5 py-0.5 rounded hover:bg-[#1E232B] hover:text-[#E6EAF0] transition-colors cursor-pointer shrink-0 whitespace-nowrap"
            >
              <FolderSearch
                className={`w-3 h-3 text-[#38BDF8] shrink-0 ${
                  (runtime?.indexing_initial && stats.total_entries === 0) || bgScanStatus
                    ? 'animate-pulse'
                    : ''
                }`}
              />
              {runtime?.indexing_initial && stats.total_entries === 0 ? (
                <span>
                  索引范围 · {stats.roots.length} 目录 · 正在扫描...
                </span>
              ) : (
                <span>
                  索引范围 · {stats.roots.length} 目录
                  <span className="hidden min-[720px]:inline">
                    {' '}
                    · {stats.total_entries.toLocaleString()} 项 · {formatBytes(stats.total_size)}
                  </span>
                </span>
              )}
              {bgScanStatus ? (
                <span className="hidden min-[860px]:inline text-[10px] text-[#38BDF8] animate-pulse">
                  · 后台扩盘中
                </span>
              ) : (
                deepIndexing && (
                  <span className="hidden min-[900px]:inline text-[10px] text-[#38BDF8] animate-pulse">
                    · 补全中
                  </span>
                )
              )}
            </button>
          ) : (
            <button
              type="button"
              onClick={handleOpenScopeModal}
              className="flex items-center gap-1.5 hover:text-[#E6EAF0] cursor-pointer shrink-0 whitespace-nowrap"
            >
              <FolderSearch className="w-3 h-3 text-[#38BDF8] animate-pulse shrink-0" />
              正在初始化索引...
            </button>
          )}
          <button
            type="button"
            onClick={() => void handleCheckUpdate(true)}
            title="点击检查 FileX 新版本并支持一键更新"
            className={`px-1.5 py-0.5 rounded font-mono hover:bg-[#1E232B] transition-colors cursor-pointer shrink-0 whitespace-nowrap ${
              updateInfo?.available
                ? 'text-[#38BDF8] font-medium'
                : 'text-[#7A8599] hover:text-[#E6EAF0]'
            }`}
          >
            v{runtime?.app_version ?? '0.2.2'}
            {updateInfo?.available ? ' · 有更新' : ''}
          </button>
        </div>
      </footer>

      {settingsOpen && (
        <SettingsModal
          initialTab={settingsTab}
          isMac={isMac}
          runtime={runtime}
          stats={stats}
          indexing={indexing}
          deepIndexing={deepIndexing}
          bgScanStatus={bgScanStatus}
          serviceBusy={serviceBusy}
          updateInfo={updateInfo}
          updateChecking={updateChecking}
          updateInstalling={updateInstalling}
          updateProgress={updateProgress}
          updateError={updateError}
          onClose={() => setSettingsOpen(false)}
          onSetShortcut={handleSetShortcut}
          onApplyIndexRoots={handleApplyIndexRoots}
          onUpdateIndexPrefs={handleUpdateIndexPrefs}
          onToggleAutoHide={handleToggleAutoHide}
          onToggleAutostart={handleToggleAutostart}
          onTogglePin={handleSetPin}
          onReconnectService={handleReconnectService}
          onInstallService={handleInstallService}
          onUninstallService={handleUninstallService}
          onOpenConfigDir={handleOpenConfigDir}
          onCheckUpdate={() => handleCheckUpdate(false)}
          onInstallUpdate={handleInstallUpdate}
        />
      )}
    </div>
  );
}
