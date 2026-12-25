import { useEffect, useRef, useState } from 'react';
import { Check, FolderPlus, RefreshCw, X } from 'lucide-react';
import { filexApi } from '../lib/bridge';
import type { SuggestedRoot } from '../types';

interface IndexScopeModalProps {
  currentRoots: string[];
  indexing: boolean;
  onClose: () => void;
  onApply: (roots: string[]) => Promise<void>;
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

export function IndexScopeModal({
  currentRoots,
  indexing,
  onClose,
  onApply,
}: IndexScopeModalProps) {
  const [selected, setSelected] = useState<string[]>(() => dedupCleanPaths(currentRoots));
  const [suggested, setSuggested] = useState<SuggestedRoot[]>([]);
  const [customPath, setCustomPath] = useState('');
  const userEditedRef = useRef(false);

  useEffect(() => {
    if (!userEditedRef.current) {
      setSelected(dedupCleanPaths(currentRoots));
    }
  }, [currentRoots]);

  useEffect(() => {
    void filexApi.getSuggestedRoots().then(setSuggested).catch(console.error);
  }, []);

  const isSelected = (path: string) => {
    const key = normalizeRootKey(path);
    return selected.some((p) => normalizeRootKey(p) === key);
  };

  const toggleRoot = (path: string) => {
    userEditedRef.current = true;
    const clean = cleanDisplayPath(path);
    const key = normalizeRootKey(clean);
    setSelected((prev) =>
      prev.some((p) => normalizeRootKey(p) === key)
        ? prev.filter((p) => normalizeRootKey(p) !== key)
        : [...prev, clean],
    );
  };

  const handleAddCustom = (e: React.FormEvent) => {
    e.preventDefault();
    const p = cleanDisplayPath(customPath);
    if (!p) return;
    userEditedRef.current = true;
    const key = normalizeRootKey(p);
    setSelected((prev) => (prev.some((x) => normalizeRootKey(x) === key) ? prev : [...prev, p]));
    setCustomPath('');
  };

  return (
    <div
      className="fixed inset-0 z-50 bg-black/55 flex items-center justify-center p-4"
      onClick={onClose}
    >
      <div
        className="w-full max-w-[520px] rounded-lg bg-[#181B20] border border-[#2D333E] shadow-2xl overflow-hidden flex flex-col max-h-[82vh]"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between px-4 py-3 border-b border-[#272B33] bg-[#14161A]">
          <div>
            <h3 className="text-sm font-semibold text-[#E6EAF0]">索引范围管理</h3>
            <p className="text-[11px] text-[#8A94A6] mt-0.5">
              勾选需要被全局搜索与磁盘分析覆盖的目录（修改会自动持久化）
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="p-1 rounded text-[#7A8599] hover:text-[#E6EAF0] hover:bg-[#242830] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-4 overflow-y-auto">
          {/* 推荐常用目录一键勾选 */}
          {suggested.length > 0 && (
            <div className="space-y-2">
              <div className="text-[11px] font-medium text-[#8A94A6]">常用位置（一键勾选）</div>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-1.5">
                {suggested.map((item) => {
                  const checked = isSelected(item.path);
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

          {/* 手动添加自定义路径 */}
          <form onSubmit={handleAddCustom} className="space-y-1.5">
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
                placeholder="输入任意目录路径（如 /Users/你的用户名/Downloads 或 D:\）"
                className="flex-1 px-2.5 py-1.5 text-xs rounded bg-[#14161A] border border-[#272B33] text-[#E6EAF0] placeholder:text-[#5F697A] focus:outline-none focus:border-[#38BDF8]"
              />
              <button
                type="submit"
                className="flex items-center gap-1 px-3 py-1.5 rounded text-xs bg-[#21252D] text-[#E6EAF0] border border-[#2D323C] hover:border-[#38BDF8]/60 cursor-pointer"
              >
                <FolderPlus className="w-3.5 h-3.5 text-[#38BDF8]" />
                添加
              </button>
            </div>
          </form>

          {/* 已选目录列表 */}
          <div className="space-y-1.5">
            <div className="text-[11px] font-medium text-[#8A94A6]">
              当前已选目录 ({selected.length})
            </div>
            <div className="space-y-1 max-h-28 overflow-y-auto">
              {selected.map((p) => (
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
              ))}
            </div>
          </div>
        </div>

        <div className="flex items-center justify-end gap-2 px-4 py-3 border-t border-[#272B33] bg-[#14161A]">
          <button
            type="button"
            onClick={onClose}
            className="px-3 py-1.5 rounded text-xs text-[#B6C0D0] bg-[#1B1E24] border border-[#272B33] hover:text-[#E6EAF0] cursor-pointer"
          >
            取消
          </button>
          <button
            type="button"
            disabled={indexing || selected.length === 0}
            onClick={() => void onApply(selected)}
            className="flex items-center gap-1.5 px-3.5 py-1.5 rounded text-xs font-medium bg-[#38BDF8] text-[#0E1319] hover:bg-[#56C8FA] disabled:opacity-40 cursor-pointer"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${indexing ? 'animate-spin' : ''}`} />
            {indexing ? '正在扫描...' : '保存并立即重建索引'}
          </button>
        </div>
      </div>
    </div>
  );
}
