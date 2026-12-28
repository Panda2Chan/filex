import { useEffect, useRef, useState } from 'react';
import {
  AlertCircle,
  Check,
  CheckCircle2,
  Download,
  FolderOpen,
  FolderPlus,
  FolderSearch,
  HardDrive,
  Info,
  Keyboard,
  Radio,
  RefreshCw,
  ShieldCheck,
  Sliders,
  Sparkles,
  Trash2,
  X,
  Zap,
} from 'lucide-react';
import { filexApi } from '../lib/bridge';
import { formatBytes } from '../lib/format';
import type {
  IndexStats,
  RuntimeStatus,
  SuggestedRoot,
  UpdateInfo,
  UpdateProgressPayload,
} from '../types';
import { BrandMark } from './BrandMark';

export type SettingsTab = 'shortcuts' | 'indexing' | 'general' | 'about';

interface SettingsModalProps {
  initialTab: SettingsTab;
  isMac: boolean;
  runtime: RuntimeStatus | null;
  stats: IndexStats | null;
  indexing: boolean;
  deepIndexing: boolean;
  bgScanStatus: string | null;
  serviceBusy: boolean;
  updateInfo: UpdateInfo | null;
  updateChecking: boolean;
  updateInstalling: boolean;
  updateProgress: UpdateProgressPayload | null;
  updateError: string | null;
  onClose: () => void;
  onSetShortcut: (preset: string) => Promise<{ preset: string; label: string }>;
  onApplyIndexRoots: (roots: string[]) => Promise<void>;
  onUpdateIndexPrefs: (
    indexAllVolumes: boolean,
    backgroundDeepIndex: boolean,
    indexHeavyDirs?: boolean,
    persistIndexSnapshot?: boolean,
  ) => Promise<void>;
  onToggleAutoHide: (enabled: boolean) => Promise<void>;
  onToggleAutostart: (enabled: boolean) => Promise<void>;
  onTogglePin: (pinned: boolean) => Promise<void>;
  onReconnectService: () => Promise<void>;
  onInstallService: () => Promise<void>;
  onUninstallService: () => Promise<void>;
  onOpenConfigDir: () => Promise<void>;
  onCheckUpdate: () => Promise<void>;
  onInstallUpdate: () => Promise<void>;
}

interface PresetOption {
  preset: string;
  label: string;
  hint?: string;
}

function cleanDisplayPath(raw: string): string {
  const s = raw.trim();
  if (s.startsWith('\\\\?\\UNC\\')) return `\\\\${s.slice(8)}`;
  if (s.startsWith('\\\\?\\')) return s.slice(4);
  return s;
}

