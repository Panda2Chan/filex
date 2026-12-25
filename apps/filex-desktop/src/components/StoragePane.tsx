import { useCallback, useEffect, useRef, useState } from 'react';
import {
  ArrowLeft,
  ChevronRight,
  Columns2,
  CopyCheck,
  File,
  Flame,
  Folder,
  FolderOpen,
  HardDrive,
  LayoutGrid,
  List,
  RefreshCw,
  Trash2,
} from 'lucide-react';
import { filexApi } from '../lib/bridge';
import { formatBytes, formatPercent } from '../lib/format';
import type { SpaceKillersReport, StorageNode, StorageOverview } from '../types';
import { TreemapView } from './TreemapView';

type LayoutMode = 'split' | 'list' | 'treemap';
type StorageTab = 'explorer' | 'killers';
type KillerSubTab = 'caches' | 'duplicates' | 'largest';

interface StoragePaneProps {
  overview: StorageOverview | null;
  indexedRoots: string[];
  selectedIndex: number;
  indexing: boolean;
  onSelect: (index: number) => void;
  onDrillDown: (path: string) => void;
  onNavigateUp: () => void;
  onSelectDisk: (mountPoint: string) => void;
  onReindexPath: (path: string) => void;
  onReveal: (path: string) => void;
  onMoveToTrash: (path: string) => Promise<void>;
}

