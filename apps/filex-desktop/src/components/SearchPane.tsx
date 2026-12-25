import { useEffect, useRef, useState } from 'react';
import {
  AppWindow,
  Copy,
  ExternalLink,
  Eye,
  File,
  Folder,
  FolderOpen,
  FolderSearch,
  HardDrive,
  Link2,
  Play,
  Sparkles,
} from 'lucide-react';
import { filexApi } from '../lib/bridge';
import { formatBytes, formatPercent, formatTime } from '../lib/format';
import type { CommandItem, FilePreview, SearchHit } from '../types';

interface SearchPaneProps {
  hits: SearchHit[];
  commands: CommandItem[];
  selectedIndex: number;
  indexedRoots: string[];
  deepIndexing: boolean;
  onSelect: (index: number) => void;
  onOpen: (path: string) => void;
  onReveal: (path: string) => void;
  onCopy: (text: string) => void;
  onInspectDir: (path: string) => void;
  onInsertSyntax: (token: string) => void;
  onExecuteCommand: (cmd: CommandItem, secondary?: boolean) => void;
  onOpenScopeModal: () => void;
}

const SYNTAX_HINTS = [
  { label: '仅文件夹', token: 'type:dir' },
  { label: '大于 50MB', token: 'size:>50mb' },
  { label: '可执行文件', token: 'ext:exe' },
  { label: '压缩包', token: 'ext:zip,7z,rar' },
];