function normalizeRootKey(raw: string): string {
  let s = cleanDisplayPath(raw);
  if (/^[a-zA-Z]:/.test(s)) {
    s = s.replace(/\//g, '\\').toLowerCase();
    while (s.length > 3 && s.endsWith('\\')) s = s.slice(0, -1);
    if (s.length === 2 && s.endsWith(':')) s = `${s}\\`;
    return s;
  }
  while (s.length > 1 && s.endsWith('/')) s = s.slice(0, -1);
  return s;
}

function dedupCleanPaths(paths: string[]): string[] {
  const seen = new Set<string>();
  const result: string[] = [];
  for (const raw of paths) {
    const clean = cleanDisplayPath(raw);
    if (!clean) continue;
    const key = normalizeRootKey(clean);
    if (!seen.has(key)) {
      seen.add(key);
      result.push(clean);
    }
  }
  return result;
}

function mapKeyboardCodeToToken(code: string): { token: string; display: string; isFn: boolean } | null {
  if (code === 'Space') return { token: 'space', display: 'Space', isFn: false };
  if (code === 'Tab') return { token: 'tab', display: 'Tab', isFn: false };
  if (code === 'Backquote') return { token: 'backquote', display: '`', isFn: false };
  if (code === 'Minus') return { token: 'minus', display: '-', isFn: false };
  if (code === 'Equal') return { token: 'equal', display: '=', isFn: false };
  if (code === 'BracketLeft') return { token: 'bracketleft', display: '[', isFn: false };
  if (code === 'BracketRight') return { token: 'bracketright', display: ']', isFn: false };
  if (code === 'Backslash') return { token: 'backslash', display: '\\', isFn: false };
  if (code === 'Semicolon') return { token: 'semicolon', display: ';', isFn: false };
  if (code === 'Quote') return { token: 'quote', display: "'", isFn: false };
  if (code === 'Comma') return { token: 'comma', display: ',', isFn: false };
  if (code === 'Period') return { token: 'period', display: '.', isFn: false };
  if (code === 'Slash') return { token: 'slash', display: '/', isFn: false };
  if (/^Key[A-Z]$/.test(code)) {
    const ch = code.slice(3);
    return { token: ch.toLowerCase(), display: ch, isFn: false };
  }
  if (/^Digit[0-9]$/.test(code)) {
    const d = code.slice(5);
    return { token: d, display: d, isFn: false };
  }
  if (/^F([1-9]|1[0-2])$/.test(code)) {
    return { token: code.toLowerCase(), display: code, isFn: true };
  }
  return null;
}

function ToggleRow({
  title,
  description,
  checked,
  disabled,
  onChange,
}: {
  title: string;
  description: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (next: boolean) => void;
}) {
  return (
    <div className="flex items-center justify-between gap-4 rounded-md border border-[#272B33] bg-[#14161A] px-3.5 py-2.5">
      <div className="min-w-0 flex-1">
        <div className="text-xs font-medium text-[#E6EAF0]">{title}</div>
        <p className="text-[11px] text-[#7A8599] mt-0.5 leading-relaxed">{description}</p>
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        disabled={disabled}
        onClick={() => onChange(!checked)}
        className={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors cursor-pointer disabled:opacity-45 ${
          checked ? 'bg-[#38BDF8]' : 'bg-[#2B313C]'
        }`}
      >
        <span
          className={`inline-block h-3.5 w-3.5 rounded-full bg-[#0E1319] transition-transform ${
            checked ? 'translate-x-4.5' : 'translate-x-1'
          }`}
        />
      </button>
    </div>
  );
}

export function SettingsModal({
  initialTab,
  isMac,
  runtime,
  stats,
  indexing,
  deepIndexing,
  bgScanStatus,
  serviceBusy,
  updateInfo,
  updateChecking,
  updateInstalling,
  updateProgress,
  updateError,
  onClose,
  onSetShortcut,
  onApplyIndexRoots,
  onUpdateIndexPrefs,
  onToggleAutoHide,
  onToggleAutostart,
  onTogglePin,
  onReconnectService,
  onInstallService,
  onUninstallService,
  onOpenConfigDir,
  onCheckUpdate,
  onInstallUpdate,
}: SettingsModalProps) {
  const [tab, setTab] = useState<SettingsTab>(initialTab);
  const [recording, setRecording] = useState(false);
  const [shortcutBusy, setShortcutBusy] = useState(false);
  const [shortcutFeedback, setShortcutFeedback] = useState<{
    kind: 'ok' | 'err';
    text: string;
  } | null>(null);

  const [selectedRoots, setSelectedRoots] = useState<string[]>(() =>
    dedupCleanPaths(stats?.roots ?? []),
  );
  const [suggested, setSuggested] = useState<SuggestedRoot[]>([]);
  const [customPath, setCustomPath] = useState('');
  const [prefsBusy, setPrefsBusy] = useState(false);
  const [autostartBusy, setAutostartBusy] = useState(false);
  const userEditedRootsRef = useRef(false);

  const presets: PresetOption[] = isMac
    ? [
        { preset: 'alt+space', label: 'Option+Space', hint: '默认推荐' },
        { preset: 'alt+shift+space', label: 'Option+Shift+Space', hint: '防冲突' },
        { preset: 'ctrl+shift+space', label: 'Ctrl+Shift+Space' },
        { preset: 'super+shift+space', label: 'Cmd+Shift+Space' },
        { preset: 'alt+f', label: 'Option+F' },
        { preset: 'alt+q', label: 'Option+Q' },
      ]
    : [
        { preset: 'alt+space', label: 'Alt+Space', hint: '默认推荐' },
        { preset: 'alt+shift+space', label: 'Alt+Shift+Space', hint: '防冲突推荐' },
        { preset: 'ctrl+shift+space', label: 'Ctrl+Shift+Space' },
        { preset: 'ctrl+alt+space', label: 'Ctrl+Alt+Space' },
        { preset: 'alt+f', label: 'Alt+F' },
        { preset: 'alt+q', label: 'Alt+Q' },
        { preset: 'ctrl+alt+f', label: 'Ctrl+Alt+F' },
      ];

  useEffect(() => {
    setTab(initialTab);
  }, [initialTab]);

  useEffect(() => {
    if (!userEditedRootsRef.current) {
      setSelectedRoots(dedupCleanPaths(stats?.roots ?? []));
    }
  }, [stats?.roots]);

  useEffect(() => {
    void filexApi.getSuggestedRoots().then(setSuggested).catch(console.error);
  }, []);

  const applyShortcut = async (preset: string) => {
    setShortcutBusy(true);
    setShortcutFeedback(null);
    try {
      const res = await onSetShortcut(preset);
      setShortcutFeedback({
        kind: 'ok',
        text: `已切换为 ${res.label} 并自动保存，重启后继续生效`,
      });
    } catch (err) {
      setShortcutFeedback({
        kind: 'err',
        text: String(err),
      });
    } finally {
      setShortcutBusy(false);
    }
  };

  // 自定义快捷键键盘录制（捕获阶段拦截，避免触发主界面导航热键）
  useEffect(() => {
    if (!recording) return;
    const onCaptureKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();

      if (e.key === 'Escape') {
        setRecording(false);
        return;
      }

      if (['Control', 'Shift', 'Alt', 'Meta', 'OS'].includes(e.key)) {
        return;
      }

      const mapped = mapKeyboardCodeToToken(e.code);
      if (!mapped) {
        setShortcutFeedback({
          kind: 'err',
          text: `暂不支持按键 ${e.code}，请使用字母、数字、Space、符号键或 F1–F12`,
        });
        return;
      }

      const hasAnyMod = e.ctrlKey || e.altKey || e.shiftKey || e.metaKey;
      if (!hasAnyMod && !mapped.isFn) {
        setShortcutFeedback({
          kind: 'err',
          text: '普通按键需要搭配 Ctrl / Alt / Shift 修饰键（或直接按 F1–F12 功能键）',
        });
        return;
      }

      const parts: string[] = [];
      if (e.ctrlKey) parts.push('ctrl');
      if (e.altKey) parts.push('alt');
      if (e.shiftKey) parts.push('shift');
      if (e.metaKey) parts.push('super');
      parts.push(mapped.token);

      setRecording(false);
      void applyShortcut(parts.join('+'));
    };

    window.addEventListener('keydown', onCaptureKeyDown, true);
    return () => window.removeEventListener('keydown', onCaptureKeyDown, true);
  }, [recording]);

  // 非录制状态下按 Esc 关闭设置弹窗
  useEffect(() => {
    const onEsc = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !recording && !updateInstalling) {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener('keydown', onEsc, true);
    return () => window.removeEventListener('keydown', onEsc, true);
  }, [onClose, recording, updateInstalling]);

  const isRootSelected = (path: string) => {
    const key = normalizeRootKey(path);
    return selectedRoots.some((p) => normalizeRootKey(p) === key);
  };

  const toggleRoot = (path: string) => {
    userEditedRootsRef.current = true;
    const clean = cleanDisplayPath(path);
    const key = normalizeRootKey(clean);
    setSelectedRoots((prev) =>
      prev.some((p) => normalizeRootKey(p) === key)
        ? prev.filter((p) => normalizeRootKey(p) !== key)
        : [...prev, clean],
    );
  };

  const handleSelectAllDisks = () => {
    const diskPaths = suggested
      .filter((s) => /^[a-zA-Z]:\\?$/.test(s.path.trim()))
      .map((s) => s.path);
    if (diskPaths.length === 0) return;
    userEditedRootsRef.current = true;
    setSelectedRoots((prev) => dedupCleanPaths([...prev, ...diskPaths]));
  };

  const handleAddCustomRoot = (e: React.FormEvent) => {
    e.preventDefault();
    const p = cleanDisplayPath(customPath);
    if (!p) return;
    userEditedRootsRef.current = true;
    const key = normalizeRootKey(p);
    setSelectedRoots((prev) =>
      prev.some((x) => normalizeRootKey(x) === key) ? prev : [...prev, p],
    );
    setCustomPath('');
  };

  const handleToggleIndexPref = async (
    nextAllVolumes: boolean,
    nextDeep: boolean,
    nextHeavy?: boolean,
    nextPersist?: boolean,
  ) => {
    setPrefsBusy(true);
    try {
      await onUpdateIndexPrefs(nextAllVolumes, nextDeep, nextHeavy, nextPersist);
      if (nextAllVolumes) {
        userEditedRootsRef.current = false;
      }
    } finally {
      setPrefsBusy(false);
    }
  };

  const navItems: { id: SettingsTab; label: string; icon: React.ReactNode }[] = [
    { id: 'shortcuts', label: '快捷键', icon: <Keyboard className="w-3.5 h-3.5 shrink-0" /> },
    { id: 'indexing', label: '索引与后台', icon: <FolderSearch className="w-3.5 h-3.5 shrink-0" /> },
    { id: 'general', label: '常规与窗口', icon: <Sliders className="w-3.5 h-3.5 shrink-0" /> },
    { id: 'about', label: '关于与更新', icon: <Info className="w-3.5 h-3.5 shrink-0" /> },
  ];

  const activePreset = runtime?.active_shortcut_preset ?? null;
  const hasUpdate = Boolean(updateInfo?.available && updateInfo.latest_version);
  const updatePct = updateProgress?.percent ?? 0;
  const modLabel = isMac ? '⌘' : 'Ctrl+';

  return (
    <div
      className="fixed inset-0 z-50 bg-black/60 flex items-center justify-center p-3 sm:p-4"
      onClick={() => {
        if (!updateInstalling && !recording) onClose();
      }}
    >
      <div
        className="w-full max-w-[680px] h-[min(560px,86vh)] rounded-lg bg-[#181B20] border border-[#2D333E] shadow-2xl overflow-hidden flex flex-col"
        onClick={(e) => e.stopPropagation()}
      >
        {/* 顶栏 */}
        <div className="flex items-center justify-between px-4 py-3 border-b border-[#272B33] bg-[#14161A] shrink-0">
          <div className="flex items-center gap-2">
            <Sliders className="w-4 h-4 text-[#38BDF8]" />
            <h3 className="text-sm font-semibold text-[#E6EAF0]">FileX 设置</h3>
            <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-[#21252D] text-[#8A94A6]">
              v{runtime?.app_version ?? '0.2.2'}
            </span>
          </div>
          {!updateInstalling && (
            <button
              type="button"
              onClick={onClose}
              className="p-1 rounded text-[#7A8599] hover:text-[#E6EAF0] hover:bg-[#242830] cursor-pointer"
              title="关闭设置 (Esc)"
            >
              <X className="w-4 h-4" />
            </button>
          )}
        </div>

        {/* 主体：左侧分组导航 + 右侧配置内容 */}
        <div className="flex flex-col sm:flex-row flex-1 min-h-0 overflow-hidden">
          <aside className="flex sm:flex-col gap-1 p-2 sm:w-[152px] shrink-0 border-b sm:border-b-0 sm:border-r border-[#272B33] bg-[#14161A]/70 overflow-x-auto sm:overflow-y-auto">
            {navItems.map((item) => {
              const active = tab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => {
                    setRecording(false);
                    setTab(item.id);
                  }}
                  className={`flex items-center gap-2 px-2.5 py-2 rounded text-xs transition-colors cursor-pointer whitespace-nowrap ${
                    active
                      ? 'bg-[#21252D] text-[#E6EAF0] font-medium border border-[#38BDF8]/35'
                      : 'text-[#8A94A6] hover:text-[#E6EAF0] hover:bg-[#1B1F27] border border-transparent'
                  }`}
                >
                  <span className={active ? 'text-[#38BDF8]' : 'text-[#7A8599]'}>{item.icon}</span>
                  <span>{item.label}</span>
                  {item.id === 'about' && hasUpdate && (
                    <span className="ml-auto w-1.5 h-1.5 rounded-full bg-[#38BDF8] shrink-0" />
                  )}
                </button>
              );
            })}
          </aside>

          <div className="flex-1 min-w-0 overflow-y-auto p-4 space-y-4">
            {/* Tab 1: 全局快捷键 */}
            {tab === 'shortcuts' && (
              <div className="space-y-4">
                <div className="rounded-md border border-[#272B33] bg-[#14161A] p-3.5 space-y-3">
                  <div className="flex items-center justify-between gap-2">
                    <div>
                      <div className="text-xs font-medium text-[#E6EAF0]">全局唤起 / 隐藏快捷键</div>
                      <p className="text-[11px] text-[#7A8599] mt-0.5">
                        任意窗口下按下该组合键即可瞬间弹出或隐藏 FileX，修改后自动保存
                      </p>
                    </div>
                    <span
                      className={`px-2.5 py-1 rounded font-mono text-xs border shrink-0 ${
                        runtime?.active_shortcut
                          ? 'bg-[#38BDF8]/15 text-[#38BDF8] border-[#38BDF8]/40'
                          : 'bg-[#F59E0B]/15 text-[#F59E0B] border-[#F59E0B]/40'
                      }`}
                    >
                      {runtime?.active_shortcut ?? '未生效'}
                    </span>
                  </div>

                  {/* 自定义录制 */}
                  <div className="flex flex-wrap items-center gap-2 pt-1">
                    <button
                      type="button"
                      disabled={shortcutBusy}
                      onClick={() => {
                        setShortcutFeedback(null);
                        setRecording((r) => !r);
                      }}
                      className={`flex-1 min-w-[200px] px-3 py-2 rounded text-xs font-medium border transition-colors cursor-pointer text-center ${
                        recording
                          ? 'bg-[#38BDF8]/20 text-[#38BDF8] border-[#38BDF8] animate-pulse'
                          : 'bg-[#1D222B] text-[#E6EAF0] border-[#2F3643] hover:border-[#38BDF8]/60'
                      }`}
                    >
                      {recording
                        ? '请直接按下目标组合键（如 Alt+Q / Ctrl+Alt+Space / F8，Esc 取消）...'
                        : '点击录制自定义快捷键'}
                    </button>
                    {recording && (
                      <button
                        type="button"
                        onClick={() => setRecording(false)}
                        className="px-2.5 py-2 rounded text-xs bg-[#21252D] text-[#B6C0D0] border border-[#2D333E] hover:text-[#E6EAF0] cursor-pointer"
                      >
                        取消
                      </button>
                    )}
                  </div>

                  {shortcutFeedback && (
                    <div
                      className={`flex items-start gap-2 rounded px-3 py-2 text-[11px] leading-relaxed border ${
                        shortcutFeedback.kind === 'ok'
                          ? 'bg-emerald-500/10 border-emerald-500/35 text-emerald-300'
                          : 'bg-[#F59E0B]/10 border-[#F59E0B]/40 text-[#FCD34D]'
                      }`}
                    >
                      {shortcutFeedback.kind === 'ok' ? (
                        <CheckCircle2 className="w-3.5 h-3.5 shrink-0 mt-0.5" />
                      ) : (
                        <AlertCircle className="w-3.5 h-3.5 shrink-0 mt-0.5" />
                      )}
                      <span>{shortcutFeedback.text}</span>
                    </div>
                  )}
                </div>

                {/* 推荐预设直选（避开系统占用的 Win+Shift+Space） */}
                <div className="space-y-2">
                  <div className="text-[11px] font-medium text-[#8A94A6]">常用推荐预设（点击即切）</div>
                  <div className="grid grid-cols-2 gap-1.5">
                    {presets.map((item) => {
                      const isActive = activePreset === item.preset;
                      return (
                        <button
                          key={item.preset}
                          type="button"
                          disabled={shortcutBusy}
                          onClick={() => {
                            setRecording(false);
                            void applyShortcut(item.preset);
                          }}
                          className={`flex items-center justify-between gap-2 px-3 py-2 rounded border text-left transition-colors cursor-pointer disabled:opacity-50 ${
                            isActive
                              ? 'bg-[#1D2836] border-[#38BDF8]/70 text-[#E6EAF0]'
                              : 'bg-[#14161A] border-[#272B33] text-[#CBD5E1] hover:border-[#3A4352]'
                          }`}
                        >
                          <div className="min-w-0">
                            <div className="text-xs font-mono font-medium truncate">{item.label}</div>
                            {item.hint && (
                              <div className="text-[10px] text-[#7A8599] mt-0.5">{item.hint}</div>
                            )}
                          </div>
                          {isActive && <Check className="w-3.5 h-3.5 text-[#38BDF8] shrink-0" />}
                        </button>
                      );
                    })}
                  </div>
                </div>

                {/* 应用内快捷键速查 */}
                <div className="space-y-2">
                  <div className="text-[11px] font-medium text-[#8A94A6]">应用内快捷操作</div>
                  <div className="grid grid-cols-2 gap-1.5 text-[11px]">
                    {[
                      [`${modLabel}1 / 2 / 3`, '切换全局搜索 / 应用 / 磁盘视图'],
                      [`${modLabel},`, '打开设置界面'],
                      ['↑ / ↓', '上下切换选中条目'],
                      ['Enter', '打开文件 / 启动直达应用'],
                      ['Tab', '定位文件 / 解剖应用 / 钻取目录'],
                      [`${modLabel}Shift+C`, '复制完整路径或结果'],
                    ].map(([k, desc]) => (
                      <div
                        key={k}
                        className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded bg-[#14161A] border border-[#272B33]/80"
                      >
                        <span className="text-[#8A94A6] truncate">{desc}</span>
                        <kbd className="font-mono text-[10px] text-[#CBD5E1] bg-[#1E232B] px-1.5 py-0.5 rounded shrink-0">
                          {k}
                        </kbd>
                      </div>
                    ))}
                  </div>
                </div>
              </div>
            )}

            {/* Tab 2: 索引与后台扫描 */}
            {tab === 'indexing' && (
              <div className="space-y-4">
                {/* 实时索引状态总览 */}
                <div className="rounded-md border border-[#272B33] bg-[#14161A] px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2 text-[11px]">
                  <div className="flex items-center gap-2 text-[#CBD5E1] tabular-nums">
                    <HardDrive className="w-3.5 h-3.5 text-[#38BDF8] shrink-0" />
                    <span>
                      已索引 <strong>{stats?.roots.length ?? 0}</strong> 个目录 ·{' '}
                      <strong>{(stats?.total_entries ?? 0).toLocaleString()}</strong> 项 ·{' '}
                      <strong>{formatBytes(stats?.total_size ?? 0)}</strong>
                    </span>
                  </div>
                  <span className="font-mono text-[10px] px-2 py-0.5 rounded bg-[#1E232B] text-[#8A94A6]">
                    {runtime?.indexing_initial
                      ? '后台首扫中...'
                      : bgScanStatus
                        ? '逐盘静默扩盘中...'
                        : deepIndexing
                          ? '后台深度补全中...'
                          : stats?.scanner_backend ?? 'embedded'}
                  </span>
                </div>

                {bgScanStatus && (
                  <div className="rounded-md border border-[#38BDF8]/35 bg-[#13202D] px-3 py-2 flex items-center gap-2 text-[11px] text-[#7DD3FC]">
                    <RefreshCw className="w-3.5 h-3.5 shrink-0 animate-spin text-[#38BDF8]" />
                    <span className="truncate">{bgScanStatus}（不影响当前搜索，每扫完一盘自动热更新）</span>
                  </div>
                )}

                {/* Windows 内置极速全盘后台服务 / macOS 原生 FSEvents 实时监听卡片 */}
                {isMac ? (
                  <div className="rounded-md border border-[#272B33] bg-[#14161A] p-3.5 space-y-2">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex items-center gap-2 min-w-0">
                        <Radio
                          className={`w-3.5 h-3.5 shrink-0 ${
                            runtime?.watcher.active ? 'text-emerald-400' : 'text-[#38BDF8]'
                          }`}
                        />
                        <div className="text-xs font-medium text-[#E6EAF0] truncate">
                          macOS 原生 FSEvents 实时增量监听
                        </div>
                        <span
                          className={`text-[10px] px-1.5 py-0.5 rounded shrink-0 ${
                            runtime?.watcher.active
                              ? 'bg-emerald-500/15 text-emerald-300 border border-emerald-500/35'
                              : 'bg-[#21252D] text-[#8A94A6] border border-[#2D333E]'
                          }`}
                        >
                          {runtime?.watcher.active ? '已开启实时同步' : '随索引自动挂载'}
                        </span>
                      </div>
                      {runtime?.watcher.active && (
                        <span className="text-[11px] font-mono text-emerald-300/90 shrink-0 tabular-nums">
                          {runtime.watcher.backend} · 已同步 {runtime.watcher.events_applied} 条
                        </span>
                      )}
                    </div>
                    <p className="text-[11px] text-[#7A8599] leading-relaxed">
                      macOS 版已直接在内置引擎中接入系统原生{' '}
                      <code className="text-[#CBD5E1]">FSEvents</code>{' '}
                      内核事件流，无需安装独立后台服务或授权提权；文件新建、修改、重命名与删除会自动秒级同步到内存索引并实时更新目录体积。
                    </p>
                  </div>
                ) : (
                  <div className="rounded-md border border-[#272B33] bg-[#14161A] p-3.5 space-y-2.5">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex items-center gap-2 min-w-0">
                        <Zap
                          className={`w-3.5 h-3.5 shrink-0 ${
                            runtime?.service_connected ? 'text-emerald-400' : 'text-[#38BDF8]'
                          }`}
                        />
                        <div className="text-xs font-medium text-[#E6EAF0] truncate">
                          Windows 极速全盘后台服务（filex-service）
                        </div>
                        <span
                          className={`text-[10px] px-1.5 py-0.5 rounded shrink-0 ${
                            runtime?.service_connected
                              ? 'bg-emerald-500/15 text-emerald-300 border border-emerald-500/35'
                              : runtime?.service_installed
                                ? 'bg-[#F59E0B]/15 text-[#FCD34D] border border-[#F59E0B]/35'
                                : 'bg-[#21252D] text-[#8A94A6] border border-[#2D333E]'
                          }`}
                        >
                          {runtime?.service_connected
                            ? '已运行并直连'
                            : runtime?.service_installed
                              ? '已安装未连接'
                              : '未启用'}
                        </span>
                      </div>

                      <div className="flex items-center gap-1.5 shrink-0">
                        {runtime?.service_installed ? (
                          <>
                            {!runtime.service_connected && (
                              <button
                                type="button"
                                disabled={serviceBusy}
                                onClick={() => void onInstallService()}
                                className="flex items-center gap-1 px-2.5 py-1 rounded text-[11px] font-medium bg-[#38BDF8] text-[#0E1319] hover:bg-[#56C8FA] disabled:opacity-45 cursor-pointer"
                              >
                                <RefreshCw className={`w-3 h-3 ${serviceBusy ? 'animate-spin' : ''}`} />
                                {serviceBusy ? '处理中...' : '启动 / 修复服务'}
                              </button>
                            )}
                            <button
                              type="button"
                              disabled={serviceBusy}
                              onClick={() => void onUninstallService()}
                              className="flex items-center gap-1 px-2.5 py-1 rounded text-[11px] bg-[#21252D] text-[#FCD34D] border border-[#F59E0B]/40 hover:bg-[#F59E0B]/15 disabled:opacity-45 cursor-pointer"
                            >
                              <Trash2 className="w-3 h-3" />
                              {serviceBusy ? '卸载中...' : '停止并彻底卸载'}
                            </button>
                          </>
                        ) : (
                          <button
                            type="button"
                            disabled={serviceBusy || !runtime?.service_bundled}
                            onClick={() => void onInstallService()}
                            title={
                              runtime?.service_bundled
                                ? '弹窗授权一次即可注册开机后台服务，免 UAC 直读 NTFS $MFT 秒扫全盘'
                                : '当前运行目录未找到内置 filex-service.exe，请通过 Windows 安装包安装后一键启用'
                            }
                            className="flex items-center gap-1 px-2.5 py-1 rounded text-[11px] font-medium bg-[#38BDF8] text-[#0E1319] hover:bg-[#56C8FA] disabled:opacity-40 cursor-pointer"
                          >
                            <Zap className="w-3 h-3" />
                            {serviceBusy
                              ? '正在授权启动...'
                              : runtime?.service_bundled
                                ? '一键启用极速服务 (1次 UAC)'
                                : '仅安装包可用'}
                          </button>
                        )}
                      </div>
                    </div>
                    <p className="text-[11px] text-[#7A8599] leading-relaxed">
                      启用后仅需授权一次 UAC，即可以 SYSTEM 权限常驻后台免弹窗直读全部磁盘 NTFS
                      <code className="text-[#CBD5E1] mx-1">$MFT</code>（秒级全盘建索）并开启 USN
                      日志实时增量同步；纯内存运行不写任何磁盘索引库，卸载 FileX 时自动停止并彻底清除服务。
                    </p>
                  </div>
                )}

                {/* 后台静默建索策略开关 */}
                <div className="space-y-2">
                  <ToggleRow
                    title="启动时自动后台静默索引全部本地磁盘"
                    description={
                      isMac
                        ? '默认开启。启动瞬间先扫描用户常用文件夹立即可搜，随后后台自动补齐其余目录与应用程序。'
                        : '默认开启。首次打开 <1 秒先扫常用目录立即可搜，随后后台按「数据盘优先、C 盘殿后」逐盘静默扩展至全部本地磁盘，完全不阻塞使用。'
                    }
                    checked={Boolean(runtime?.index_all_volumes)}
                    disabled={prefsBusy}
                    onChange={(next) =>
                      void handleToggleIndexPref(
                        next,
                        runtime?.background_deep_index ?? true,
                        runtime?.index_heavy_dirs ?? false,
                        runtime?.persist_index_snapshot ?? true,
                      )
                    }
                  />
                  <ToggleRow
                    title="持久化压缩索引快照（冷启动秒开）"
                    description={
                      runtime?.snapshot_size_bytes
                        ? `默认开启。将索引树以 LZ4 压缩保存在配置目录 index.bin（当前 ${formatBytes(runtime.snapshot_size_bytes)}${runtime.loaded_from_snapshot ? ' · 本次已秒载命中' : ''}），重启零等待秒搜并在后台静默校准；关闭后立即删除快照文件。`
                        : '默认开启。将内存索引以 LZ4 压缩保存在配置目录 index.bin（通常仅几 MB），下次重启 <200ms 秒加载并后台静默校准；卸载时一并清理零残留。'
                    }
                    checked={runtime?.persist_index_snapshot ?? true}
                    disabled={prefsBusy}
                    onChange={(next) =>
                      void handleToggleIndexPref(
                        Boolean(runtime?.index_all_volumes),
                        runtime?.background_deep_index ?? true,
                        runtime?.index_heavy_dirs ?? false,
                        next,
                      )
                    }
                  />
                  <ToggleRow
                    title="后台静默汇总重型目录精确体积"
                    description={
                      isMac
                        ? '默认开启。后台并行汇总 node_modules、target、Pods 等重型依赖目录的总体积挂到目录节点上，磁盘分析 100% 精准且不暴涨内存。'
                        : '默认开启。后台并行汇总 node_modules、target、WinSxS 等重型目录的总体积挂到目录节点上，磁盘分析 100% 精准且不暴涨内存。'
                    }
                    checked={runtime?.background_deep_index ?? true}
                    disabled={prefsBusy}
                    onChange={(next) =>
                      void handleToggleIndexPref(
                        Boolean(runtime?.index_all_volumes),
                        next,
                        runtime?.index_heavy_dirs ?? false,
                        runtime?.persist_index_snapshot ?? true,
                      )
                    }
                  />
                  <ToggleRow
                    title="展开索引依赖目录内部碎文件（node_modules / target 等）"
                    description="默认关闭（推荐）。关闭时仅汇总目录总大小并在空间分析点击时按需钻取，可减少 70%~90% 内存占用；仅在你需要直接全局搜索依赖包内部源码时开启。"
                    checked={Boolean(runtime?.index_heavy_dirs)}
                    disabled={prefsBusy}
                    onChange={(next) =>
                      void handleToggleIndexPref(
                        Boolean(runtime?.index_all_volumes),
                        runtime?.background_deep_index ?? true,
                        next,
                        runtime?.persist_index_snapshot ?? true,
                      )
                    }
                  />
                </div>

                {/* 常用位置一键勾选 */}
                {suggested.length > 0 && (
                  <div className="space-y-2">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[11px] font-medium text-[#8A94A6]">
                        索引目录范围（一键勾选）
                      </span>
                      {!isMac && (
                        <button
                          type="button"
                          onClick={handleSelectAllDisks}
                          className="text-[11px] text-[#38BDF8] hover:underline cursor-pointer"
                        >
                          一键全选所有磁盘
                        </button>
                      )}
                    </div>
                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-1.5">
                      {suggested.map((item) => {
                        const checked = isRootSelected(item.path);
                        return (
                          <button
                            key={item.path}
                            type="button"
                            onClick={() => toggleRoot(item.path)}
                            className={`text-left px-2.5 py-2 rounded border transition-colors cursor-pointer flex items-center gap-2 ${
                              checked
                                ? 'bg-[#1D2836] border-[#38BDF8]/60 text-[#E6EAF0]'
                                : 'bg-[#14161A] border-[#272B33] text-[#94A3B8] hover:border-[#3A414E]'
                            }`}
                          >
                            <span
                              className={`w-4 h-4 rounded flex items-center justify-center shrink-0 border ${
                                checked
                                  ? 'bg-[#38BDF8] border-[#38BDF8] text-[#0E1319]'
                                  : 'border-[#3E4654]'
                              }`}
                            >
                              {checked && <Check className="w-3 h-3 stroke-[3]" />}
                            </span>
                            <div className="min-w-0">
                              <div className="text-xs font-medium truncate">{item.label}</div>
                              <div className="text-[10px] font-mono text-[#687385] truncate">
                                {item.path}
                              </div>
                            </div>
                          </button>
                        );
                      })}
                    </div>
                  </div>
                )}

                {/* 自定义路径 */}
                <form onSubmit={handleAddCustomRoot} className="space-y-1.5">
                  <div className="text-[11px] font-medium text-[#8A94A6]">添加自定义路径</div>
                  <div className="flex items-center gap-2">
                    <input
                      type="text"
                      autoComplete="off"
                      autoCorrect="off"
                      autoCapitalize="off"
                      spellCheck={false}
                      value={customPath}
                      onChange={(e) => setCustomPath(e.target.value)}
                      placeholder={
                        isMac
                          ? '输入目录路径（如 /Users/你的用户名/code）'
                          : '输入盘符或目录路径（如 E:\\code 或 D:\\）'
                      }
                      className="flex-1 px-2.5 py-1.5 text-xs rounded bg-[#14161A] border border-[#272B33] text-[#E6EAF0] placeholder:text-[#5F697A] focus:outline-none focus:border-[#38BDF8]"
                    />
                    <button
                      type="submit"
                      className="flex items-center gap-1 px-3 py-1.5 rounded text-xs bg-[#21252D] text-[#E6EAF0] border border-[#2D323C] hover:border-[#38BDF8]/60 cursor-pointer shrink-0"
                    >
                      <FolderPlus className="w-3.5 h-3.5 text-[#38BDF8]" />
                      添加
                    </button>
                  </div>
                </form>

                {/* 已选目录 + 保存重建 */}
                <div className="space-y-2">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[11px] font-medium text-[#8A94A6]">
                      当前已选目录 ({selectedRoots.length})
                    </span>
                    <button
                      type="button"
                      disabled={indexing || selectedRoots.length === 0}
                      onClick={() => void onApplyIndexRoots(selectedRoots)}
                      className="flex items-center gap-1.5 px-3 py-1.5 rounded text-xs font-medium bg-[#38BDF8] text-[#0E1319] hover:bg-[#56C8FA] disabled:opacity-40 cursor-pointer"
                    >
                      <RefreshCw className={`w-3.5 h-3.5 ${indexing ? 'animate-spin' : ''}`} />
                      {indexing ? '正在扫描...' : '保存并立即重建索引'}
                    </button>
                  </div>
                  <div className="space-y-1 max-h-28 overflow-y-auto">
                    {selectedRoots.length === 0 ? (
                      <div className="px-2.5 py-2 rounded bg-[#14161A] border border-[#272B33] text-[11px] text-[#687385]">
                        请至少勾选或添加一个目录
                      </div>
                    ) : (
                      selectedRoots.map((p) => (
                        <div
                          key={p}
                          className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded bg-[#14161A] border border-[#272B33] text-[11px]"
                        >
                          <span className="font-mono text-[#CBD5E1] truncate">{p}</span>
                          <button
                            type="button"
                            onClick={() => toggleRoot(p)}
                            className="text-[#7A8599] hover:text-[#F59E0B] cursor-pointer shrink-0"
                            title="移除该目录"
                          >
                            <X className="w-3.5 h-3.5" />
                          </button>
                        </div>
                      ))
                    )}
                  </div>
                </div>
              </div>
            )}

            {/* Tab 3: 常规与窗口 */}
            {tab === 'general' && (
              <div className="space-y-3">
                <ToggleRow
                  title="开机自动静默启动"
                  description={
                    isMac
                      ? '默认关闭。开启后登录 macOS 自动静默驻留顶部菜单栏（不弹主窗口），随时按热键秒呼。'
                      : '默认关闭。开启后开机自动静默驻留系统托盘（不弹主窗口），卸载 FileX 时自动清理启动项。'
                  }
                  checked={Boolean(runtime?.autostart_enabled)}
                  disabled={autostartBusy}
                  onChange={(next) => {
                    setAutostartBusy(true);
                    void onToggleAutostart(next).finally(() => setAutostartBusy(false));
                  }}
                />

                <ToggleRow
                  title="失去焦点时自动隐藏悬浮窗"
                  description="像 Spotlight / Raycast 一样，点击其他应用窗口时自动隐藏到系统托盘（置顶锁定时不隐藏）。"
                  checked={runtime?.auto_hide_on_blur ?? true}
                  onChange={(next) => void onToggleAutoHide(next)}
                />

                <ToggleRow
                  title="窗口始终置顶锁定"
                  description="锁定后 FileX 将保持在最前端且失焦不自动隐藏，方便对照清理文件或分析磁盘。"
                  checked={runtime?.pinned ?? false}
                  onChange={(next) => void onTogglePin(next)}
                />

                {/* 后台常驻服务连接状态 */}
                <div className="rounded-md border border-[#272B33] bg-[#14161A] p-3.5 space-y-2.5">
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <span
                        className={`w-2 h-2 rounded-full shrink-0 ${
                          runtime?.service_connected ? 'bg-emerald-400' : 'bg-[#38BDF8]'
                        }`}
                      />
                      <span className="text-xs font-medium text-[#E6EAF0]">
                        {runtime?.service_connected
                          ? '已连接 FileX 后台常驻服务 (IPC)'
                          : isMac && runtime?.watcher.active
                            ? '当前使用内置引擎（原生 FSEvents 实时同步）'
                            : '当前使用内置引擎（进程内纯内存索引）'}
                      </span>
                    </div>
                    <button
                      type="button"
                      onClick={() => void onReconnectService()}
                      className="px-2.5 py-1 rounded text-[11px] bg-[#21252D] text-[#E6EAF0] border border-[#2D323C] hover:border-[#38BDF8]/60 cursor-pointer shrink-0"
                    >
                      重新探测
                    </button>
                  </div>
                  <div className="text-[11px] text-[#7A8599] space-y-1">
                    <div className="font-mono text-[10.5px] text-[#94A3B8] break-all">
                      IPC 端点：{runtime?.ipc_endpoint ?? '未初始化'}
                    </div>
                    {runtime?.watcher.active && (
                      <div className="flex items-center gap-1 text-emerald-300/90">
                        <Radio className="w-3 h-3" />
                        增量监听：{runtime.watcher.backend}（已同步 {runtime.watcher.events_applied} 条）
                      </div>
                    )}
                    <p className="leading-relaxed">
                      {isMac ? (
                        <>
                          提示：macOS 版内置引擎已直接集成原生{' '}
                          <code className="text-[#CBD5E1]">FSEvents</code>{' '}
                          实时文件监听，无需安装额外后台服务即可秒级同步文件增删改；如同时在终端手动运行了{' '}
                          <code className="text-[#CBD5E1]">filex-service</code>，也会自动通过 Unix
                          Socket 共享索引。
                        </>
                      ) : (
                        <>
                          提示：内置引擎默认 1 秒先扫常用目录，随后后台静默逐盘扩展全部磁盘；如需免
                          UAC 直读 NTFS $MFT 秒扫全盘与 USN 实时增量监听，可在「索引与后台」页一键启用内置的{' '}
                          <code className="text-[#CBD5E1]">filex-service</code>。
                        </>
                      )}
                    </p>
                  </div>
                </div>

                {/* 配置目录与零残留承诺 */}
                <div className="rounded-md border border-[#272B33] bg-[#14161A] p-3.5 flex items-center justify-between gap-3">
                  <div className="min-w-0 flex-1">
                    <div className="text-xs font-medium text-[#E6EAF0]">本地配置目录（零残留卸载承诺）</div>
                    <p className="text-[10.5px] font-mono text-[#7A8599] truncate mt-0.5">
                      {runtime?.config_dir || (isMac ? '~/.config/filex' : '%APPDATA%\\FileX')}
                    </p>
                    <p className="text-[11px] text-[#687385] mt-1">
                      {isMac
                        ? '仅保存 settings.json、frecency.json 与可选 LZ4 压缩快照 index.bin。卸载前请先关闭开机自启，再将 FileX.app 移入废纸篓并删除此目录即可彻底零残留。'
                        : '仅保存 settings.json、frecency.json 与可选 LZ4 压缩快照 index.bin。卸载 FileX 时会自动停止并删除后台服务、清理开机启动项与全部配置快照，不留系统痕迹。'}
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={() => void onOpenConfigDir()}
                    className="flex items-center gap-1.5 px-2.5 py-1.5 rounded text-[11px] bg-[#21252D] text-[#E6EAF0] border border-[#2D323C] hover:border-[#38BDF8]/60 cursor-pointer shrink-0"
                  >
                    <FolderOpen className="w-3.5 h-3.5 text-[#38BDF8]" />
                    打开目录
                  </button>
                </div>
              </div>
            )}

            {/* Tab 4: 关于与更新 */}
            {tab === 'about' && (
              <div className="space-y-3.5 text-xs">
                <div className="rounded-md border border-[#272B33] bg-[#14161A] p-4 flex items-center justify-between gap-3">
                  <div className="flex items-center gap-3">
                    <BrandMark className="w-9 h-9 shrink-0" />
                    <div>
                      <div className="text-sm font-semibold text-[#E6EAF0]">FileX</div>
                      <p className="text-[11px] text-[#8A94A6] mt-0.5">
                        Rust + Tauri 2.0 本地极速文件检索、应用关键文件检视与磁盘空间分析工具
                      </p>
                    </div>
                  </div>
                  <span className="font-mono text-xs px-2 py-1 rounded bg-[#21252D] text-[#38BDF8] shrink-0">
                    v{updateInfo?.current_version ?? runtime?.app_version ?? '0.2.2'}
                  </span>
                </div>

                {updateChecking ? (
                  <div className="py-6 flex flex-col items-center justify-center gap-2 text-[#94A3B8] rounded-md border border-[#272B33] bg-[#14161A]">
                    <RefreshCw className="w-5 h-5 text-[#38BDF8] animate-spin" />
                    <span>正在连接 GitHub Releases 检查最新版本...</span>
                  </div>
                ) : updateError ? (
                  <div className="rounded border border-[#F59E0B]/40 bg-[#F59E0B]/10 p-3 text-[#FCD34D] leading-relaxed">
                    {updateError}
                  </div>
                ) : hasUpdate && updateInfo ? (
                  <div className="space-y-3 rounded-md border border-[#38BDF8]/40 bg-[#13202D] p-3.5">
                    <div className="flex items-center justify-between gap-2">
                      <div>
                        <div className="text-xs font-semibold text-[#E6EAF0] flex items-center gap-1.5">
                          <Sparkles className="w-3.5 h-3.5 text-[#38BDF8]" />
                          发现新版本 v{updateInfo.latest_version}
                        </div>
                        <div className="text-[11px] text-[#8A94A6] mt-0.5 flex items-center gap-1">
                          <ShieldCheck className="w-3.5 h-3.5 text-[#38BDF8]" />
                          Ed25519 签名校验 · 下载后自动安装并重启
                        </div>
                      </div>
                      <span className="px-2 py-0.5 rounded bg-[#38BDF8]/20 text-[#38BDF8] font-mono text-[11px]">
                        NEW
                      </span>
                    </div>

                    {updateInfo.notes && (
                      <pre className="text-[11px] text-[#CBD5E1] whitespace-pre-wrap font-sans leading-relaxed rounded bg-[#121418] border border-[#272B33] p-2.5 max-h-32 overflow-y-auto">
                        {updateInfo.notes}
                      </pre>
                    )}

                    {updateInstalling && (
                      <div className="space-y-1.5">
                        <div className="flex items-center justify-between text-[11px] text-[#B6C0D0] tabular-nums">
                          <span>
                            {updateProgress?.stage === 'installing'
                              ? '正在验签并写入更新包...'
                              : updateProgress?.stage === 'restarting'
                                ? '安装完成，正在自动重启 FileX...'
                                : `正在下载更新包${updateProgress?.total ? ` (${formatBytes(updateProgress.downloaded)} / ${formatBytes(updateProgress.total)})` : ''}`}
                          </span>
                          <span className="font-mono text-[#38BDF8]">{updatePct}%</span>
                        </div>
                        <div className="h-1.5 w-full rounded-full bg-[#242830] overflow-hidden">
                          <div
                            className="h-full bg-[#38BDF8] transition-all duration-150"
                            style={{ width: `${Math.max(4, updatePct)}%` }}
                          />
                        </div>
                      </div>
                    )}
                  </div>
                ) : (
                  <div className="py-5 rounded-md border border-[#272B33] bg-[#14161A] flex flex-col items-center justify-center gap-1.5 text-center">
                    <CheckCircle2 className="w-5 h-5 text-emerald-400" />
                    <div className="text-xs font-medium text-[#E6EAF0]">当前已是最新版本</div>
                    <p className="text-[11px] text-[#7A8599]">
                      启动后会自动静默检查新版本，有更新时会弹出提醒
                    </p>
                  </div>
                )}

                <div className="flex items-center justify-end gap-2">
                  {!updateInstalling && (
                    <button
                      type="button"
                      disabled={updateChecking}
                      onClick={() => void onCheckUpdate()}
                      className="flex items-center gap-1.5 px-3 py-1.5 rounded text-xs text-[#B6C0D0] bg-[#1B1E24] border border-[#272B33] hover:text-[#E6EAF0] disabled:opacity-40 cursor-pointer"
                    >
                      <RefreshCw className={`w-3.5 h-3.5 ${updateChecking ? 'animate-spin' : ''}`} />
                      检查更新
                    </button>
                  )}
                  {hasUpdate && (
                    <button
                      type="button"
                      disabled={updateInstalling || updateChecking}
                      onClick={() => void onInstallUpdate()}
                      className="flex items-center gap-1.5 px-3.5 py-1.5 rounded text-xs font-medium bg-[#38BDF8] text-[#0E1319] hover:bg-[#56C8FA] disabled:opacity-50 cursor-pointer"
                    >
                      <Download className="w-3.5 h-3.5" />
                      {updateInstalling ? '正在更新...' : '一键更新并重启'}
                    </button>
                  )}
                </div>
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
