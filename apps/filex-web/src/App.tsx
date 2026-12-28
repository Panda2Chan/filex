import { useEffect, useMemo, useState } from 'react';
import {
  ArrowRight,
  Check,
  Copy,
  Download,
  Flame,
  Github,
  Globe,
  HardDrive,
  Keyboard,
  Layers,
  ShieldCheck,
  Terminal,
  Zap,
} from 'lucide-react';
import { AppWorkbenchSection } from './components/AppWorkbenchSection';
import { LiveDemoConsole } from './components/LiveDemoConsole';
import { AUTHOR_URL, REPO_URL } from './data/releases';
import { useLatestRelease } from './hooks/useLatestRelease';
import { detectInitialLocale, saveLocalePreference, type Locale } from './i18n/locale';
import { MESSAGES } from './i18n/messages';

export function App() {
  const [locale, setLocale] = useState<Locale>(() => detectInitialLocale());
  const [syntaxIdx, setSyntaxIdx] = useState(0);
  const [copiedCmd, setCopiedCmd] = useState<string | null>(null);
  const { tag: releaseTag, releaseUrl, windowsAssets, macosAssets } = useLatestRelease();

  const t = MESSAGES[locale];

  useEffect(() => {
    document.documentElement.lang = t.meta.htmlLang;
    document.title = t.meta.title;
    const descEl = document.querySelector('meta[name="description"]');
    if (descEl) {
      descEl.setAttribute('content', t.meta.description);
    }
  }, [t]);

  const toggleLocale = () => {
    const next: Locale = locale === 'zh' ? 'en' : 'zh';
    setLocale(next);
    saveLocalePreference(next);
  };

  const detectedOs = useMemo<'mac' | 'win'>(() => {
    if (typeof navigator === 'undefined') return 'win';
    return /mac/i.test(navigator.platform || navigator.userAgent) ? 'mac' : 'win';
  }, []);

  const primaryDownload = detectedOs === 'mac' ? macosAssets[0] : windowsAssets[0];
  const winSetupSize = windowsAssets[0]?.size ?? '4.63 MB';
  const macDmgSize = macosAssets[0]?.size ?? '5.07 MB';

  const metrics = useMemo(
    () => [
      { value: winSetupSize, label: t.metrics.winInstallerLabel },
      { value: '156 µs', label: t.metrics.searchLatencyLabel },
      { value: macDmgSize, label: t.metrics.macDmgLabel },
      { value: '37 / 37', label: t.metrics.rustTestsLabel },
    ],
    [winSetupSize, macDmgSize, t.metrics],
  );

  const comparisonRows = useMemo(
    () => t.architecture.rows(winSetupSize),
    [t.architecture, winSetupSize],
  );

  const copyCommand = (cmd: string) => {
    void navigator.clipboard?.writeText(cmd);
    setCopiedCmd(cmd);
    window.setTimeout(() => setCopiedCmd(null), 1600);
  };

  return (
    <div className="min-h-screen bg-white text-[#101418]">
      {/* 顶部单行导航栏（Cloudflare 纯白 1px 细线吸顶结构） */}
      <header className="sticky top-0 z-40 h-16 bg-white/95 backdrop-blur border-b border-[#E4E7EC]">
        <div className="max-w-7xl mx-auto h-full px-6 flex items-center justify-between gap-4 sm:gap-6">
          <a href="#" className="flex items-center gap-2.5 shrink-0">
            <img src="/filex-mark.svg" alt="FileX" className="w-7 h-7" />
            <span className="font-semibold text-[17px] tracking-tight text-[#101418]">FileX</span>
            <span className="hidden sm:inline-block text-[11px] font-mono px-1.5 py-0.5 rounded bg-[#FFF6ED] text-[#C2410C] border border-[#FED7AA]">
              {releaseTag}
            </span>
          </a>

          <nav className="hidden md:flex items-center gap-7 text-sm text-[#525D6D]">
            <a href="#capabilities" className="hover:text-[#101418] transition-colors">
              {t.nav.capabilities}
            </a>
            <a href="#apps" className="hover:text-[#101418] transition-colors">
              {t.nav.apps}
            </a>
            <a href="#architecture" className="hover:text-[#101418] transition-colors">
              {t.nav.architecture}
            </a>
            <a href="#download" className="hover:text-[#101418] transition-colors">
              {t.nav.download}
            </a>
          </nav>

          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={toggleLocale}
              title={t.nav.switchTitle}
              aria-label={t.nav.switchTitle}
              className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-md text-xs font-medium text-[#525D6D] hover:text-[#101418] border border-[#E4E7EC] hover:border-[#94A3B8] transition-colors whitespace-nowrap cursor-pointer"
            >
              <Globe className="w-3.5 h-3.5" />
              {t.nav.switchToLabel}
            </button>
            <a
              href={REPO_URL}
              target="_blank"
              rel="noreferrer"
              className="hidden sm:inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md text-sm font-medium text-[#101418] border border-[#E4E7EC] hover:border-[#94A3B8] transition-colors whitespace-nowrap"
            >
              <Github className="w-4 h-4" />
              {t.nav.github}
            </a>
            <a
              href="#download"
              className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-md text-sm font-medium bg-[#D94E00] text-white hover:bg-[#B84100] transition-colors whitespace-nowrap"
            >
              <Download className="w-4 h-4" />
              {t.nav.downloadCta(releaseTag)}
            </a>
          </div>
        </div>
      </header>

      <main>
        {/* Section 1: 非对称左右分栏 Hero（纯白坐标网格 + 右侧活体交互试玩控制台） */}
        <section className="cf-grid-bg border-b border-[#E4E7EC]">
          <div className="max-w-7xl mx-auto px-6 pt-14 pb-16 lg:pt-20 lg:pb-20">
            <div className="grid grid-cols-1 lg:grid-cols-12 gap-10 lg:gap-12 items-center">
              {/* 左侧价值主张（严格控制 4 元素，首屏完整可见） */}
              <div className="lg:col-span-5 space-y-6">
                <a
                  href={releaseUrl}
                  target="_blank"
                  rel="noreferrer"
                  className="inline-flex items-center gap-2 px-2.5 py-1 rounded bg-[#FFF6ED] border border-[#FED7AA] text-xs font-medium text-[#C2410C] hover:border-[#F6821F] transition-colors"
                >
                  <span className="w-1.5 h-1.5 rounded-full bg-[#F6821F]" />
                  {t.hero.badge(releaseTag)}
                  <ArrowRight className="w-3.5 h-3.5" />
                </a>

                <h1 className="text-[30px] sm:text-4xl lg:text-[40px] xl:text-[44px] font-semibold tracking-tight text-[#101418] leading-[1.16]">
                  <span className={locale === 'zh' ? 'whitespace-nowrap' : ''}>
                    {t.hero.headlineLine1}
                  </span>
                  <br />
                  <span className="text-[#D94E00]">{t.hero.headlineLine2}</span>
                </h1>

                <p className="text-base lg:text-[17px] text-[#525D6D] leading-relaxed max-w-[46ch]">
                  {t.hero.subcopy(winSetupSize)}
                </p>

                <div className="space-y-3 pt-1">
                  <div className="flex flex-wrap items-center gap-3">
                    <a
                      href={primaryDownload.url}
                      className="inline-flex items-center gap-2 px-5 py-2.5 rounded-md bg-[#D94E00] text-white text-sm font-medium hover:bg-[#B84100] active:translate-y-[1px] transition-all whitespace-nowrap"
                    >
                      <Download className="w-4 h-4" />
                      {t.hero.downloadPrimary(detectedOs, primaryDownload.size)}
                    </a>
                    <a
                      href={REPO_URL}
                      target="_blank"
                      rel="noreferrer"
                      className="inline-flex items-center gap-2 px-4 py-2.5 rounded-md bg-white border border-[#D0D7DE] text-[#101418] text-sm font-medium hover:border-[#101418] transition-colors whitespace-nowrap"
                    >
                      <Github className="w-4 h-4" />
                      {t.hero.viewSource}
                    </a>
                  </div>
                  <p className="text-xs text-[#64748B]">
                    {t.hero.osSupportPrefix}{' '}
                    <a href="#download" className="text-[#D94E00] hover:underline font-medium">
                      {t.hero.viewAllDownloads}
                    </a>
                  </p>
                </div>
              </div>

              {/* 右侧真实可交互 FileX 控制台 */}
              <div className="lg:col-span-7">
                <LiveDemoConsole t={t.demo} />
              </div>
            </div>
          </div>
        </section>

        {/* Section 2: 实测硬核指标条（Cloudflare 招牌 1px 细线横带） */}
        <section className="border-b border-[#E4E7EC] bg-[#FAFBFD]">
          <div className="max-w-7xl mx-auto px-6">
            <div className="grid grid-cols-2 lg:grid-cols-4 divide-y lg:divide-y-0 lg:divide-x divide-[#E4E7EC]">
              {metrics.map((m) => (
                <div key={m.label} className="py-7 lg:px-6 first:lg:pl-0">
                  <div className="text-2xl lg:text-3xl font-semibold tracking-tight text-[#101418] tabular-nums">
                    {m.value}
                  </div>
                  <div className="mt-1 text-xs lg:text-sm text-[#525D6D]">{m.label}</div>
                </div>
              ))}
            </div>
          </div>
        </section>

        {/* Section 3: 非对称 7/5 + 5/7 Bento 工程能力网格 */}
        <section id="capabilities" className="max-w-7xl mx-auto px-6 py-20 lg:py-24">
          <div className="max-w-3xl">
            <h2 className="text-3xl md:text-4xl font-semibold tracking-tight text-[#101418]">
              {t.capabilities.title}
            </h2>
            <p className="mt-3 text-base text-[#525D6D] leading-relaxed">
              {t.capabilities.subtitle}
            </p>
          </div>

          <div className="mt-12 grid grid-cols-1 lg:grid-cols-12 gap-5">
            {/* Bento 1 (7 col): LZ4 快照 + NTFS MFT / FSEvents + 交互语法演示 */}
            <div className="lg:col-span-7 rounded-lg border border-[#E4E7EC] bg-[#FAFBFD] p-6 lg:p-7 flex flex-col justify-between">
              <div>
                <div className="inline-flex items-center gap-2 text-xs font-medium text-[#C2410C]">
                  <Zap className="w-4 h-4" />
                  {t.capabilities.bento1Tag}
                </div>
                <h3 className="mt-2.5 text-xl font-semibold text-[#101418]">
                  {t.capabilities.bento1Title}
                </h3>
                <p className="mt-2 text-sm text-[#525D6D] leading-relaxed max-w-[58ch]">
                  {t.capabilities.bento1BodyPre}
                  <code className="font-mono text-[#101418]">filex-service</code>
                  {t.capabilities.bento1BodyMid1}
                  <code className="font-mono text-[#101418]">$MFT</code>
                  {t.capabilities.bento1BodyMid2}
                  <code className="font-mono text-[#101418]">O(depth)</code>
                  {t.capabilities.bento1BodyPost}
                </p>
              </div>

              <div className="mt-6 rounded-md border border-[#E4E7EC] bg-white p-4 space-y-3">
                <div className="flex flex-wrap gap-1.5">
                  {t.capabilities.syntaxExamples.map((item, idx) => (
                    <button
                      key={item.expr}
                      type="button"
                      onClick={() => setSyntaxIdx(idx)}
                      className={`px-2.5 py-1 rounded text-xs font-mono border transition-colors cursor-pointer ${
                        syntaxIdx === idx
                          ? 'bg-[#FFF6ED] border-[#F6821F] text-[#C2410C] font-medium'
                          : 'bg-[#F8F9FB] border-[#E4E7EC] text-[#525D6D] hover:text-[#101418]'
                      }`}
                    >
                      {item.expr}
                    </button>
                  ))}
                </div>
                <div className="text-xs text-[#101418] bg-[#F8F9FB] border border-[#E4E7EC] rounded px-3 py-2 font-mono">
                  → {t.capabilities.syntaxExamples[syntaxIdx].result}
                </div>
              </div>
            </div>

            {/* Bento 2 (5 col, 深炭黑反差格): Frecency + 实时预览 */}
            <div className="lg:col-span-5 rounded-lg border border-[#1E242E] bg-[#111419] cf-dark-grid text-white p-6 lg:p-7 flex flex-col justify-between">
              <div>
                <div className="inline-flex items-center gap-2 text-xs font-medium text-[#F6821F]">
                  <Layers className="w-4 h-4" />
                  {t.capabilities.bento2Tag}
                </div>
                <h3 className="mt-2.5 text-xl font-semibold">{t.capabilities.bento2Title}</h3>
                <p className="mt-2 text-sm text-[#9AA4B2] leading-relaxed">
                  {t.capabilities.bento2Body}
                </p>
              </div>

              <div className="mt-6 rounded-md border border-[#262C36] bg-[#171B22] p-3.5 font-mono text-[11px] space-y-1.5">
                <div className="flex items-center justify-between text-[#8A94A6] pb-1.5 border-b border-[#262C36]">
                  <span>{t.capabilities.bento2PreviewHeader}</span>
                  <span className="text-[#F6821F]">0.4 ms</span>
                </div>
                <pre className="text-[#D4DCE8] leading-relaxed overflow-x-auto">
{`{
  "snapshot": "lz4-index.bin (<200ms)",
  "watcher": "usn-journal | fsevents",
  "frecency_boost": "+360"
}`}
                </pre>
              </div>
            </div>

            {/* Bento 3 (5 col): 全键盘流与多屏鼠标跟随 */}
            <div className="lg:col-span-5 rounded-lg border border-[#E4E7EC] bg-white p-6 lg:p-7 flex flex-col justify-between">
              <div>
                <div className="inline-flex items-center gap-2 text-xs font-medium text-[#C2410C]">
                  <Keyboard className="w-4 h-4" />
                  {t.capabilities.bento3Tag}
                </div>
                <h3 className="mt-2.5 text-xl font-semibold text-[#101418]">
                  {t.capabilities.bento3Title}
                </h3>
                <p className="mt-2 text-sm text-[#525D6D] leading-relaxed">
                  {t.capabilities.bento3Body}
                </p>
              </div>

              <div className="mt-6 grid grid-cols-2 gap-2 text-xs">
                {t.capabilities.shortcuts.map(([k, desc]) => (
                  <div
                    key={k}
                    className="rounded border border-[#E4E7EC] bg-[#FAFBFD] px-3 py-2 flex flex-col gap-1"
                  >
                    <kbd className="font-mono text-[11px] font-semibold text-[#101418]">{k}</kbd>
                    <span className="text-[11px] text-[#525D6D]">{desc}</span>
                  </div>
                ))}
              </div>
            </div>

            {/* Bento 4 (7 col): Treemap + 重型目录低内存汇总 + 空间杀手去重 */}
            <div className="lg:col-span-7 rounded-lg border border-[#E4E7EC] bg-[#FAFBFD] p-6 lg:p-7 flex flex-col justify-between">
              <div>
                <div className="inline-flex items-center gap-2 text-xs font-medium text-[#C2410C]">
                  <Flame className="w-4 h-4" />
                  {t.capabilities.bento4Tag}
                </div>
                <h3 className="mt-2.5 text-xl font-semibold text-[#101418]">
                  {t.capabilities.bento4Title}
                </h3>
                <p className="mt-2 text-sm text-[#525D6D] leading-relaxed max-w-[58ch]">
                  {t.capabilities.bento4BodyPre}
                  <code className="font-mono text-[#101418]">node_modules</code>
                  {t.capabilities.bento4BodyMid}
                  <code className="font-mono text-[#101418]">target</code>
                  {t.capabilities.bento4BodyPost}
                </p>
              </div>

              <div className="mt-6 grid grid-cols-1 sm:grid-cols-3 gap-2.5">
                {t.capabilities.bento4Cards.map((item) => (
                  <div
                    key={item.title}
                    className="rounded-md border border-[#E4E7EC] bg-white p-3.5"
                  >
                    <div className="text-xs font-semibold text-[#101418]">{item.title}</div>
                    <div className="mt-1 text-xs font-mono text-[#D94E00]">{item.stat}</div>
                    <div className="mt-1 text-[11px] text-[#525D6D]">{item.note}</div>
                  </div>
                ))}
              </div>
            </div>
          </div>
        </section>

        {/* Section 4: 交互式应用安装/卸载与残留清理工作台 */}
        <AppWorkbenchSection t={t.workbench} />

        {/* Section 5: 对比与免 UAC 服务部署说明 */}
        <section id="architecture" className="border-t border-[#E4E7EC] bg-white">
          <div className="max-w-7xl mx-auto px-6 py-20 lg:py-24 space-y-14">
            <div className="max-w-2xl">
              <h2 className="text-3xl md:text-4xl font-semibold tracking-tight text-[#101418]">
                {t.architecture.title}
              </h2>
              <p className="mt-3 text-base text-[#525D6D] leading-relaxed">
                {t.architecture.subtitle}
              </p>
            </div>

            <div className="overflow-x-auto rounded-lg border border-[#E4E7EC]">
              <table className="w-full text-left border-collapse text-sm">
                <thead>
                  <tr className="bg-[#FAFBFD] border-b border-[#E4E7EC] text-xs font-semibold text-[#525D6D]">
                    <th className="py-3.5 px-5 w-1/4">{t.architecture.colScenario}</th>
                    <th className="py-3.5 px-5 w-[38%] text-[#C2410C]">
                      {t.architecture.colFilex}
                    </th>
                    <th className="py-3.5 px-5 w-[37%]">{t.architecture.colLegacy}</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-[#E4E7EC]">
                  {comparisonRows.map((row) => (
                    <tr key={row.feature} className="hover:bg-[#FAFBFD]/70">
                      <td className="py-4 px-5 font-medium text-[#101418]">{row.feature}</td>
                      <td className="py-4 px-5 text-[#101418] font-medium">{row.filex}</td>
                      <td className="py-4 px-5 text-[#525D6D]">{row.legacy}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>

            {/* 两条实用命令行（Windows 免 UAC 服务 & macOS 首次启动） */}
            <div className="grid grid-cols-1 lg:grid-cols-2 gap-5">
              <div className="rounded-lg border border-[#E4E7EC] bg-[#111419] text-white p-5 space-y-3">
                <div className="flex items-center justify-between gap-2">
                  <span className="inline-flex items-center gap-2 text-xs font-medium text-[#F6821F]">
                    <ShieldCheck className="w-4 h-4 shrink-0" />
                    {t.architecture.winServiceTitle}
                  </span>
                  <button
                    type="button"
                    onClick={() => copyCommand('filex-service.exe install')}
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded text-xs bg-[#1E242E] text-[#E6EAF0] hover:bg-[#2A3240] cursor-pointer shrink-0"
                  >
                    {copiedCmd?.includes('filex-service') ? (
                      <>
                        <Check className="w-3.5 h-3.5 text-[#F6821F]" />
                        {t.architecture.copied}
                      </>
                    ) : (
                      <>
                        <Copy className="w-3.5 h-3.5" />
                        {t.architecture.copy}
                      </>
                    )}
                  </button>
                </div>
                <pre className="text-xs font-mono text-[#D4DCE8] bg-[#0B0D11] border border-[#242A34] rounded p-3 overflow-x-auto">
{`${t.architecture.winServiceComment1}
${t.architecture.winServiceComment2}
filex-service.exe install`}
                </pre>
                <p className="text-xs text-[#9AA4B2]">{t.architecture.winServiceDesc}</p>
              </div>

              <div className="rounded-lg border border-[#E4E7EC] bg-[#111419] text-white p-5 space-y-3">
                <div className="flex items-center justify-between gap-2">
                  <span className="inline-flex items-center gap-2 text-xs font-medium text-[#F6821F]">
                    <Terminal className="w-4 h-4 shrink-0" />
                    {t.architecture.macGatekeeperTitle}
                  </span>
                  <button
                    type="button"
                    onClick={() => copyCommand('xattr -cr /Applications/FileX.app')}
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded text-xs bg-[#1E242E] text-[#E6EAF0] hover:bg-[#2A3240] cursor-pointer shrink-0"
                  >
                    {copiedCmd?.includes('xattr') ? (
                      <>
                        <Check className="w-3.5 h-3.5 text-[#F6821F]" />
                        {t.architecture.copied}
                      </>
                    ) : (
                      <>
                        <Copy className="w-3.5 h-3.5" />
                        {t.architecture.copy}
                      </>
                    )}
                  </button>
                </div>
                <pre className="text-xs font-mono text-[#D4DCE8] bg-[#0B0D11] border border-[#242A34] rounded p-3 overflow-x-auto">
{`xattr -cr /Applications/FileX.app`}
                </pre>
                <p className="text-xs text-[#9AA4B2]">{t.architecture.macGatekeeperDesc}</p>
              </div>
            </div>
          </div>
        </section>

        {/* Section 6: 双平台真实下载中心 */}
        <section id="download" className="border-t border-[#E4E7EC] bg-[#FAFBFD]">
          <div className="max-w-7xl mx-auto px-6 py-20 lg:py-24">
            <div className="flex flex-wrap items-end justify-between gap-4">
              <div className="max-w-2xl">
                <h2 className="text-3xl md:text-4xl font-semibold tracking-tight text-[#101418]">
                  {t.download.title(releaseTag)}
                </h2>
                <p className="mt-2.5 text-base text-[#525D6D]">{t.download.subtitle}</p>
              </div>
              <a
                href={releaseUrl}
                target="_blank"
                rel="noreferrer"
                className="inline-flex items-center gap-1.5 text-sm font-medium text-[#D94E00] hover:text-[#B84100]"
              >
                {t.download.allReleases}
                <ArrowRight className="w-4 h-4" />
              </a>
            </div>

            <div className="mt-10 grid grid-cols-1 lg:grid-cols-2 gap-6">
              {/* Windows 下载块 */}
              <div className="rounded-lg border border-[#E4E7EC] bg-white p-6 space-y-4">
                <div className="flex items-center justify-between border-b border-[#E4E7EC] pb-4">
                  <div className="flex items-center gap-2.5">
                    <HardDrive className="w-5 h-5 text-[#D94E00]" />
                    <div>
                      <h3 className="text-base font-semibold text-[#101418]">Windows (x64)</h3>
                      <p className="text-xs text-[#525D6D]">{t.download.winSub}</p>
                    </div>
                  </div>
                  <span className="text-xs font-mono text-[#525D6D]">{releaseTag}</span>
                </div>

                <div className="space-y-2.5">
                  {windowsAssets.map((asset) => {
                    const meta = t.download.assets[asset.id];
                    return (
                      <a
                        key={asset.id}
                        href={asset.url}
                        className={`block rounded-md border p-3.5 transition-colors ${
                          asset.recommended
                            ? 'border-[#F6821F] bg-[#FFF6ED] hover:bg-[#FFEDD5]/70'
                            : 'border-[#E4E7EC] hover:border-[#94A3B8]'
                        }`}
                      >
                        <div className="flex items-center justify-between gap-2">
                          <div className="flex items-center gap-2 min-w-0">
                            <Download
                              className={`w-4 h-4 shrink-0 ${
                                asset.recommended ? 'text-[#D94E00]' : 'text-[#525D6D]'
                              }`}
                            />
                            <span className="text-sm font-semibold text-[#101418] truncate">
                              {meta.label}
                            </span>
                            {asset.recommended && (
                              <span className="text-[10px] px-1.5 py-0.5 rounded bg-[#D94E00] text-white font-medium shrink-0">
                                {t.download.recommended}
                              </span>
                            )}
                          </div>
                          <span className="text-xs font-mono font-semibold text-[#101418] tabular-nums shrink-0">
                            {asset.size}
                          </span>
                        </div>
                        <p className="mt-1 text-xs text-[#525D6D] pl-6">{meta.desc}</p>
                      </a>
                    );
                  })}
                </div>
              </div>

              {/* macOS 下载块 */}
              <div className="rounded-lg border border-[#E4E7EC] bg-white p-6 space-y-4">
                <div className="flex items-center justify-between border-b border-[#E4E7EC] pb-4">
                  <div className="flex items-center gap-2.5">
                    <Layers className="w-5 h-5 text-[#101418]" />
                    <div>
                      <h3 className="text-base font-semibold text-[#101418]">
                        macOS (Apple Silicon)
                      </h3>
                      <p className="text-xs text-[#525D6D]">{t.download.macSub}</p>
                    </div>
                  </div>
                  <span className="text-xs font-mono text-[#525D6D]">{releaseTag}</span>
                </div>

                <div className="space-y-2.5">
                  {macosAssets.map((asset) => {
                    const meta = t.download.assets[asset.id];
                    return (
                      <a
                        key={asset.id}
                        href={asset.url}
                        className={`block rounded-md border p-3.5 transition-colors ${
                          asset.recommended
                            ? 'border-[#101418] bg-[#F8F9FB] hover:bg-[#F1F5F9]'
                            : 'border-[#E4E7EC] hover:border-[#94A3B8]'
                        }`}
                      >
                        <div className="flex items-center justify-between gap-2">
                          <div className="flex items-center gap-2 min-w-0">
                            <Download className="w-4 h-4 shrink-0 text-[#101418]" />
                            <span className="text-sm font-semibold text-[#101418] truncate">
                              {meta.label}
                            </span>
                            {asset.recommended && (
                              <span className="text-[10px] px-1.5 py-0.5 rounded bg-[#101418] text-white font-medium shrink-0">
                                {t.download.recommended}
                              </span>
                            )}
                          </div>
                          <span className="text-xs font-mono font-semibold text-[#101418] tabular-nums shrink-0">
                            {asset.size}
                          </span>
                        </div>
                        <p className="mt-1 text-xs text-[#525D6D] pl-6">{meta.desc}</p>
                      </a>
                    );
                  })}
                </div>
              </div>
            </div>
          </div>
        </section>
      </main>

      {/* 极简 Cloudflare 风格页脚 */}
      <footer className="border-t border-[#E4E7EC] bg-white">
        <div className="max-w-7xl mx-auto px-6 py-10 flex flex-col sm:flex-row items-start sm:items-center justify-between gap-4 text-xs text-[#525D6D]">
          <div className="flex items-center gap-2.5">
            <img src="/filex-mark.svg" alt="FileX" className="w-5 h-5" />
            <span className="font-semibold text-[#101418]">FileX</span>
            <span>{t.footer.tagline}</span>
          </div>
          <div className="flex items-center gap-5">
            <a href={REPO_URL} target="_blank" rel="noreferrer" className="hover:text-[#101418]">
              {t.footer.githubRepo}
            </a>
            <a href={releaseUrl} target="_blank" rel="noreferrer" className="hover:text-[#101418]">
              {t.footer.releases}
            </a>
            <a
              href={`${REPO_URL}/issues`}
              target="_blank"
              rel="noreferrer"
              className="hover:text-[#101418]"
            >
              {t.footer.issues}
            </a>
            <a href={AUTHOR_URL} target="_blank" rel="noreferrer" className="hover:text-[#101418]">
              Panda2Chan
            </a>
          </div>
        </div>
      </footer>
    </div>
  );
}
