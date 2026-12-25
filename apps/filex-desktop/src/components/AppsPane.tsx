import { useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  AppWindow,
  ArrowUpDown,
  Calendar,
  Copy,
  Database,
  FolderOpen,
  KeyRound,
  Link2,
  Play,
  RefreshCw,
  SearchCheck,
  Settings,
  Shield,
  Terminal,
  Trash2,
} from 'lucide-react';
import { filexApi } from '../lib/bridge';
import { formatBytes } from '../lib/format';
import type { AppKeyFile, InstalledApp } from '../types';

type AppFilter = 'all' | 'uninstallable' | 'portable' | 'large';
type AppSort = 'name' | 'size';

interface AppsPaneProps {
  apps: InstalledApp[];
  selectedIndex: number;
  loading: boolean;
  onSelect: (index: number) => void;
  onRefresh: () => void;
  onOpen: (path: string) => void;
  onReveal: (path: string) => void;
  onCopy: (text: string) => void;
  onRunAsAdmin: (path: string) => void;
  onRunUninstall: (path: string, args: string | null) => void;
  onMoveToTrash: (path: string) => Promise<void>;
  onOpenSystemSettings: () => void;
}

export function AppsPane({
  apps,
  selectedIndex,
  loading,
  onSelect,
  onRefresh,
  onOpen,
  onReveal,
  onCopy,
  onRunAsAdmin,
  onRunUninstall,
  onMoveToTrash,
  onOpenSystemSettings,
}: AppsPaneProps) {
  const [filter, setFilter] = useState<AppFilter>('all');
  const [sort, setSort] = useState<AppSort>('name');
  const [confirmUninstallKey, setConfirmUninstallKey] = useState<string | null>(null);
  const [confirmTrashPath, setConfirmTrashPath] = useState<string | null>(null);
  const [residuals, setResiduals] = useState<AppKeyFile[] | null>(null);
  const [residualsLoading, setResidualsLoading] = useState(false);
  const itemRefs = useRef<Map<number, HTMLButtonElement>>(new Map());

  const visibleApps = useMemo(() => {
    const filtered = apps.filter((app) => {
      if (filter === 'uninstallable') return app.has_uninstaller || Boolean(app.uninstaller_path);
      if (filter === 'portable') return app.is_portable;
      if (filter === 'large') return (app.install_size ?? 0) >= 100 * 1024 * 1024;
      return true;
    });
    if (sort === 'size') {
      return [...filtered].sort((a, b) => (b.install_size ?? 0) - (a.install_size ?? 0));
    }
    return filtered;
  }, [apps, filter, sort]);

  const safeIdx = Math.min(selectedIndex, Math.max(0, visibleApps.length - 1));
  const active = visibleApps[safeIdx] ?? null;

  useEffect(() => {
    itemRefs.current.get(safeIdx)?.scrollIntoView({ block: 'nearest' });
  }, [safeIdx, visibleApps.length]);

  useEffect(() => {
    setConfirmUninstallKey(null);
    setConfirmTrashPath(null);
    setResiduals(null);
  }, [active?.id]);

  const handleScanResiduals = async () => {
    if (!active) return;
    setResidualsLoading(true);
    try {
      const found = await filexApi.scanResiduals(
        active.name,
        active.publisher,
        active.install_location,
      );
      setResiduals(found);
    } catch (err) {
      console.error(err);
    } finally {
      setResidualsLoading(false);
    }
  };

  const handleTrashResidual = async (path: string) => {
    setConfirmTrashPath(null);
    await onMoveToTrash(path);
    if (residuals) {
      setResiduals(residuals.filter((r) => r.path !== path));
    }
  };

  const sourceBadge = (source: string, isPortable: boolean) => {
    if (isPortable || source === 'start-menu-lnk') return '便携版';
    if (source === 'uwp-msix') return 'MSIX / Store';
    if (source.startsWith('registry')) return 'Win32';
    if (source === 'macos-bundle') return 'macOS';
    return source;
  };

  const renderRoleIcon = (role: AppKeyFile['role']) => {
    switch (role) {
      case 'executable':
        return <Play className="w-3.5 h-3.5 text-[#38BDF8]" />;
      case 'uninstaller':
        return <Trash2 className="w-3.5 h-3.5 text-[#F59E0B]" />;
      case 'data_dir':
        return <Database className="w-3.5 h-3.5 text-[#94A3B8]" />;
      case 'shortcut':
        return <Link2 className="w-3.5 h-3.5 text-[#94A3B8]" />;
      default:
        return <FolderOpen className="w-3.5 h-3.5 text-[#94A3B8]" />;
    }
  };

  const installFiles = active
    ? active.key_files.filter((k) => k.role !== 'uninstaller' && k.role !== 'data_dir')
    : [];
  const uninstallFiles = active
    ? active.key_files.filter((k) => k.role === 'uninstaller')
    : [];
  const dataFiles = active ? active.key_files.filter((k) => k.role === 'data_dir') : [];

  return (
    <div className="flex flex-1 min-h-0 min-w-0 overflow-hidden">
      {/* 左侧应用筛选与列表 */}
      <div className="w-[clamp(220px,35%,340px)] shrink-0 min-w-0 flex flex-col border-r border-[#272B33]">
        <div className="px-3 py-2 border-b border-[#272B33]/80 space-y-2 bg-[#14161A]">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[11px] text-[#8A94A6] tabular-nums">
              {visibleApps.length} / {apps.length} 个应用
            </span>
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => setSort((s) => (s === 'name' ? 'size' : 'name'))}
                className="flex items-center gap-1 px-1.5 py-0.5 rounded text-[11px] text-[#B6C0D0] bg-[#1B1E24] border border-[#272B33] hover:border-[#38BDF8]/50 cursor-pointer"
                title="切换按名称 / 占用体积排序"
              >
                <ArrowUpDown className="w-3 h-3 text-[#38BDF8]" />
                {sort === 'name' ? '按名称' : '按体积'}
              </button>
              <button
                type="button"
                onClick={onOpenSystemSettings}
                className="p-1 rounded text-[#8A94A6] hover:text-[#E6EAF0] hover:bg-[#21252D] cursor-pointer"
                title="打开系统应用管理（Windows 应用与功能 / macOS 应用程序）"
              >
                <Settings className="w-3.5 h-3.5" />
              </button>
              <button
                type="button"
                onClick={onRefresh}
                disabled={loading}
                className="p-1 rounded text-[#8A94A6] hover:text-[#E6EAF0] hover:bg-[#21252D] cursor-pointer disabled:opacity-50"
                title="重新扫描已安装应用"
              >
                <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
              </button>
            </div>
          </div>

          <div className="flex items-center flex-wrap gap-1">
            {(
              [
                ['all', '全部'],
                ['uninstallable', '含卸载器'],
                ['portable', '便携版'],
                ['large', '>100MB'],
              ] as const
            ).map(([key, label]) => (
              <button
                key={key}
                type="button"
                onClick={() => {
                  setFilter(key);
                  onSelect(0);
                }}
                className={`px-2 py-0.5 rounded text-[10.5px] transition-colors cursor-pointer ${
                  filter === key
                    ? 'bg-[#252B36] text-[#E6EAF0] font-medium'
                    : 'text-[#7A8599] hover:text-[#CBD5E1]'
                }`}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div className="flex-1 overflow-y-auto divide-y divide-[#272B33]/40">
          {visibleApps.length === 0 ? (
            <div className="h-full flex items-center justify-center px-4 text-xs text-[#687385] text-center">
              {loading ? '正在扫描本机已安装应用...' : '当前筛选下没有匹配应用'}
            </div>
          ) : (
            visibleApps.map((app, idx) => {
              const isSelected = idx === safeIdx;
              const badge = sourceBadge(app.source, app.is_portable);
              return (
                <button
                  key={app.id}
                  ref={(el) => {
                    if (el) itemRefs.current.set(idx, el);
                    else itemRefs.current.delete(idx);
                  }}
                  type="button"
                  onClick={() => onSelect(idx)}
                  className={`w-full text-left px-3.5 py-2.5 flex items-center gap-2.5 transition-colors cursor-pointer ${
                    isSelected
                      ? 'bg-[#1E232B] border-l-2 border-l-[#38BDF8]'
                      : 'hover:bg-[#191C22] border-l-2 border-l-transparent'
                  }`}
                >
                  <AppWindow className="w-4 h-4 text-[#38BDF8] shrink-0" />
                  <div className="flex-1 min-w-0">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[13px] font-medium text-[#E6EAF0] truncate">
                        {app.name}
                      </span>
                      {app.install_size ? (
                        <span className="text-[11px] text-[#CBD5E1] tabular-nums shrink-0">
                          {formatBytes(app.install_size)}
                        </span>
                      ) : null}
                    </div>
                    <div className="flex items-center gap-1.5 mt-0.5 text-[10.5px] text-[#7A8599]">
                      <span className="px-1.5 py-0.2 rounded bg-[#14161A] border border-[#272B33] text-[#94A3B8] shrink-0">
                        {badge}
                      </span>
                      <span className="truncate">{app.publisher || app.install_date || '本地应用'}</span>
                      {(app.has_uninstaller || app.uninstaller_path) && (
                        <span
                          className="ml-auto w-1.5 h-1.5 rounded-full bg-[#F59E0B] shrink-0"
                          title="包含卸载程序"
                        />
                      )}
                    </div>
                  </div>
                </button>
              );
            })
          )}
        </div>
      </div>

      {/* 右侧重构：安装信息 + 卸载与残留清理工作台（针对 Windows 深度优化） */}
      <div className="flex-1 min-w-0 bg-[#181B20] overflow-y-auto p-4">
        {active ? (
          <div className="space-y-4">
            {/* 身份头 + 核心操作栏 */}
            <div className="pb-3.5 border-b border-[#272B33] flex flex-wrap items-start justify-between gap-2.5">
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <h2 className="text-base font-semibold text-[#E6EAF0] truncate">{active.name}</h2>
                  <span className="text-[10px] px-1.5 py-0.5 rounded bg-[#21252D] border border-[#2D323C] text-[#94A3B8] shrink-0">
                    {sourceBadge(active.source, active.is_portable)}
                  </span>
                </div>
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1 mt-1.5 text-[11px] text-[#8A94A6]">
                  {active.publisher && <span>{active.publisher}</span>}
                  {active.version && <span className="tabular-nums">v{active.version}</span>}
                  {active.install_date && (
                    <span className="flex items-center gap-1 tabular-nums">
                      <Calendar className="w-3 h-3" />
                      {active.install_date}
                    </span>
                  )}
                  {active.install_size ? (
                    <span className="text-[#38BDF8] font-medium tabular-nums">
                      {formatBytes(active.install_size)}
                    </span>
                  ) : null}
                </div>
              </div>

              <div className="flex items-center gap-1.5 shrink-0">
                {(active.executable_path || active.install_location) && (
                  <button
                    type="button"
                    onClick={() => onOpen((active.executable_path ?? active.install_location)!)}
                    className="flex items-center gap-1.5 px-3 py-1.5 rounded bg-[#38BDF8] text-[#0E1319] text-xs font-medium hover:bg-[#56C8FA] transition-colors cursor-pointer"
                  >
                    <Play className="w-3.5 h-3.5" />
                    启动
                  </button>
                )}
                {active.executable_path && (
                  <button
                    type="button"
                    onClick={() => onRunAsAdmin(active.executable_path!)}
                    title="以管理员身份运行（Windows UAC RunAs）"
                    className="p-1.5 rounded bg-[#21252D] text-[#CBD5E1] border border-[#2D323C] hover:border-[#38BDF8]/60 transition-colors cursor-pointer"
                  >
                    <Shield className="w-3.5 h-3.5" />
                  </button>
                )}
                {active.install_location && (
                  <button
                    type="button"
                    onClick={() => onReveal(active.install_location!)}
                    title="定位安装目录"
                    className="p-1.5 rounded bg-[#21252D] text-[#CBD5E1] border border-[#2D323C] hover:border-[#38BDF8]/60 transition-colors cursor-pointer"
                  >
                    <FolderOpen className="w-3.5 h-3.5" />
                  </button>
                )}
              </div>
            </div>

            {/* 区块 1：安装与启动关键文件 */}
            <section className="space-y-2">
              <div className="text-[11px] font-medium text-[#8A94A6]">安装与启动关键文件</div>
              {installFiles.map((kf, i) => (
                <div
                  key={`${active.id}:inst:${i}`}
                  className="rounded border border-[#272B33] bg-[#14161A] p-2.5 space-y-1.5"
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      {renderRoleIcon(kf.role)}
                      <span className="text-xs font-medium text-[#E6EAF0]">{kf.label}</span>
                      {!kf.exists && (
                        <span className="text-[10px] px-1.5 py-0.5 rounded bg-[#F59E0B]/15 text-[#F59E0B]">
                          路径缺失
                        </span>
                      )}
                    </div>
                    {kf.size !== null && (
                      <span className="text-[11px] text-[#38BDF8] font-medium tabular-nums">
                        {formatBytes(kf.size)}
                      </span>
                    )}
                  </div>
                  <p className="text-[11px] font-mono text-[#94A3B8] break-all select-text">
                    {kf.path}
                    {kf.command_args ? ` ${kf.command_args}` : ''}
                  </p>
                  <div className="flex items-center gap-2 pt-0.5">
                    <button
                      type="button"
                      disabled={!kf.exists}
                      onClick={() => {
                        if (kf.role === 'install_dir' && kf.path.toLowerCase().endsWith('.app')) {
                          onOpen(`${kf.path}/Contents`);
                        } else {
                          onOpen(kf.path);
                        }
                      }}
                      className="px-2.5 py-1 rounded text-[11px] font-medium bg-[#21252D] text-[#E6EAF0] border border-[#2D323C] hover:border-[#38BDF8]/60 cursor-pointer disabled:opacity-40"
                    >
                      {kf.role === 'executable'
                        ? '启动应用'
                        : kf.role === 'install_dir' && kf.path.toLowerCase().endsWith('.app')
                          ? '查看包内容'
                          : '打开'}
                    </button>
                    <button
                      type="button"
                      disabled={!kf.exists}
                      onClick={() => onReveal(kf.path)}
                      className="px-2.5 py-1 rounded text-[11px] text-[#B6C0D0] bg-[#1B1E24] border border-[#272B33] hover:text-[#E6EAF0] cursor-pointer disabled:opacity-40"
                    >
                      定位
                    </button>
                    <button
                      type="button"
                      onClick={() => onCopy(kf.path)}
                      className="ml-auto flex items-center gap-1 px-2 py-1 rounded text-[11px] text-[#8A94A6] hover:text-[#E6EAF0] cursor-pointer"
                    >
                      <Copy className="w-3 h-3" />
                      复制
                    </button>
                  </div>
                </div>
              ))}

              {/* Windows 注册表 Uninstall 键快速复制卡片 */}
              {active.registry_key_path && (
                <div className="rounded border border-[#272B33] bg-[#14161A] p-2.5 flex items-center justify-between gap-2">
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1.5 text-[11px] text-[#B6C0D0] font-medium">
                      <KeyRound className="w-3.5 h-3.5 text-[#8A94A6]" />
                      Windows 注册表 Uninstall 键
                    </div>
                    <p className="text-[10.5px] font-mono text-[#7A8599] break-all mt-1 select-text">
                      {active.registry_key_path}
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={() => onCopy(active.registry_key_path!)}
                    className="shrink-0 px-2 py-1 rounded text-[11px] text-[#CBD5E1] bg-[#21252D] border border-[#2D323C] hover:border-[#38BDF8]/60 cursor-pointer"
                  >
                    复制键路径
                  </button>
                </div>
              )}
            </section>

            {/* 区块 2：卸载与残留深度清理工作台 */}
            <section className="space-y-2.5 pt-2 border-t border-[#272B33]">
              <div className="flex items-center justify-between">
                <span className="text-[11px] font-medium text-[#F59E0B]">
                  卸载与残留清理工作台
                </span>
                <button
                  type="button"
                  disabled={residualsLoading}
                  onClick={() => void handleScanResiduals()}
                  className="flex items-center gap-1.5 px-2.5 py-1 rounded text-[11px] bg-[#21252D] text-[#E6EAF0] border border-[#38BDF8]/40 hover:bg-[#273140] cursor-pointer disabled:opacity-50"
                >
                  <SearchCheck className="w-3.5 h-3.5 text-[#38BDF8]" />
                  {residualsLoading ? '正在扫描残留...' : '扫描残留与缓存目录'}
                </button>
              </div>

              {uninstallFiles.length > 0 ? (
                uninstallFiles.map((kf, i) => {
                  const rowKey = `${active.id}:uninst:${i}`;
                  const confirming = confirmUninstallKey === rowKey;
                  return (
                    <div
                      key={rowKey}
                      className="rounded border border-[#F59E0B]/30 bg-[#14161A] p-3 space-y-2"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex items-center gap-2">
                          <Trash2 className="w-3.5 h-3.5 text-[#F59E0B]" />
                          <span className="text-xs font-medium text-[#E6EAF0]">{kf.label}</span>
                        </div>
                        {kf.size !== null && (
                          <span className="text-[11px] text-[#8A94A6] tabular-nums">
                            {formatBytes(kf.size)}
                          </span>
                        )}
                      </div>

                      <p className="text-[11px] font-mono text-[#94A3B8] break-all select-text">
                        {kf.path}
                        {kf.command_args ? ` ${kf.command_args}` : ''}
                      </p>

                      {active.quiet_uninstall_command &&
                        active.quiet_uninstall_command !== active.uninstall_command && (
                          <div className="rounded bg-[#181B20] border border-[#272B33] px-2.5 py-1.5 flex items-center justify-between gap-2">
                            <div className="min-w-0">
                              <span className="flex items-center gap-1 text-[10px] text-[#7A8599]">
                                <Terminal className="w-3 h-3" />
                                静默卸载命令 (QuietUninstallString)
                              </span>
                              <p className="text-[10.5px] font-mono text-[#94A3B8] truncate mt-0.5">
                                {active.quiet_uninstall_command}
                              </p>
                            </div>
                            <button
                              type="button"
                              onClick={() => onCopy(active.quiet_uninstall_command!)}
                              className="shrink-0 text-[10px] px-2 py-0.5 rounded bg-[#21252D] text-[#CBD5E1] cursor-pointer"
                            >
                              复制
                            </button>
                          </div>
                        )}

                      {confirming ? (
                        <div className="rounded bg-[#F59E0B]/10 border border-[#F59E0B]/40 p-2.5 space-y-2">
                          <div className="flex items-center gap-1.5 text-[11px] text-[#F59E0B] font-medium">
                            <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                            确认拉起此卸载程序？卸完后可点击右上角“扫描残留”彻底清理缓存
                          </div>
                          <div className="flex items-center gap-2">
                            <button
                              type="button"
                              onClick={() => {
                                setConfirmUninstallKey(null);
                                onRunUninstall(kf.path, kf.command_args);
                              }}
                              className="px-2.5 py-1 rounded text-[11px] font-medium bg-[#F59E0B] text-[#14161A] hover:bg-[#FBBF24] cursor-pointer"
                            >
                              确认运行卸载程序
                            </button>
                            <button
                              type="button"
                              onClick={() => setConfirmUninstallKey(null)}
                              className="px-2.5 py-1 rounded text-[11px] text-[#CBD5E1] bg-[#1B1E24] border border-[#272B33] cursor-pointer"
                            >
                              取消
                            </button>
                          </div>
                        </div>
                      ) : (
                        <div className="flex items-center gap-2">
                          <button
                            type="button"
                            disabled={!kf.exists}
                            onClick={() => setConfirmUninstallKey(rowKey)}
                            className="px-2.5 py-1 rounded text-[11px] font-medium bg-[#F59E0B]/15 text-[#F59E0B] border border-[#F59E0B]/35 hover:bg-[#F59E0B]/25 cursor-pointer disabled:opacity-40"
                          >
                            运行卸载程序
                          </button>
                          <button
                            type="button"
                            disabled={!kf.exists}
                            onClick={() => onReveal(kf.path)}
                            className="px-2.5 py-1 rounded text-[11px] text-[#B6C0D0] bg-[#1B1E24] border border-[#272B33] hover:text-[#E6EAF0] cursor-pointer disabled:opacity-40"
                          >
                            定位卸载器
                          </button>
                          <button
                            type="button"
                            onClick={() =>
                              onCopy(
                                active.uninstall_command ||
                                  `${kf.path}${kf.command_args ? ` ${kf.command_args}` : ''}`,
                              )
                            }
                            className="ml-auto flex items-center gap-1 px-2 py-1 rounded text-[11px] text-[#8A94A6] hover:text-[#E6EAF0] cursor-pointer"
                          >
                            <Copy className="w-3 h-3" />
                            复制命令
                          </button>
                        </div>
                      )}
                    </div>
                  );
                })
              ) : (
                <div className="rounded border border-[#272B33] bg-[#14161A] p-3 flex items-center justify-between gap-3 text-xs">
                  <div className="text-[#8A94A6]">
                    {active.is_portable
                      ? '免安装便携软件（无内置卸载器），可直接将安装目录移至回收站完成清理。'
                      : '未检测到独立卸载程序，可直接前往系统应用设置，或将应用包与残留数据移入回收站。'}
                  </div>
                  {active.install_location &&
                    (confirmTrashPath === active.install_location ? (
                      <div className="flex items-center gap-1.5 shrink-0">
                        <button
                          type="button"
                          onClick={() => void handleTrashResidual(active.install_location!)}
                          className="px-2.5 py-1 rounded text-[11px] font-medium bg-[#F59E0B] text-[#14161A] cursor-pointer"
                        >
                          确认进回收站
                        </button>
                        <button
                          type="button"
                          onClick={() => setConfirmTrashPath(null)}
                          className="px-2 py-1 rounded text-[11px] bg-[#21252D] text-[#CBD5E1] cursor-pointer"
                        >
                          取消
                        </button>
                      </div>
                    ) : (
                      <button
                        type="button"
                        onClick={() => setConfirmTrashPath(active.install_location!)}
                        className="shrink-0 px-2.5 py-1 rounded text-[11px] font-medium bg-[#F59E0B]/15 text-[#F59E0B] border border-[#F59E0B]/35 hover:bg-[#F59E0B]/25 cursor-pointer"
                      >
                        移至回收站
                      </button>
                    ))}
                </div>
              )}

              {/* 关联配置 / 深度扫描出的残留目录列表 */}
              {(residuals ?? dataFiles).length > 0 && (
                <div className="space-y-1.5">
                  <div className="text-[11px] text-[#8A94A6]">
                    {residuals
                      ? `深度扫描发现 ${residuals.length} 项关联数据/残留（移至回收站可随时还原）`
                      : `已关联配置/缓存目录 (${dataFiles.length})`}
                  </div>
                  {(residuals ?? dataFiles).map((item) => {
                    const confirming = confirmTrashPath === item.path;
                    return (
                      <div
                        key={item.path}
                        className="rounded border border-[#272B33] bg-[#14161A] px-3 py-2 flex items-center justify-between gap-2"
                      >
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-2 text-xs">
                            <Database className="w-3.5 h-3.5 text-[#94A3B8] shrink-0" />
                            <span className="text-[#E6EAF0] font-medium truncate">
                              {item.label}
                            </span>
                            {item.size !== null && (
                              <span className="text-[11px] text-[#38BDF8] tabular-nums shrink-0">
                                {formatBytes(item.size)}
                              </span>
                            )}
                          </div>
                          <p className="text-[10.5px] font-mono text-[#7A8599] truncate mt-0.5">
                            {item.path}
                          </p>
                        </div>
                        <div className="flex items-center gap-1.5 shrink-0">
                          {confirming ? (
                            <>
                              <button
                                type="button"
                                onClick={() => void handleTrashResidual(item.path)}
                                className="px-2 py-1 rounded text-[11px] font-medium bg-[#F59E0B] text-[#14161A] cursor-pointer"
                              >
                                确认移至回收站
                              </button>
                              <button
                                type="button"
                                onClick={() => setConfirmTrashPath(null)}
                                className="px-2 py-1 rounded text-[11px] bg-[#21252D] text-[#CBD5E1] cursor-pointer"
                              >
                                取消
                              </button>
                            </>
                          ) : (
                            <>
                              <button
                                type="button"
                                onClick={() => onReveal(item.path)}
                                className="p-1 rounded text-[#8A94A6] hover:text-[#E6EAF0] hover:bg-[#272B33] cursor-pointer"
                                title="定位目录"
                              >
                                <FolderOpen className="w-3.5 h-3.5" />
                              </button>
                              <button
                                type="button"
                                onClick={() => setConfirmTrashPath(item.path)}
                                className="px-2 py-1 rounded text-[11px] text-[#F59E0B] bg-[#F59E0B]/10 hover:bg-[#F59E0B]/20 cursor-pointer"
                              >
                                移至回收站
                              </button>
                            </>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </section>
          </div>
        ) : (
          <div className="h-full flex items-center justify-center text-xs text-[#687385]">
            选择左侧任意应用，一键定位启动程序、注册表键、卸载入口与残留数据目录
          </div>
        )}
      </div>
    </div>
  );
}
