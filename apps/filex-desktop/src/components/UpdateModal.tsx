import { CheckCircle2, Download, RefreshCw, ShieldCheck, Sparkles, X } from 'lucide-react';
import { formatBytes } from '../lib/format';
import type { UpdateInfo, UpdateProgressPayload } from '../types';

interface UpdateModalProps {
  currentVersion: string;
  updateInfo: UpdateInfo | null;
  checking: boolean;
  installing: boolean;
  progress: UpdateProgressPayload | null;
  error: string | null;
  onClose: () => void;
  onRecheck: () => Promise<void>;
  onInstall: () => Promise<void>;
}

export function UpdateModal({
  currentVersion,
  updateInfo,
  checking,
  installing,
  progress,
  error,
  onClose,
  onRecheck,
  onInstall,
}: UpdateModalProps) {
  const hasUpdate = Boolean(updateInfo?.available && updateInfo.latest_version);
  const pct = progress?.percent ?? 0;

  return (
    <div
      className="fixed inset-0 z-50 bg-black/55 flex items-center justify-center p-4"
      onClick={() => {
        if (!installing) onClose();
      }}
    >
      <div
        className="w-full max-w-[460px] rounded-lg bg-[#181B20] border border-[#2D333E] shadow-2xl overflow-hidden flex flex-col"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between px-4 py-3 border-b border-[#272B33] bg-[#14161A]">
          <div className="flex items-center gap-2">
            <Sparkles className="w-4 h-4 text-[#38BDF8]" />
            <h3 className="text-sm font-semibold text-[#E6EAF0]">检查与更新 FileX</h3>
          </div>
          {!installing && (
            <button
              type="button"
              onClick={onClose}
              className="p-1 rounded text-[#7A8599] hover:text-[#E6EAF0] hover:bg-[#242830] cursor-pointer"
            >
              <X className="w-4 h-4" />
            </button>
          )}
        </div>

        <div className="p-4 space-y-3.5 text-xs">
          <div className="flex items-center justify-between px-3 py-2.5 rounded bg-[#14161A] border border-[#272B33]">
            <span className="text-[#8A94A6]">当前运行版本</span>
            <span className="font-mono font-semibold text-[#E6EAF0]">
              v{updateInfo?.current_version ?? currentVersion}
            </span>
          </div>

          {checking ? (
            <div className="py-6 flex flex-col items-center justify-center gap-2 text-[#94A3B8]">
              <RefreshCw className="w-5 h-5 text-[#38BDF8] animate-spin" />
              <span>正在连接 GitHub Releases 检查最新版本...</span>
            </div>
          ) : error ? (
            <div className="rounded border border-[#F59E0B]/40 bg-[#F59E0B]/10 p-3 text-[#FCD34D] leading-relaxed">
              {error}
            </div>
          ) : hasUpdate && updateInfo ? (
            <div className="space-y-3">
              <div className="rounded border border-[#38BDF8]/40 bg-[#13202D] p-3 flex items-center justify-between">
                <div>
                  <div className="text-xs font-semibold text-[#E6EAF0]">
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
                <div className="rounded bg-[#121418] border border-[#272B33] p-3 max-h-40 overflow-y-auto">
                  <div className="text-[11px] text-[#8A94A6] mb-1.5">更新内容</div>
                  <pre className="text-[11px] text-[#CBD5E1] whitespace-pre-wrap font-sans leading-relaxed">
                    {updateInfo.notes}
                  </pre>
                </div>
              )}

              {installing && (
                <div className="space-y-1.5 pt-1">
                  <div className="flex items-center justify-between text-[11px] text-[#B6C0D0] tabular-nums">
                    <span>
                      {progress?.stage === 'installing'
                        ? '正在验签并写入更新包...'
                        : progress?.stage === 'restarting'
                          ? '安装完成，正在自动重启 FileX...'
                          : `正在下载更新包${progress?.total ? ` (${formatBytes(progress.downloaded)} / ${formatBytes(progress.total)})` : ''}`}
                    </span>
                    <span className="font-mono text-[#38BDF8]">{pct}%</span>
                  </div>
                  <div className="h-1.5 w-full rounded-full bg-[#242830] overflow-hidden">
                    <div
                      className="h-full bg-[#38BDF8] transition-all duration-150"
                      style={{ width: `${Math.max(4, pct)}%` }}
                    />
                  </div>
                </div>
              )}
            </div>
          ) : (
            <div className="py-5 flex flex-col items-center justify-center gap-2 text-center">
              <CheckCircle2 className="w-6 h-6 text-emerald-400" />
              <div className="text-sm font-medium text-[#E6EAF0]">当前已是最新版本</div>
              <p className="text-[11px] text-[#7A8599]">
                FileX 会在启动后静默检查新版本，发现新版本时自动提醒一键升级
              </p>
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 px-4 py-3 border-t border-[#272B33] bg-[#14161A]">
          {!installing && (
            <button
              type="button"
              onClick={() => void onRecheck()}
              disabled={checking}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded text-xs text-[#B6C0D0] bg-[#1B1E24] border border-[#272B33] hover:text-[#E6EAF0] disabled:opacity-40 cursor-pointer"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${checking ? 'animate-spin' : ''}`} />
              重新检查
            </button>
          )}
          {hasUpdate ? (
            <button
              type="button"
              disabled={installing || checking}
              onClick={() => void onInstall()}
              className="flex items-center gap-1.5 px-3.5 py-1.5 rounded text-xs font-medium bg-[#38BDF8] text-[#0E1319] hover:bg-[#56C8FA] disabled:opacity-50 cursor-pointer"
            >
              <Download className="w-3.5 h-3.5" />
              {installing ? '正在更新...' : '一键更新并重启'}
            </button>
          ) : (
            <button
              type="button"
              onClick={onClose}
              className="px-3.5 py-1.5 rounded text-xs font-medium bg-[#21252D] text-[#E6EAF0] border border-[#2D323C] hover:border-[#38BDF8]/50 cursor-pointer"
            >
              关闭
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
