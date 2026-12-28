import { useMemo, useState } from 'react';
import {
  AppWindow,
  File,
  Folder,
  HardDrive,
  Search,
  Sparkles,
  Trash2,
} from 'lucide-react';
import { DEMO_APP_PROFILES, DEMO_FILES } from '../data/releases';
import type { SiteMessages } from '../i18n/messages';

type DemoTab = 'search' | 'apps' | 'storage';

function evalQuickCalc(raw: string): string | null {
  const q = raw.trim().toLowerCase();
  const conv = q.match(/^(\d+(?:\.\d+)?)\s*(tb|gb|mb|kb)\s*(?:to|in|->)\s*(tb|gb|mb|kb|b)$/);
  if (conv) {
    const val = Number.parseFloat(conv[1]);
    const factors: Record<string, number> = {
      b: 1,
      kb: 1024,
      mb: 1024 ** 2,
      gb: 1024 ** 3,
      tb: 1024 ** 4,
    };
    const out = (val * factors[conv[2]]) / factors[conv[3]];
    const text = Number.isInteger(out) ? String(out) : out.toFixed(2).replace(/\.?0+$/, '');
    return `${text} ${conv[3].toUpperCase()}`;
  }
  if (/^[\d\s.+\-*/()]+$/.test(q) && /[+\-*/]/.test(q)) {
    try {
      // 仅对纯数字与四则符号求值，确保在线演示安全
      const val = Function(`"use strict"; return (${q});`)() as number;
      if (typeof val === 'number' && Number.isFinite(val)) {
        return Number.isInteger(val) ? String(val) : val.toFixed(2).replace(/\.?0+$/, '');
      }
    } catch {
      return null;
    }
  }
  return null;
}

const TREEMAP_BLOCKS = [
  { name: 'AppData', size: '48.6 GB', pct: '52.6%', left: 0, top: 0, w: 54, h: 100, tone: '#1D3E57' },
  { name: 'Downloads', size: '27.9 GB', pct: '30.2%', left: 54, top: 0, w: 46, h: 58, tone: '#254C6A' },
  { name: 'node_modules', size: '11.4 GB', pct: '12.3%', left: 54, top: 58, w: 30, h: 42, tone: '#9A430D' },
  { name: 'target', size: '4.5 GB', pct: '4.9%', left: 84, top: 58, w: 16, h: 42, tone: '#3A3228' },
];

interface LiveDemoConsoleProps {
  t: SiteMessages['demo'];
}

