import { useState } from 'react';
import {
  Check,
  Copy,
  Database,
  FolderOpen,
  KeyRound,
  Play,
  Shield,
  Terminal,
  Trash2,
} from 'lucide-react';
import { DEMO_APP_PROFILES } from '../data/releases';
import type { SiteMessages } from '../i18n/messages';

interface AppWorkbenchSectionProps {
  t: SiteMessages['workbench'];
}

export function AppWorkbenchSection({ t }: AppWorkbenchSectionProps) {
  const [activeId, setActiveId] = useState(DEMO_APP_PROFILES[0].id);
  const [copiedText, setCopiedText] = useState<string | null>(null);

  const active =
    DEMO_APP_PROFILES.find((item) => item.id === activeId) ?? DEMO_APP_PROFILES[0];

  const handleCopy = (text: string) => {
    void navigator.clipboard?.writeText(text);
    setCopiedText(text);
    window.setTimeout(() => setCopiedText(null), 1600);
  };

  const displayPlatform = (platform: (typeof DEMO_APP_PROFILES)[number]['platform']) =>
    platform === 'portable' ? t.platformPortable : platform;

  return (
    <section id="apps" className="border-t border-[#E4E7EC] bg-[#F8F9FB]">
      <div className="max-w-7xl mx-auto px-6 py-20 lg:py-24">
        <div className="max-w-2xl">
          <h2 className="text-3xl md:text-4xl font-semibold tracking-tight text-[#101418]">
            {t.title}
          </h2>
          <p className="mt-3 text-base text-[#525D6D] leading-relaxed">
            {t.subtitlePre}
            <code className="text-[#101418] font-mono text-sm">.lnk</code>
            {t.subtitlePost}
          </p>
        </div>

        <div className="mt-10 grid grid-cols-1 lg:grid-cols-12 gap-6">
          {/* 左侧应用选择器 */}
          <div className="lg:col-span-4 flex flex-col gap-2">
            {DEMO_APP_PROFILES.map((app) => {
              const selected = app.id === active.id;
              return (
                <button
                  key={app.id}
                  type="button"
                  onClick={() => setActiveId(app.id)}
                  className={`text-left p-4 rounded-lg border transition-colors cursor-pointer ${
                    selected
                      ? 'bg-white border-[#F6821F] shadow-[0_6px_20px_-10px_rgba(246,130,31,0.35)]'
                      : 'bg-white/70 border-[#E4E7EC] hover:border-[#CBD5E1]'
                  }`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-semibold text-[#101418] text-sm">
                      {t.appNames[app.id] ?? app.id}
                    </span>
                    <span className="text-xs font-mono text-[#525D6D] tabular-nums">
                      {app.totalSize}
                    </span>
                  </div>
                  <div className="mt-1.5 flex items-center gap-2 text-xs text-[#525D6D]">
                    <span className="px-1.5 py-0.5 rounded bg-[#F1F3F5] text-[#101418] text-[11px] font-medium">
                      {displayPlatform(app.platform)}
                    </span>
                    <span className="truncate">{t.appPublishers[app.id]}</span>
                  </div>
                </button>
              );
            })}
          </div>

          {/* 右侧工作台详情 */}
          <div className="lg:col-span-8 rounded-lg border border-[#E4E7EC] bg-white overflow-hidden">
            <div className="px-6 py-4 border-b border-[#E4E7EC] flex flex-wrap items-center justify-between gap-3">
              <div>
                <div className="flex items-center gap-2">
                  <h3 className="text-base font-semibold text-[#101418]">
                    {t.appNames[active.id] ?? active.id}
                  </h3>
                  <span className="text-xs font-mono text-[#525D6D]">v{active.version}</span>
                </div>
                <p className="text-xs text-[#525D6D] mt-0.5 tabular-nums">
                  {t.appPublishers[active.id]} · {t.installDate} {active.installDate} ·{' '}
                  {t.coreSize} {active.totalSize}
                </p>
              </div>
              <div className="flex items-center gap-2 text-xs">
                <span className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-[#101418] text-white font-medium">
                  <Play className="w-3.5 h-3.5" />
                  {t.launch}
                </span>
                <span className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md border border-[#E4E7EC] text-[#101418] font-medium">
                  <Shield className="w-3.5 h-3.5 text-[#D94E00]" />
                  {t.runAsAdmin}
                </span>
              </div>
            </div>

            <div className="p-6 space-y-4">
              <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                <div className="rounded-md border border-[#E4E7EC] p-3.5 bg-[#FAFBFD]">
                  <div className="flex items-center gap-1.5 text-xs font-medium text-[#101418]">
                    <Play className="w-3.5 h-3.5 text-[#D94E00]" />
                    {t.mainExecutable}
                  </div>
                  <p className="mt-1.5 text-xs font-mono text-[#525D6D] break-all">
                    {active.executable}
                  </p>
                </div>

                <div className="rounded-md border border-[#E4E7EC] p-3.5 bg-[#FAFBFD]">
                  <div className="flex items-center gap-1.5 text-xs font-medium text-[#101418]">
                    <FolderOpen className="w-3.5 h-3.5 text-[#525D6D]" />
                    {t.installDir}
                  </div>
                  <p className="mt-1.5 text-xs font-mono text-[#525D6D] break-all">
                    {active.installDir}
                  </p>
                </div>
              </div>

              {active.registryKey && (
                <div className="rounded-md border border-[#E4E7EC] px-3.5 py-2.5 flex items-center justify-between gap-3">
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5 text-xs font-medium text-[#101418]">
                      <KeyRound className="w-3.5 h-3.5 text-[#525D6D]" />
                      {t.registryKey}
                    </div>
                    <p className="mt-1 text-xs font-mono text-[#525D6D] truncate">
                      {active.registryKey}
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={() => handleCopy(active.registryKey!)}
                    className="shrink-0 inline-flex items-center gap-1 px-2.5 py-1 rounded text-xs border border-[#E4E7EC] text-[#101418] hover:border-[#F6821F] cursor-pointer"
                  >
                    {copiedText === active.registryKey ? (
                      <>
                        <Check className="w-3 h-3 text-[#D94E00]" />
                        {t.copied}
                      </>
                    ) : (
                      <>
                        <Copy className="w-3 h-3" />
                        {t.copy}
                      </>
                    )}
                  </button>
                </div>
              )}

              {active.uninstallCmd && (
                <div className="rounded-md border border-[#FED7AA] bg-[#FFF6ED] p-3.5 space-y-2">
                  <div className="flex items-center justify-between gap-2">
                    <span className="flex items-center gap-1.5 text-xs font-semibold text-[#C2410C]">
                      <Trash2 className="w-3.5 h-3.5" />
                      {t.uninstallEntry}
                    </span>
                    {active.quietUninstallCmd && (
                      <span className="inline-flex items-center gap-1 text-[11px] font-mono text-[#C2410C]">
                        <Terminal className="w-3 h-3" />
                        {t.quietUninstall}
                      </span>
                    )}
                  </div>
                  <p className="text-xs font-mono text-[#7C2D12] break-all">
                    {active.uninstallCmd}
                  </p>
                </div>
              )}

              <div className="space-y-2 pt-1">
                <div className="text-xs font-semibold text-[#101418]">{t.residualsHeader}</div>
                {active.residuals.map((res) => (
                  <div
                    key={res.path}
                    className="rounded-md border border-[#E4E7EC] px-3.5 py-2.5 flex items-center justify-between gap-3"
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5 text-xs font-medium text-[#101418]">
                        <Database className="w-3.5 h-3.5 text-[#525D6D]" />
                        {t.residualLabels[res.labelKey] ?? res.labelKey}
                      </div>
                      <p className="text-xs font-mono text-[#525D6D] truncate mt-0.5">{res.path}</p>
                    </div>
                    <span className="shrink-0 text-xs font-semibold text-[#D94E00] tabular-nums">
                      {res.size}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