export function SearchPane({
  hits,
  commands,
  selectedIndex,
  indexedRoots,
  deepIndexing,
  onSelect,
  onOpen,
  onReveal,
  onCopy,
  onInspectDir,
  onInsertSyntax,
  onExecuteCommand,
  onOpenScopeModal,
}: SearchPaneProps) {
  const itemRefs = useRef<Map<number, HTMLButtonElement>>(new Map());
  const [preview, setPreview] = useState<FilePreview | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);

  const activeCommand = selectedIndex < commands.length ? commands[selectedIndex] ?? null : null;
  const activeHit =
    selectedIndex >= commands.length ? hits[selectedIndex - commands.length] ?? null : null;

  useEffect(() => {
    const el = itemRefs.current.get(selectedIndex);
    el?.scrollIntoView({ block: 'nearest' });
  }, [selectedIndex, commands.length, hits.length]);

  // 选中普通文件时异步拉取右侧安全预览（带竞态取消，快速滚动不闪烁）
  useEffect(() => {
    if (!activeHit || activeHit.kind !== 'file') {
      setPreview(null);
      setPreviewLoading(false);
      return;
    }

    let cancelled = false;
    setPreviewLoading(true);
    const timer = window.setTimeout(() => {
      void filexApi
        .previewFile(activeHit.path)
        .then((res) => {
          if (!cancelled) setPreview(res);
        })
        .catch(() => {
          if (!cancelled) setPreview(null);
        })
        .finally(() => {
          if (!cancelled) setPreviewLoading(false);
        });
    }, 55);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [activeHit?.id, activeHit?.path, activeHit?.kind]);

  const setItemRef = (globalIdx: number) => (el: HTMLButtonElement | null) => {
    if (el) {
      itemRefs.current.set(globalIdx, el);
    } else {
      itemRefs.current.delete(globalIdx);
    }
  };

  const totalItems = commands.length + hits.length;

  return (
    <div className="flex flex-1 min-h-0 min-w-0 overflow-hidden">
      {/* 左侧统一键盘焦点列表（快捷直达 + 文件结果无缝衔接） */}
      <div className="flex flex-col flex-1 min-w-0 overflow-hidden border-r border-[#272B33]">
        <div className="flex items-center flex-wrap gap-1.5 px-3.5 py-1.5 border-b border-[#272B33]/80 bg-[#14161A] shrink-0">
          <span className="text-[11px] text-[#8A94A6] mr-0.5 whitespace-nowrap shrink-0">
            快捷筛选
          </span>
          {SYNTAX_HINTS.map((item) => (
            <button
              key={item.token}
              type="button"
              onClick={() => onInsertSyntax(item.token)}
              title={`${item.label} (${item.token})`}
              className="px-2 py-0.5 text-[11px] rounded bg-[#1B1E24] text-[#B6C0D0] border border-[#272B33] hover:border-[#38BDF8]/60 hover:text-[#E6EAF0] transition-colors cursor-pointer whitespace-nowrap shrink-0"
            >
              {item.label}
              <span className="hidden min-[880px]:inline ml-1 text-[#687385] font-mono">
                {item.token}
              </span>
            </button>
          ))}
        </div>

        <div className="flex-1 overflow-y-auto">
          {totalItems === 0 ? (
            <div className="h-full flex flex-col items-center justify-center text-center px-6">
              <p className="text-sm text-[#B6C0D0]">没有找到匹配的文件、目录或应用</p>
              <p className="text-xs text-[#687385] mt-1.5">
                试试输入部分名称、算式（<code className="text-[#8A94A6]">256gb to mb</code>），或{' '}
                <code className="text-[#8A94A6]">type:dir size:&gt;100mb</code>
              </p>
              {indexedRoots.length > 0 && (
                <p className="text-[11px] text-[#687385] mt-3 max-w-md truncate">
                  当前索引范围（{indexedRoots.length} 个目录）：
                  {indexedRoots
                    .map((r) => r.split(/[\\/]/).filter(Boolean).pop() || r)
                    .slice(0, 6)
                    .join('、')}
                  {indexedRoots.length > 6 ? ' 等' : ''}
                  {deepIndexing ? '（正在后台补全深层目录）' : ''}
                </p>
              )}
              <button
                type="button"
                onClick={onOpenScopeModal}
                className="mt-3 inline-flex items-center gap-1.5 px-3 py-1.5 rounded text-xs bg-[#1E232B] text-[#E6EAF0] border border-[#2D333E] hover:border-[#38BDF8]/60 transition-colors cursor-pointer"
              >
                <FolderSearch className="w-3.5 h-3.5 text-[#38BDF8]" />
                管理索引范围（添加目录）
              </button>
            </div>
          ) : (
            <>
              {commands.length > 0 && (
                <div className="border-b border-[#272B33] bg-[#161A21] divide-y divide-[#272B33]/50">
                  {commands.map((cmd, idx) => {
                    const isSelected = idx === selectedIndex;
                    const isAppQuick = cmd.action_kind === 'inspect_app';
                    return (
                      <button
                        key={cmd.id}
                        ref={setItemRef(idx)}
                        type="button"
                        onClick={() => onSelect(idx)}
                        onDoubleClick={() => onExecuteCommand(cmd, false)}
                        className={`w-full text-left px-3.5 py-2.5 flex items-center gap-2.5 transition-colors cursor-pointer ${
                          isSelected
                            ? 'bg-[#1F2733] border-l-2 border-l-[#38BDF8]'
                            : 'hover:bg-[#1C212A] border-l-2 border-l-transparent'
                        }`}
                      >
                        {isAppQuick ? (
                          <AppWindow className="w-4 h-4 text-[#38BDF8] shrink-0" />
                        ) : (
                          <Sparkles className="w-4 h-4 text-[#38BDF8] shrink-0" />
                        )}
                        <div className="flex-1 min-w-0">
                          <div className="text-[13px] font-semibold text-[#E6EAF0] truncate">
                            {cmd.title}
                          </div>
                          <div className="text-[11px] text-[#8A94A6] truncate mt-0.5">
                            {cmd.subtitle}
                          </div>
                        </div>
                        <span className="shrink-0 text-[10px] px-1.5 py-0.5 rounded bg-[#38BDF8]/15 text-[#38BDF8] border border-[#38BDF8]/30">
                          {cmd.badge}
                        </span>
                      </button>
                    );
                  })}
                </div>
              )}

              <div className="divide-y divide-[#272B33]/40">
                {hits.map((hit, idx) => {
                  const globalIdx = commands.length + idx;
                  const isSelected = globalIdx === selectedIndex;
                  const widthPct = Math.max(
                    2,
                    Math.min(100, Math.round(hit.parent_size_ratio * 100)),
                  );
                  return (
                    <button
                      key={hit.id}
                      ref={setItemRef(globalIdx)}
                      type="button"
                      onClick={() => onSelect(globalIdx)}
                      onDoubleClick={() => onOpen(hit.path)}
                      className={`w-full text-left px-3.5 py-2.5 flex items-center gap-3 transition-colors cursor-pointer ${
                        isSelected
                          ? 'bg-[#1E232B] border-l-2 border-l-[#38BDF8]'
                          : 'hover:bg-[#191C22] border-l-2 border-l-transparent'
                      }`}
                    >
                      <div className="shrink-0">
                        {hit.kind === 'directory' ? (
                          <Folder className="w-4 h-4 text-[#38BDF8]" />
                        ) : hit.kind === 'symlink' ? (
                          <Link2 className="w-4 h-4 text-[#8A94A6]" />
                        ) : (
                          <File className="w-4 h-4 text-[#94A3B8]" />
                        )}
                      </div>

                      <div className="flex-1 min-w-0">
                        <div className="flex items-center gap-2">
                          <span className="text-[13px] font-medium text-[#E6EAF0] truncate">
                            {hit.name}
                          </span>
                          {hit.kind === 'directory' && hit.descendant_count > 0 && (
                            <span className="text-[11px] text-[#687385] shrink-0 tabular-nums">
                              {hit.descendant_count.toLocaleString()} 项
                            </span>
                          )}
                        </div>
                        <p className="text-[11px] text-[#7A8599] truncate mt-0.5">
                          {hit.parent_path || hit.path}
                        </p>
                      </div>

                      <div className="shrink-0 w-20 min-[820px]:w-24 text-right">
                        <div className="text-[12px] font-medium text-[#CBD5E1] tabular-nums">
                          {formatBytes(hit.size)}
                        </div>
                        <div className="mt-1 h-1 w-full bg-[#242830] rounded-full overflow-hidden">
                          <div
                            className="h-full bg-[#38BDF8]/80 rounded-full"
                            style={{ width: `${widthPct}%` }}
                          />
                        </div>
                      </div>
                    </button>
                  );
                })}
              </div>
            </>
          )}
        </div>
      </div>

      {/* 右侧精密详情检查器（响应式自适应宽度，避免窄窗口下右侧内容被裁切） */}
      <aside className="w-[clamp(230px,33%,330px)] shrink-0 min-w-0 bg-[#181B20] flex flex-col min-h-0 overflow-hidden">
        {activeCommand ? (
          <div className="flex flex-col h-full p-3.5 overflow-y-auto">
            <div className="flex items-start gap-2.5 pb-3.5 border-b border-[#272B33]">
              <div className="p-2 rounded-md bg-[#21252D] border border-[#2D323C] shrink-0">
                {activeCommand.action_kind === 'inspect_app' ? (
                  <AppWindow className="w-5 h-5 text-[#38BDF8]" />
                ) : (
                  <Sparkles className="w-5 h-5 text-[#38BDF8]" />
                )}
              </div>
              <div className="min-w-0 flex-1">
                <h2 className="text-sm font-semibold text-[#E6EAF0] break-all leading-snug">
                  {activeCommand.title}
                </h2>
                <p className="text-[11px] text-[#8A94A6] mt-1 break-words">
                  {activeCommand.badge} · {activeCommand.provider}
                </p>
              </div>
            </div>

            <div className="py-3.5 border-b border-[#272B33]">
              <div className="text-[11px] text-[#8A94A6] mb-1.5">
                {activeCommand.action_kind === 'inspect_app' ? '启动入口 / 详情' : '说明'}
              </div>
              <p className="text-[11px] text-[#CBD5E1] font-mono break-all leading-relaxed bg-[#14161A] border border-[#272B33] rounded p-2">
                {activeCommand.copy_text || activeCommand.subtitle}
              </p>
            </div>

            <div className="pt-3.5 mt-auto space-y-1.5">
              <button
                type="button"
                onClick={() => onExecuteCommand(activeCommand, false)}
                className="w-full flex items-center justify-between gap-2 px-3 py-2 rounded bg-[#38BDF8] text-[#0E1319] font-medium text-xs hover:bg-[#56C8FA] transition-colors cursor-pointer min-w-0"
              >
                <span className="flex items-center gap-1.5 min-w-0 truncate">
                  <Play className="w-3.5 h-3.5 shrink-0" />
                  <span className="truncate">
                    {activeCommand.action_kind === 'inspect_app'
                      ? '启动应用'
                      : activeCommand.action_kind === 'copy_text'
                        ? '复制计算结果'
                        : '执行指令'}
                  </span>
                </span>
                <kbd className="text-[10px] px-1.5 py-0.5 rounded bg-[#0E1319]/15 font-mono shrink-0">
                  Enter
                </kbd>
              </button>

              {activeCommand.action_kind === 'inspect_app' && (
                <button
                  type="button"
                  onClick={() => onExecuteCommand(activeCommand, true)}
                  className="w-full flex items-center justify-between gap-2 px-3 py-2 rounded bg-[#21252D] text-[#E6EAF0] text-xs border border-[#2D323C] hover:border-[#38BDF8]/60 transition-colors cursor-pointer min-w-0"
                >
                  <span className="flex items-center gap-1.5 min-w-0 truncate">
                    <FolderOpen className="w-3.5 h-3.5 text-[#38BDF8] shrink-0" />
                    <span className="truncate">解剖应用关键文件</span>
                  </span>
                  <kbd className="text-[10px] text-[#8A94A6] font-mono shrink-0">Tab</kbd>
                </button>
              )}

              {activeCommand.copy_text && (
                <button
                  type="button"
                  onClick={() => onCopy(activeCommand.copy_text!)}
                  className="w-full flex items-center justify-between gap-2 px-3 py-2 rounded bg-[#1B1E24] text-[#B6C0D0] text-xs border border-[#272B33] hover:text-[#E6EAF0] transition-colors cursor-pointer min-w-0"
                >
                  <span className="flex items-center gap-1.5 min-w-0 truncate">
                    <Copy className="w-3.5 h-3.5 text-[#8A94A6] shrink-0" />
                    <span className="truncate">复制路径 / 文本</span>
                  </span>
                  <kbd className="text-[10px] text-[#687385] font-mono shrink-0">Ctrl+Shift+C</kbd>
                </button>
              )}
            </div>
          </div>
        ) : activeHit ? (
          <div className="flex flex-col h-full p-3.5 overflow-y-auto">
            <div className="flex items-start gap-2.5 pb-3 border-b border-[#272B33] shrink-0">
              <div className="p-2 rounded-md bg-[#21252D] border border-[#2D323C] shrink-0">
                {activeHit.kind === 'directory' ? (
                  <Folder className="w-4 h-4 text-[#38BDF8]" />
                ) : (
                  <File className="w-4 h-4 text-[#CBD5E1]" />
                )}
              </div>
              <div className="min-w-0 flex-1">
                <h2 className="text-[13px] font-semibold text-[#E6EAF0] break-all leading-snug">
                  {activeHit.name}
                </h2>
                <p className="text-[11px] text-[#8A94A6] mt-0.5 tabular-nums break-words">
                  {formatBytes(activeHit.size)} · 占 {formatPercent(activeHit.parent_size_ratio)}
                  {activeHit.kind === 'directory'
                    ? ` · ${activeHit.descendant_count.toLocaleString()} 项`
                    : ''}
                </p>
              </div>
            </div>

            {/* 实时内容预览区（图片 / 代码 / 文本 / 日志） */}
            {activeHit.kind === 'file' && (
              <div className="py-3 border-b border-[#272B33] flex flex-col min-h-0">
                <div className="flex items-center justify-between mb-1.5">
                  <span className="flex items-center gap-1 text-[11px] text-[#8A94A6]">
                    <Eye className="w-3 h-3 text-[#38BDF8]" />
                    实时预览
                    {preview?.language ? (
                      <span className="font-mono text-[#687385]">.{preview.language}</span>
                    ) : null}
                  </span>
                  {preview?.truncated && (
                    <span className="text-[10px] text-[#687385]">已截取前 16KB</span>
                  )}
                </div>

                {previewLoading ? (
                  <div className="h-28 rounded bg-[#14161A] border border-[#272B33] flex items-center justify-center text-[11px] text-[#687385]">
                    正在读取预览...
                  </div>
                ) : preview?.kind === 'image' ? (
                  <div className="rounded bg-[#101216] border border-[#272B33] p-2 flex items-center justify-center min-h-[120px] max-h-[170px] overflow-hidden">
                    <img
                      src={preview.content}
                      alt={activeHit.name}
                      className="max-h-[154px] max-w-full object-contain rounded"
                    />
                  </div>
                ) : preview?.kind === 'text' ? (
                  <pre className="rounded bg-[#111318] border border-[#272B33] p-2.5 text-[10.5px] leading-[1.45] font-mono text-[#CBD5E1] overflow-auto max-h-[175px] whitespace-pre-wrap break-all select-text">
                    {preview.content || '(空文件)'}
                  </pre>
                ) : (
                  <div className="rounded bg-[#14161A] border border-[#272B33] p-2.5 text-[11px] text-[#7A8599]">
                    {preview?.content || '二进制或受保护文件，按 Enter 用默认应用打开'}
                  </div>
                )}
              </div>
            )}

            <div className="py-2.5 space-y-1.5 text-[11px] border-b border-[#272B33] shrink-0">
              <div className="flex items-center justify-between">
                <span className="text-[#8A94A6]">修改时间</span>
                <span className="text-[#CBD5E1] tabular-nums">
                  {formatTime(activeHit.modified_unix_ms)}
                </span>
              </div>
              <p className="text-[10.5px] text-[#94A3B8] font-mono break-all leading-relaxed bg-[#14161A] border border-[#272B33] rounded p-1.5 select-text">
                {activeHit.path}
              </p>
            </div>

            <div className="pt-3 mt-auto space-y-1.5 shrink-0">
              <button
                type="button"
                onClick={() => onOpen(activeHit.path)}
                className="w-full flex items-center justify-between gap-2 px-3 py-2 rounded bg-[#38BDF8] text-[#0E1319] font-medium text-xs hover:bg-[#56C8FA] transition-colors cursor-pointer min-w-0"
              >
                <span className="flex items-center gap-1.5 min-w-0 truncate">
                  <ExternalLink className="w-3.5 h-3.5 shrink-0" />
                  <span className="truncate">
                    打开{activeHit.kind === 'directory' ? '文件夹' : '文件'}
                  </span>
                </span>
                <kbd className="text-[10px] px-1.5 py-0.5 rounded bg-[#0E1319]/15 font-mono shrink-0">
                  Enter
                </kbd>
              </button>

              {activeHit.kind === 'directory' ? (
                <button
                  type="button"
                  onClick={() => onInspectDir(activeHit.path)}
                  className="w-full flex items-center justify-between gap-2 px-3 py-1.5 rounded bg-[#21252D] text-[#E6EAF0] text-xs border border-[#2D323C] hover:border-[#38BDF8]/60 transition-colors cursor-pointer min-w-0"
                >
                  <span className="flex items-center gap-1.5 min-w-0 truncate">
                    <HardDrive className="w-3.5 h-3.5 text-[#38BDF8] shrink-0" />
                    <span className="truncate">钻取查看目录空间</span>
                  </span>
                  <kbd className="text-[10px] text-[#8A94A6] font-mono shrink-0">Tab</kbd>
                </button>
              ) : (
                <button
                  type="button"
                  onClick={() => onReveal(activeHit.path)}
                  className="w-full flex items-center justify-between gap-2 px-3 py-1.5 rounded bg-[#21252D] text-[#E6EAF0] text-xs border border-[#2D323C] hover:border-[#3E4654] transition-colors cursor-pointer min-w-0"
                >
                  <span className="flex items-center gap-1.5 min-w-0 truncate">
                    <FolderOpen className="w-3.5 h-3.5 text-[#8A94A6] shrink-0" />
                    <span className="truncate">在文件夹中定位</span>
                  </span>
                  <kbd className="text-[10px] text-[#8A94A6] font-mono shrink-0">Tab</kbd>
                </button>
              )}

              <button
                type="button"
                onClick={() => onCopy(activeHit.path)}
                className="w-full flex items-center justify-between gap-2 px-3 py-1.5 rounded bg-[#1B1E24] text-[#B6C0D0] text-xs border border-[#272B33] hover:text-[#E6EAF0] hover:border-[#383F4B] transition-colors cursor-pointer min-w-0"
              >
                <span className="flex items-center gap-1.5 min-w-0 truncate">
                  <Copy className="w-3.5 h-3.5 text-[#8A94A6] shrink-0" />
                  <span className="truncate">复制完整路径</span>
                </span>
                <kbd className="text-[10px] text-[#687385] font-mono shrink-0">Ctrl+Shift+C</kbd>
              </button>
            </div>
          </div>
        ) : (
          <div className="h-full flex items-center justify-center text-xs text-[#687385] p-4">
            使用 ↑↓ 选择任意条目，Enter 直接打开，Tab 定位或解剖
          </div>
        )}
      </aside>
    </div>
  );
}