function normalizePathKey(raw: string): string {
  let s = raw.trim();
  if (s.startsWith('\\\\?\\UNC\\')) {
    s = `\\\\${s.slice(8)}`;
  } else if (s.startsWith('\\\\?\\')) {
    s = s.slice(4);
  }
  if (/^[a-zA-Z]:/.test(s)) {
    s = s.replace(/\//g, '\\').toLowerCase();
    while (s.length > 3 && s.endsWith('\\')) s = s.slice(0, -1);
    if (s.length === 2 && s.endsWith(':')) s = `${s}\\`;
    return s;
  }
  while (s.length > 1 && s.endsWith('/')) s = s.slice(0, -1);
  return s;
}

export function StoragePane({
  overview,
  indexedRoots,
  selectedIndex,
  indexing,
  onSelect,
  onDrillDown,
  onNavigateUp,
  onSelectDisk,
  onReindexPath,
  onReveal,
  onMoveToTrash,
}: StoragePaneProps) {
  const [tab, setTab] = useState<StorageTab>('explorer');
  const [killerTab, setKillerTab] = useState<KillerSubTab>('caches');
  const [customRoot, setCustomRoot] = useState('');
  const [layoutMode, setLayoutMode] = useState<LayoutMode>('split');
  const [hoveredId, setHoveredId] = useState<number | null>(null);
  const [killers, setKillers] = useState<SpaceKillersReport | null>(null);
  const [killersLoading, setKillersLoading] = useState(false);
  const [minDupMb, setMinDupMb] = useState<number>(1);
  const [confirmTrashPath, setConfirmTrashPath] = useState<string | null>(null);
  const rowRefs = useRef<Map<number, HTMLDivElement>>(new Map());

  const activeNodeId =
    hoveredId ?? overview?.children[selectedIndex]?.id ?? null;

  useEffect(() => {
    rowRefs.current.get(selectedIndex)?.scrollIntoView({ block: 'nearest' });
  }, [selectedIndex, overview?.current_path]);

  const loadKillers = useCallback(async (dupMb: number) => {
    setKillersLoading(true);
    try {
      const report = await filexApi.getSpaceKillers(dupMb, 30);
      setKillers(report);
    } catch (err) {
      console.error(err);
    } finally {
      setKillersLoading(false);
    }
  }, []);

  useEffect(() => {
    if (tab === 'killers') {
      void loadKillers(minDupMb);
    }
  }, [tab, minDupMb, loadKillers]);

  const handleSubmitRoot = (e: React.FormEvent) => {
    e.preventDefault();
    const target = customRoot.trim();
    if (!target) return;
    onReindexPath(target);
    setCustomRoot('');
  };

  const handleNodeActivate = (node: StorageNode) => {
    if (node.kind === 'directory') {
      onDrillDown(node.path);
    } else {
      onReveal(node.path);
    }
  };

  const handleConfirmTrash = async (path: string) => {
    setConfirmTrashPath(null);
    await onMoveToTrash(path);
    if (tab === 'killers') {
      void loadKillers(minDupMb);
    }
  };

  const indexedRootKeys = new Set(indexedRoots.map(normalizePathKey));

  return (
    <div className="flex flex-col flex-1 min-h-0 min-w-0 overflow-hidden">
      {/* 顶部磁盘分区概览条 */}
      {overview && overview.disks.length > 0 && (
        <div className="px-4 py-2.5 border-b border-[#272B33] bg-[#16191E] shrink-0">
          <div className="flex flex-wrap items-center justify-between gap-2 mb-2">
            <div className="flex items-center gap-1.5 shrink-0">
              <button
                type="button"
                onClick={() => setTab('explorer')}
                className={`flex items-center gap-1.5 px-2.5 py-1 rounded text-[11px] font-medium transition-colors cursor-pointer whitespace-nowrap ${
                  tab === 'explorer'
                    ? 'bg-[#252B36] text-[#E6EAF0]'
                    : 'text-[#8A94A6] hover:text-[#CBD5E1]'
                }`}
              >
                <LayoutGrid className="w-3 h-3 text-[#38BDF8] shrink-0" />
                目录树图 & 占比
              </button>
              <button
                type="button"
                onClick={() => setTab('killers')}
                className={`flex items-center gap-1.5 px-2.5 py-1 rounded text-[11px] font-medium transition-colors cursor-pointer whitespace-nowrap ${
                  tab === 'killers'
                    ? 'bg-[#252B36] text-[#E6EAF0]'
                    : 'text-[#8A94A6] hover:text-[#CBD5E1]'
                }`}
              >
                <Flame className="w-3 h-3 text-[#F59E0B] shrink-0" />
                空间杀手（缓存 / 重复 / 大文件）
              </button>
            </div>

            <form
              onSubmit={handleSubmitRoot}
              className="flex items-center gap-1.5 min-w-0 flex-1 max-w-[280px]"
            >
              <input
                type="text"
                autoComplete="off"
                autoCorrect="off"
                autoCapitalize="off"
                spellCheck={false}
                value={customRoot}
                onChange={(e) => setCustomRoot(e.target.value)}
                placeholder="输入盘符或目录重建索引（如 C:\）"
                className="flex-1 min-w-[140px] px-2.5 py-1 text-[11px] rounded bg-[#14161A] border border-[#272B33] text-[#E6EAF0] placeholder:text-[#5F697A] focus:outline-none focus:border-[#38BDF8]"
              />
              <button
                type="submit"
                disabled={indexing}
                className="flex items-center gap-1 px-2.5 py-1 rounded text-[11px] bg-[#21252D] text-[#E6EAF0] border border-[#2D323C] hover:border-[#38BDF8]/60 cursor-pointer disabled:opacity-50 shrink-0 whitespace-nowrap"
              >
                <RefreshCw className={`w-3 h-3 ${indexing ? 'animate-spin' : ''}`} />
                扫描
              </button>
            </form>
          </div>

          <div className="grid grid-cols-2 sm:grid-cols-3 gap-2">
            {overview.disks.slice(0, 6).map((disk) => {
              const ratio = disk.total_bytes > 0 ? disk.used_bytes / disk.total_bytes : 0;
              const isHigh = ratio > 0.85;
              const isIndexed = indexedRootKeys.has(normalizePathKey(disk.mount_point));
              return (
                <button
                  key={disk.mount_point}
                  type="button"
                  onClick={() => onSelectDisk(disk.mount_point)}
                  title={
                    isIndexed
                      ? `已索引 ${disk.mount_point}，点击直接查看目录占比`
                      : `点击将 ${disk.mount_point} 加入索引并查看占比`
                  }
                  className={`text-left px-2.5 py-1.5 rounded bg-[#1B1E24] border transition-colors cursor-pointer ${
                    isIndexed
                      ? 'border-[#38BDF8]/40 hover:border-[#38BDF8]/80'
                      : 'border-[#272B33] hover:border-[#38BDF8]/60'
                  }`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-1.5 min-w-0">
                      <HardDrive className="w-3.5 h-3.5 text-[#38BDF8] shrink-0" />
                      <span className="text-xs font-medium text-[#E6EAF0] truncate">
                        {disk.mount_point}
                      </span>
                    </div>
                    <span className="text-[10px] text-[#7A8599] font-mono shrink-0">
                      {isIndexed ? `已索引 · ${disk.file_system}` : disk.file_system}
                    </span>
                  </div>
                  <div className="mt-1.5 h-1.5 w-full rounded-full bg-[#272B33] overflow-hidden">
                    <div
                      className={`h-full rounded-full ${isHigh ? 'bg-[#F59E0B]' : 'bg-[#38BDF8]'}`}
                      style={{ width: `${Math.min(100, Math.round(ratio * 100))}%` }}
                    />
                  </div>
                  <div className="mt-1 flex items-center justify-between text-[10px] text-[#8A94A6] tabular-nums">
                    <span>已用 {formatBytes(disk.used_bytes)}</span>
                    <span>可用 {formatBytes(disk.available_bytes)}</span>
                  </div>
                </button>
              );
            })}
          </div>
        </div>
      )}

      {tab === 'explorer' ? (
        <>
          {/* 当前目录路径栏 + Treemap 视图切换 */}
          <div className="flex items-center justify-between px-4 py-2 border-b border-[#272B33] bg-[#14161A] shrink-0">
            <div className="flex items-center gap-2 min-w-0">
              <button
                type="button"
                disabled={!overview?.parent_path}
                onClick={onNavigateUp}
                className="p-1 rounded bg-[#1B1E24] border border-[#272B33] text-[#B6C0D0] hover:text-[#E6EAF0] disabled:opacity-35 cursor-pointer"
                title="返回上一级目录 (Backspace)"
              >
                <ArrowLeft className="w-3.5 h-3.5" />
              </button>
              <span className="text-xs font-mono text-[#CBD5E1] truncate">
                {overview?.current_path || '尚未加载索引'}
              </span>
            </div>

            <div className="flex items-center gap-3 shrink-0 ml-3">
              {overview && (
                <span className="text-xs font-semibold text-[#38BDF8] tabular-nums">
                  合计 {formatBytes(overview.total_size)}
                </span>
              )}
              <div className="flex items-center rounded bg-[#1B1E24] border border-[#272B33] p-0.5">
                <button
                  type="button"
                  onClick={() => setLayoutMode('split')}
                  title="分屏视图（Treemap + 排行列表）"
                  className={`p-1 rounded cursor-pointer ${
                    layoutMode === 'split'
                      ? 'bg-[#28303D] text-[#E6EAF0]'
                      : 'text-[#7A8599] hover:text-[#CBD5E1]'
                  }`}
                >
                  <Columns2 className="w-3.5 h-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => setLayoutMode('treemap')}
                  title="全景 Treemap 矩形树图"
                  className={`p-1 rounded cursor-pointer ${
                    layoutMode === 'treemap'
                      ? 'bg-[#28303D] text-[#E6EAF0]'
                      : 'text-[#7A8599] hover:text-[#CBD5E1]'
                  }`}
                >
                  <LayoutGrid className="w-3.5 h-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => setLayoutMode('list')}
                  title="仅目录排行列表"
                  className={`p-1 rounded cursor-pointer ${
                    layoutMode === 'list'
                      ? 'bg-[#28303D] text-[#E6EAF0]'
                      : 'text-[#7A8599] hover:text-[#CBD5E1]'
                  }`}
                >
                  <List className="w-3.5 h-3.5" />
                </button>
              </div>
            </div>
          </div>

          {overview && overview.children.length > 0 && layoutMode !== 'list' && (
            <div
              className={
                layoutMode === 'treemap'
                  ? 'flex-1 min-h-0'
                  : 'h-[188px] shrink-0 border-b border-[#272B33]'
              }
            >
              <TreemapView
                nodes={overview.children}
                hoveredId={activeNodeId}
                onHover={setHoveredId}
                onSelectNode={handleNodeActivate}
                compact={layoutMode === 'split'}
              />
            </div>
          )}

          {layoutMode !== 'treemap' && (
            <div className="flex-1 overflow-y-auto divide-y divide-[#272B33]/40">
              {!overview || overview.children.length === 0 ? (
                <div className="h-full flex items-center justify-center text-xs text-[#687385]">
                  {indexing ? '正在高速聚合目录体积...' : '当前目录下没有可展示的子项'}
                </div>
              ) : (
                overview.children.map((item, idx) => {
                  const pct = Math.max(1, Math.min(100, item.share_of_parent * 100));
                  const isDir = item.kind === 'directory';
                  const isHighlighted = item.id === activeNodeId;
                  const isSelected = idx === selectedIndex;
                  return (
                    <div
                      key={item.id}
                      ref={(el) => {
                        if (el) rowRefs.current.set(idx, el);
                        else rowRefs.current.delete(idx);
                      }}
                      onMouseEnter={() => {
                        setHoveredId(item.id);
                        onSelect(idx);
                      }}
                      onMouseLeave={() => setHoveredId(null)}
                      onClick={() => handleNodeActivate(item)}
                      className={`relative px-4 py-2 flex items-center gap-3 transition-colors cursor-pointer group border-l-2 ${
                        isSelected
                          ? 'bg-[#1F2530] border-l-[#38BDF8]'
                          : isHighlighted
                            ? 'bg-[#1D232D] border-l-transparent'
                            : 'hover:bg-[#1A1E25] border-l-transparent'
                      }`}
                    >
                      <div
                        className={`pointer-events-none absolute inset-y-0 left-0 ${
                          isHighlighted ? 'bg-[#38BDF8]/[0.16]' : 'bg-[#38BDF8]/[0.08]'
                        }`}
                        style={{ width: `${pct}%` }}
                      />

                      <div className="relative z-10 shrink-0">
                        {isDir ? (
                          <Folder className="w-4 h-4 text-[#38BDF8]" />
                        ) : (
                          <File className="w-4 h-4 text-[#94A3B8]" />
                        )}
                      </div>

                      <div className="relative z-10 flex-1 min-w-0">
                        <div className="flex items-center gap-2">
                          <span className="text-[13px] font-medium text-[#E6EAF0] truncate">
                            {item.name}
                          </span>
                          {isDir && (
                            <span className="text-[11px] text-[#7A8599] tabular-nums shrink-0">
                              {item.file_count.toLocaleString()} 文件
                            </span>
                          )}
                        </div>
                      </div>

                      <div className="relative z-10 flex items-center gap-3 shrink-0 tabular-nums">
                        <span className="text-xs text-[#8A94A6] w-12 text-right">
                          {formatPercent(item.share_of_parent)}
                        </span>
                        <span className="text-xs font-semibold text-[#E6EAF0] w-20 text-right">
                          {formatBytes(item.size)}
                        </span>
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            onReveal(item.path);
                          }}
                          title="在资源管理器中定位"
                          className="p-1 rounded text-[#687385] hover:text-[#E6EAF0] hover:bg-[#272B33] opacity-0 group-hover:opacity-100 transition-opacity cursor-pointer"
                        >
                          <FolderOpen className="w-3.5 h-3.5" />
                        </button>
                        {isDir ? (
                          <ChevronRight className="w-3.5 h-3.5 text-[#5F697A]" />
                        ) : (
                          <span className="w-3.5" />
                        )}
                      </div>
                    </div>
                  );
                })
              )}
            </div>
          )}
        </>
      ) : (
        /* 隐形空间杀手视图：缓存黑洞 + SHA-256 重复大文件 + Top 单文件 */
        <div className="flex flex-col flex-1 min-h-0">
          <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-2 border-b border-[#272B33] bg-[#14161A] shrink-0">
            <div className="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                onClick={() => setKillerTab('caches')}
                className={`px-2.5 py-1 rounded text-[11px] cursor-pointer ${
                  killerTab === 'caches'
                    ? 'bg-[#21252D] text-[#E6EAF0] font-medium'
                    : 'text-[#8A94A6] hover:text-[#E6EAF0]'
                }`}
              >
                缓存黑洞 ({killers?.cache_hotspots.length ?? 0})
                {killers ? ` · ${formatBytes(killers.total_cache_bytes)}` : ''}
              </button>
              <button
                type="button"
                onClick={() => setKillerTab('duplicates')}
                className={`px-2.5 py-1 rounded text-[11px] cursor-pointer ${
                  killerTab === 'duplicates'
                    ? 'bg-[#21252D] text-[#E6EAF0] font-medium'
                    : 'text-[#8A94A6] hover:text-[#E6EAF0]'
                }`}
              >
                重复大文件 ({killers?.duplicate_groups.length ?? 0} 组)
                {killers && killers.total_duplicate_wasted_bytes > 0
                  ? ` · 可省 ${formatBytes(killers.total_duplicate_wasted_bytes)}`
                  : ''}
              </button>
              <button
                type="button"
                onClick={() => setKillerTab('largest')}
                className={`px-2.5 py-1 rounded text-[11px] cursor-pointer ${
                  killerTab === 'largest'
                    ? 'bg-[#21252D] text-[#E6EAF0] font-medium'
                    : 'text-[#8A94A6] hover:text-[#E6EAF0]'
                }`}
              >
                Top 大文件 ({killers?.largest_files.length ?? 0})
              </button>
            </div>

            <div className="flex items-center gap-2 text-[11px]">
              {killerTab === 'duplicates' && (
                <div className="flex items-center gap-1 text-[#8A94A6]">
                  <span>阈值:</span>
                  {[1, 10, 50].map((mb) => (
                    <button
                      key={mb}
                      type="button"
                      onClick={() => setMinDupMb(mb)}
                      className={`px-1.5 py-0.5 rounded border cursor-pointer tabular-nums ${
                        minDupMb === mb
                          ? 'bg-[#38BDF8]/15 text-[#38BDF8] border-[#38BDF8]/40'
                          : 'bg-[#1B1E24] text-[#8A94A6] border-[#272B33]'
                      }`}
                    >
                      ≥{mb}MB
                    </button>
                  ))}
                </div>
              )}
              <button
                type="button"
                disabled={killersLoading}
                onClick={() => void loadKillers(minDupMb)}
                className="flex items-center gap-1 px-2 py-1 rounded bg-[#1B1E24] border border-[#272B33] text-[#CBD5E1] hover:border-[#38BDF8]/60 cursor-pointer disabled:opacity-50"
              >
                <RefreshCw className={`w-3 h-3 ${killersLoading ? 'animate-spin' : ''}`} />
                {killers ? `${killers.elapsed_ms} ms` : '分析'}
              </button>
            </div>
          </div>

          <div className="flex-1 overflow-y-auto p-3 space-y-2">
            {killersLoading && !killers ? (
              <div className="h-full flex items-center justify-center text-xs text-[#687385]">
                正在执行两阶段采样与 SHA-256 精确去重分析...
              </div>
            ) : killerTab === 'caches' ? (
              (killers?.cache_hotspots.length ?? 0) === 0 ? (
                <div className="h-full flex items-center justify-center text-xs text-[#687385]">
                  当前索引目录中未发现大于 1 MB 的常见构建/应用缓存目录
                </div>
              ) : (
                killers!.cache_hotspots.map((spot) => {
                  const confirming = confirmTrashPath === spot.path;
                  return (
                    <div
                      key={spot.id}
                      className="rounded border border-[#272B33] bg-[#181B20] px-3.5 py-2.5 flex items-center justify-between gap-3"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                          <Folder className="w-4 h-4 text-[#F59E0B] shrink-0" />
                          <span className="text-[13px] font-medium text-[#E6EAF0] truncate">
                            {spot.name}
                          </span>
                          <span className="text-[10px] px-1.5 py-0.5 rounded bg-[#21252D] text-[#94A3B8] border border-[#2D323C] shrink-0">
                            {spot.category}
                          </span>
                          <span className="text-[11px] text-[#687385] tabular-nums shrink-0">
                            {spot.file_count.toLocaleString()} 文件
                          </span>
                        </div>
                        <p className="text-[11px] font-mono text-[#7A8599] truncate mt-1">
                          {spot.path}
                        </p>
                      </div>

                      <div className="flex items-center gap-2 shrink-0">
                        <span className="text-xs font-semibold text-[#F59E0B] tabular-nums mr-1">
                          {formatBytes(spot.size)}
                        </span>
                        {confirming ? (
                          <>
                            <button
                              type="button"
                              onClick={() => void handleConfirmTrash(spot.path)}
                              className="px-2 py-1 rounded text-[11px] font-medium bg-[#F59E0B] text-[#14161A] cursor-pointer"
                            >
                              确认进回收站
                            </button>
                            <button
                              type="button"
                              onClick={() => setConfirmTrashPath(null)}
                              className="px-2 py-1 rounded text-[11px] text-[#CBD5E1] bg-[#21252D] cursor-pointer"
                            >
                              取消
                            </button>
                          </>
                        ) : (
                          <>
                            <button
                              type="button"
                              onClick={() => {
                                setTab('explorer');
                                onDrillDown(spot.path);
                              }}
                              className="px-2 py-1 rounded text-[11px] bg-[#21252D] text-[#CBD5E1] border border-[#2D323C] hover:border-[#38BDF8]/60 cursor-pointer"
                            >
                              钻取
                            </button>
                            <button
                              type="button"
                              onClick={() => onReveal(spot.path)}
                              className="p-1.5 rounded text-[#8A94A6] hover:text-[#E6EAF0] hover:bg-[#272B33] cursor-pointer"
                              title="定位目录"
                            >
                              <FolderOpen className="w-3.5 h-3.5" />
                            </button>
                            <button
                              type="button"
                              onClick={() => setConfirmTrashPath(spot.path)}
                              className="p-1.5 rounded text-[#F59E0B]/80 hover:text-[#F59E0B] hover:bg-[#F59E0B]/15 cursor-pointer"
                              title="安全移至回收站"
                            >
                              <Trash2 className="w-3.5 h-3.5" />
                            </button>
                          </>
                        )}
                      </div>
                    </div>
                  );
                })
              )
            ) : killerTab === 'duplicates' ? (
              (killers?.duplicate_groups.length ?? 0) === 0 ? (
                <div className="h-full flex flex-col items-center justify-center text-xs text-[#687385] gap-1">
                  <CopyCheck className="w-5 h-5 text-emerald-400" />
                  <span>未检测到 ≥ {minDupMb} MB 的重复大文件（SHA-256 精确核验）</span>
                </div>
              ) : (
                killers!.duplicate_groups.map((group) => (
                  <div
                    key={`${group.hash_prefix}-${group.size}`}
                    className="rounded border border-[#272B33] bg-[#181B20] overflow-hidden"
                  >
                    <div className="px-3.5 py-2 bg-[#1D2129] border-b border-[#272B33] flex items-center justify-between text-xs">
                      <div className="flex items-center gap-2">
                        <span className="font-mono text-[11px] text-[#38BDF8]">
                          SHA256:{group.hash_prefix}
                        </span>
                        <span className="text-[#CBD5E1] tabular-nums">
                          {group.files.length} 份完全一致 · 单份 {formatBytes(group.size)}
                        </span>
                      </div>
                      <span className="text-[#F59E0B] font-semibold tabular-nums">
                        冗余可省 {formatBytes(group.wasted_bytes)}
                      </span>
                    </div>
                    <div className="divide-y divide-[#272B33]/50">
                      {group.files.map((f, idx) => {
                        const confirming = confirmTrashPath === f.path;
                        return (
                          <div
                            key={f.path}
                            className="px-3.5 py-2 flex items-center justify-between gap-2 text-xs"
                          >
                            <div className="min-w-0 flex-1">
                              <div className="flex items-center gap-2">
                                <span className="text-[#E6EAF0] font-medium truncate">
                                  {f.name}
                                </span>
                                {idx === 0 && (
                                  <span className="text-[10px] px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-300 shrink-0">
                                    建议保留
                                  </span>
                                )}
                              </div>
                              <p className="text-[11px] font-mono text-[#7A8599] truncate">
                                {f.parent_path}
                              </p>
                            </div>
                            <div className="flex items-center gap-1.5 shrink-0">
                              {confirming ? (
                                <>
                                  <button
                                    type="button"
                                    onClick={() => void handleConfirmTrash(f.path)}
                                    className="px-2 py-1 rounded text-[11px] font-medium bg-[#F59E0B] text-[#14161A] cursor-pointer"
                                  >
                                    确认移至回收站
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => setConfirmTrashPath(null)}
                                    className="px-2 py-1 rounded text-[11px] text-[#CBD5E1] bg-[#21252D] cursor-pointer"
                                  >
                                    取消
                                  </button>
                                </>
                              ) : (
                                <>
                                  <button
                                    type="button"
                                    onClick={() => onReveal(f.path)}
                                    className="p-1 rounded text-[#8A94A6] hover:text-[#E6EAF0] hover:bg-[#272B33] cursor-pointer"
                                    title="定位文件"
                                  >
                                    <FolderOpen className="w-3.5 h-3.5" />
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => setConfirmTrashPath(f.path)}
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
                  </div>
                ))
              )
            ) : (
              (killers?.largest_files ?? []).map((file) => {
                const confirming = confirmTrashPath === file.path;
                return (
                  <div
                    key={file.id}
                    className="rounded border border-[#272B33] bg-[#181B20] px-3.5 py-2 flex items-center justify-between gap-3"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2">
                        <File className="w-4 h-4 text-[#94A3B8] shrink-0" />
                        <span className="text-[13px] font-medium text-[#E6EAF0] truncate">
                          {file.name}
                        </span>
                      </div>
                      <p className="text-[11px] font-mono text-[#7A8599] truncate mt-0.5">
                        {file.path}
                      </p>
                    </div>
                    <div className="flex items-center gap-2 shrink-0">
                      <span className="text-xs font-semibold text-[#38BDF8] tabular-nums">
                        {formatBytes(file.size)}
                      </span>
                      {confirming ? (
                        <>
                          <button
                            type="button"
                            onClick={() => void handleConfirmTrash(file.path)}
                            className="px-2 py-1 rounded text-[11px] font-medium bg-[#F59E0B] text-[#14161A] cursor-pointer"
                          >
                            确认进回收站
                          </button>
                          <button
                            type="button"
                            onClick={() => setConfirmTrashPath(null)}
                            className="px-2 py-1 rounded text-[11px] text-[#CBD5E1] bg-[#21252D] cursor-pointer"
                          >
                            取消
                          </button>
                        </>
                      ) : (
                        <>
                          <button
                            type="button"
                            onClick={() => onReveal(file.path)}
                            className="p-1 rounded text-[#8A94A6] hover:text-[#E6EAF0] hover:bg-[#272B33] cursor-pointer"
                            title="定位文件"
                          >
                            <FolderOpen className="w-3.5 h-3.5" />
                          </button>
                          <button
                            type="button"
                            onClick={() => setConfirmTrashPath(file.path)}
                            className="p-1 rounded text-[#F59E0B]/80 hover:text-[#F59E0B] hover:bg-[#F59E0B]/15 cursor-pointer"
                            title="移至回收站"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                          </button>
                        </>
                      )}
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
}