export function LiveDemoConsole({ t }: LiveDemoConsoleProps) {
  const [tab, setTab] = useState<DemoTab>('search');
  const [query, setQuery] = useState('');
  const [selectedIdx, setSelectedIdx] = useState(0);
  const [hoveredBlock, setHoveredBlock] = useState<string | null>(null);

  const calcResult = useMemo(() => evalQuickCalc(query), [query]);

  const filteredFiles = useMemo(() => {
    const tokens = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
    if (tokens.length === 0) return DEMO_FILES;

    return DEMO_FILES.filter((file) =>
      tokens.every((tok) => {
        if (tok === 'type:dir') return file.kind === 'dir';
        if (tok === 'type:file') return file.kind === 'file';
        if (tok.startsWith('ext:')) {
          const exts = tok.slice(4).split(',');
          return Boolean(file.ext && exts.includes(file.ext));
        }
        if (tok.startsWith('size:>')) {
          const mb = Number.parseFloat(tok.slice(6).replace(/mb|m/g, ''));
          return Number.isFinite(mb) ? file.sizeBytes > mb * 1024 * 1024 : true;
        }
        return (
          file.name.toLowerCase().includes(tok) || file.path.toLowerCase().includes(tok)
        );
      }),
    );
  }, [query]);

  const activeFile = filteredFiles[Math.min(selectedIdx, Math.max(0, filteredFiles.length - 1))];

  return (
    <div className="rounded-lg border border-[#2A303B] bg-[#14171D] text-[#E6EAF0] shadow-[0_24px_60px_-20px_rgba(16,20,24,0.35)] overflow-hidden">
      {/* 模拟真实 FileX 顶部搜索栏 */}
      <div className="flex items-center gap-2.5 px-3.5 h-12 border-b border-[#252A34] bg-[#181C23]">
        <img src="/filex-mark.svg" alt="FileX" className="w-5 h-5 shrink-0" />
        <Search className="w-3.5 h-3.5 text-[#7A8599] shrink-0" />
        <input
          type="text"
          autoComplete="off"
          autoCorrect="off"
          autoCapitalize="off"
          spellCheck={false}
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setTab('search');
            setSelectedIdx(0);
          }}
          placeholder={t.placeholder}
          className="w-full bg-transparent text-[13px] text-[#E6EAF0] placeholder:text-[#667285] focus:outline-none"
        />
        <span className="shrink-0 text-[10px] font-mono px-1.5 py-0.5 rounded bg-[#F6821F]/15 text-[#F6821F] border border-[#F6821F]/35">
          {t.liveBadge}
        </span>
      </div>

      {/* 三视图切换条 */}
      <div className="flex items-center justify-between gap-2 px-3 h-9 border-b border-[#252A34] bg-[#14171D] text-[11px]">
        <div className="flex items-center gap-1 min-w-0">
          <button
            type="button"
            onClick={() => setTab('search')}
            className={`flex items-center gap-1.5 px-2 py-1 rounded transition-colors cursor-pointer whitespace-nowrap ${
              tab === 'search' ? 'bg-[#232833] text-white font-medium' : 'text-[#8A94A6] hover:text-white'
            }`}
          >
            <Search className="w-3 h-3 shrink-0" />
            {t.tabs.search}
          </button>
          <button
            type="button"
            onClick={() => setTab('apps')}
            className={`flex items-center gap-1.5 px-2 py-1 rounded transition-colors cursor-pointer whitespace-nowrap ${
              tab === 'apps' ? 'bg-[#232833] text-white font-medium' : 'text-[#8A94A6] hover:text-white'
            }`}
          >
            <AppWindow className="w-3 h-3 shrink-0" />
            {t.tabs.apps}
          </button>
          <button
            type="button"
            onClick={() => setTab('storage')}
            className={`flex items-center gap-1.5 px-2 py-1 rounded transition-colors cursor-pointer whitespace-nowrap ${
              tab === 'storage' ? 'bg-[#232833] text-white font-medium' : 'text-[#8A94A6] hover:text-white'
            }`}
          >
            <HardDrive className="w-3 h-3 shrink-0" />
            {t.tabs.storage}
          </button>
        </div>

        <span className="hidden sm:inline text-[10px] font-mono text-[#7A8599] tabular-nums shrink-0">
          {t.engineBadge}
        </span>
      </div>

      {/* 主体展示区 */}
      {tab === 'search' && (
        <div className="min-h-[296px] flex flex-col">
          {/* 快速点选演示词 */}
          <div className="flex items-center gap-1.5 px-3 py-1.5 border-b border-[#252A34]/70 bg-[#12151A] overflow-x-auto">
            <span className="text-[10px] text-[#687385] shrink-0">{t.tryLabel}</span>
            {['type:dir', 'ext:exe', '256gb to mb', ''].map((preset) => (
              <button
                key={preset || 'reset'}
                type="button"
                onClick={() => {
                  setQuery(preset);
                  setSelectedIdx(0);
                }}
                className="shrink-0 px-1.5 py-0.5 text-[10px] font-mono rounded bg-[#1B2029] text-[#B6C0D0] border border-[#2A303B] hover:border-[#F6821F]/70 hover:text-white cursor-pointer"
              >
                {preset || t.resetLabel}
              </button>
            ))}
          </div>

          {calcResult && (
            <div className="px-3.5 py-2.5 bg-[#1C212A] border-b border-[#2A303B] flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Sparkles className="w-4 h-4 text-[#F6821F]" />
                <div>
                  <div className="text-sm font-semibold text-white tabular-nums">= {calcResult}</div>
                  <div className="text-[10.5px] text-[#8A94A6]">{t.calcSubtitle}</div>
                </div>
              </div>
              <span className="text-[10px] px-1.5 py-0.5 rounded bg-[#F6821F]/15 text-[#F6821F]">
                {t.calcBadge}
              </span>
            </div>
          )}

          <div className="grid grid-cols-1 sm:grid-cols-12 flex-1">
            <div className="sm:col-span-7 divide-y divide-[#252A34]/50 border-b sm:border-b-0 sm:border-r border-[#252A34]">
              {filteredFiles.length === 0 ? (
                <div className="p-6 text-center text-xs text-[#7A8599]">{t.noMatches}</div>
              ) : (
                filteredFiles.map((item, idx) => {
                  const active = idx === Math.min(selectedIdx, filteredFiles.length - 1);
                  return (
                    <button
                      key={item.id}
                      type="button"
                      onClick={() => setSelectedIdx(idx)}
                      className={`w-full text-left px-3 py-2 flex items-center gap-2.5 cursor-pointer transition-colors ${
                        active
                          ? 'bg-[#1F2530] border-l-2 border-l-[#F6821F]'
                          : 'hover:bg-[#191D25] border-l-2 border-l-transparent'
                      }`}
                    >
                      {item.kind === 'dir' ? (
                        <Folder className="w-3.5 h-3.5 text-[#38BDF8] shrink-0" />
                      ) : (
                        <File className="w-3.5 h-3.5 text-[#94A3B8] shrink-0" />
                      )}
                      <div className="min-w-0 flex-1">
                        <div className="text-xs font-medium text-[#E6EAF0] truncate">
                          {item.name}
                        </div>
                        <div className="text-[10px] text-[#7A8599] truncate">{item.path}</div>
                      </div>
                      <div className="w-16 text-right shrink-0">
                        <div className="text-[11px] font-medium text-[#CBD5E1] tabular-nums">
                          {item.sizeLabel}
                        </div>
                        <div className="mt-1 h-1 bg-[#252A34] rounded-full overflow-hidden">
                          <div
                            className="h-full bg-[#F6821F]"
                            style={{ width: `${item.ratio}%` }}
                          />
                        </div>
                      </div>
                    </button>
                  );
                })
              )}
            </div>

            <div className="sm:col-span-5 bg-[#181B22] p-3 flex flex-col justify-between text-[11px]">
              {activeFile ? (
                <>
                  <div className="space-y-2">
                    <div className="font-semibold text-[#E6EAF0] truncate">{activeFile.name}</div>
                    <div className="text-[10px] text-[#8A94A6] font-mono bg-[#12151A] border border-[#252A34] rounded p-2 space-y-0.5">
                      <div className="truncate" title={activeFile.path}>
                        {activeFile.path}
                      </div>
                      <div className="text-[#CBD5E1] truncate">\{activeFile.name}</div>
                    </div>
                    <div className="flex justify-between text-[#8A94A6] pt-1">
                      <span>{t.summarySize}</span>
                      <span className="text-white font-semibold tabular-nums">
                        {activeFile.sizeLabel}
                      </span>
                    </div>
                    {activeFile.itemsCountRaw && (
                      <div className="flex justify-between text-[#8A94A6]">
                        <span>{t.itemsCountLabel}</span>
                        <span className="text-[#CBD5E1] tabular-nums">
                          {t.itemsSuffix(activeFile.itemsCountRaw)}
                        </span>
                      </div>
                    )}
                  </div>
                  <div className="pt-3 flex items-center gap-1.5">
                    <span className="flex-1 text-center py-1 rounded bg-[#D94E00] text-white font-medium text-[11px]">
                      {t.enterOpen}
                    </span>
                    <span className="px-2 py-1 rounded bg-[#232833] text-[#CBD5E1] text-[11px]">
                      {t.tabDrill}
                    </span>
                  </div>
                </>
              ) : (
                <div className="text-[#687385] my-auto text-center">{t.selectToPreview}</div>
              )}
            </div>
          </div>
        </div>
      )}

      {tab === 'apps' && (
        <div className="min-h-[296px] p-3.5 space-y-2.5 bg-[#15181F]">
          <div className="flex items-center justify-between text-xs">
            <span className="font-semibold text-white">Visual Studio Code · v1.99.2</span>
            <span className="text-[11px] text-[#F6821F] tabular-nums">{t.appExtraData}</span>
          </div>
          {[
            { tag: t.appTags.executable, val: DEMO_APP_PROFILES[0].executable, accent: false },
            { tag: t.appTags.uninstaller, val: DEMO_APP_PROFILES[0].uninstallCmd ?? '', accent: true },
            { tag: t.appTags.registry, val: DEMO_APP_PROFILES[0].registryKey ?? '', accent: false },
            {
              tag: t.appTags.residuals,
              val: 'C:\\Users\\Dev\\AppData\\Roaming\\Code (1.28 GB)',
              accent: true,
            },
          ].map((row) => (
            <div
              key={row.tag}
              className={`rounded border p-2 ${
                row.accent
                  ? 'border-[#F6821F]/35 bg-[#1D1A18]'
                  : 'border-[#252A34] bg-[#12151A]'
              }`}
            >
              <div className="flex items-center justify-between text-[11px]">
                <span
                  className={
                    row.accent ? 'text-[#F6821F] font-medium' : 'text-[#CBD5E1] font-medium'
                  }
                >
                  {row.tag}
                </span>
                {row.accent && <Trash2 className="w-3 h-3 text-[#F6821F]" />}
              </div>
              <p className="text-[10px] font-mono text-[#8A94A6] truncate mt-0.5">{row.val}</p>
            </div>
          ))}
        </div>
      )}

      {tab === 'storage' && (
        <div className="min-h-[296px] p-3 flex flex-col gap-2.5 bg-[#14171D]">
          <div className="flex items-center justify-between text-[11px] text-[#8A94A6]">
            <span className="font-mono text-[#CBD5E1]">C:\Users\PanChan</span>
            <span className="text-[#F6821F] font-semibold tabular-nums">{t.storageTotal}</span>
          </div>
          <div className="relative flex-1 min-h-[205px] rounded border border-[#252A34] overflow-hidden">
            {TREEMAP_BLOCKS.map((b) => (
              <div
                key={b.name}
                onMouseEnter={() => setHoveredBlock(`${b.name} · ${b.size} (${b.pct})`)}
                onMouseLeave={() => setHoveredBlock(null)}
                style={{
                  left: `${b.left}%`,
                  top: `${b.top}%`,
                  width: `${b.w}%`,
                  height: `${b.h}%`,
                  backgroundColor: b.tone,
                }}
                className="absolute p-2 border border-[#14171D] hover:brightness-125 transition-all cursor-pointer"
              >
                <div className="text-xs font-semibold text-white truncate">{b.name}</div>
                <div className="text-[10.5px] text-white/75 tabular-nums mt-0.5">
                  {b.size} · {b.pct}
                </div>
              </div>
            ))}
          </div>
          <div className="text-[10.5px] text-[#8A94A6] flex items-center justify-between">
            <span>{hoveredBlock ?? t.hoverBlockHint}</span>
            <span className="font-mono text-[#CBD5E1]">Squarified Treemap</span>
          </div>
        </div>
      )}

      {/* 底部快捷键栏 */}
      <div className="flex items-center justify-between px-3.5 h-8 border-t border-[#252A34] bg-[#101318] text-[10.5px] text-[#7A8599]">
        <div className="flex items-center gap-3 font-mono">
          <span>{t.footerShortcuts[0]}</span>
          <span>{t.footerShortcuts[1]}</span>
          <span>{t.footerShortcuts[2]}</span>
        </div>
        <span className="flex items-center gap-1.5 text-emerald-400">
          <span className="w-1.5 h-1.5 rounded-full bg-emerald-400" />
          {t.ipcReady}
        </span>
      </div>
    </div>
  );
}
