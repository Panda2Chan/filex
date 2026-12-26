import { useMemo, useState } from 'react';
import {
  ArrowRight,
  Check,
  Copy,
  Download,
  Flame,
  Github,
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

const SYNTAX_EXAMPLES = [
  {
    expr: 'type:dir size:>100mb',
    result: '仅匹配目录 · 聚合总大小 > 100 MB · 零遍历直出',
  },
  {
    expr: 'ext:exe,msi path:downloads',
    result: '筛选安装包 · 路径含 downloads · Frecency 优先置顶',
  },
  {
    expr: '256gb to mb',
    result: '内置扩展引擎即时输出 = 262144 MB · 回车复制',
  },
];

export function App() {
  const [syntaxIdx, setSyntaxIdx] = useState(0);
  const [copiedCmd, setCopiedCmd] = useState<string | null>(null);
  const { tag: releaseTag, releaseUrl, windowsAssets, macosAssets } = useLatestRelease();

  const detectedOs = useMemo<'mac' | 'win'>(() => {
    if (typeof navigator === 'undefined') return 'win';
    return /mac/i.test(navigator.platform || navigator.userAgent) ? 'mac' : 'win';
  }, []);

  const primaryDownload = detectedOs === 'mac' ? macosAssets[0] : windowsAssets[0];
  const winSetupSize = windowsAssets[0]?.size ?? '4.54 MB';
  const macDmgSize = macosAssets[0]?.size ?? '4.93 MB';

  const metrics = useMemo(
    () => [
      { value: winSetupSize, label: 'Windows 安装器（含内置后台服务）' },
      { value: '156 µs', label: '万级内存索引实测检索耗时' },
      { value: macDmgSize, label: 'macOS Apple Silicon DMG' },
      { value: '32 / 32', label: '跨平台 Rust 核心单元测试' },
    ],
    [winSetupSize, macDmgSize],
  );

  const comparisonRows = useMemo(
    () => [
      {
        feature: '悬浮命令面板 & 现代暗色 UI',
        filex: '原生全键盘悬浮窗 + 多屏鼠标跟随',
        legacy: '传统 Win32 表格，需额外叠装启动器',
      },
      {
        feature: '文件夹实时汇总体积 & Treemap',
        filex: '内存目录树 O(depth) 增量更新 + 交互树图',
        legacy: '需再切去 WizTree / SpaceSniffer 扫盘',
      },
      {
        feature: '应用主 exe / 卸载程序 / 残留清理',
        filex: '注册表 + .lnk + MSIX 聚合，安全移至回收站',
        legacy: '需再切去控制面板或第三方卸载软件',
      },
      {
        feature: '安装包体积与自动更新',
        filex: `Rust + Tauri 2.0，${winSetupSize} 含内置后台服务与 Ed25519 一键更新`,
        legacy: 'Electron 类效率工具动辄 80~150 MB',
      },
      {
        feature: '首开建索与彻底无痕卸载',
        filex: '首秒先搜高频目录、后台逐盘静默扩盘；卸载自动清服务与配置，零残留',
        legacy: '首次打开卡全盘扫盘，或卸载后残留系统服务、缓存库与目录垃圾',
      },
    ],
    [winSetupSize],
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
        <div className="max-w-7xl mx-auto h-full px-6 flex items-center justify-between gap-6">
          <a href="#" className="flex items-center gap-2.5 shrink-0">
            <img src="/filex-mark.svg" alt="FileX" className="w-7 h-7" />
            <span className="font-semibold text-[17px] tracking-tight text-[#101418]">FileX</span>
            <span className="hidden sm:inline-block text-[11px] font-mono px-1.5 py-0.5 rounded bg-[#FFF6ED] text-[#C2410C] border border-[#FED7AA]">
              {releaseTag}
            </span>
          </a>

          <nav className="hidden md:flex items-center gap-7 text-sm text-[#525D6D]">
            <a href="#capabilities" className="hover:text-[#101418] transition-colors">
              核心能力
            </a>
            <a href="#apps" className="hover:text-[#101418] transition-colors">
              应用解剖
            </a>
            <a href="#architecture" className="hover:text-[#101418] transition-colors">
              架构对比
            </a>
            <a href="#download" className="hover:text-[#101418] transition-colors">
              下载安装
            </a>
          </nav>

          <div className="flex items-center gap-2.5 shrink-0">
            <a
              href={REPO_URL}
              target="_blank"
              rel="noreferrer"
              className="hidden sm:inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md text-sm font-medium text-[#101418] border border-[#E4E7EC] hover:border-[#94A3B8] transition-colors whitespace-nowrap"
            >
              <Github className="w-4 h-4" />
              GitHub
            </a>
            <a
              href="#download"
              className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-md text-sm font-medium bg-[#D94E00] text-white hover:bg-[#B84100] transition-colors whitespace-nowrap"
            >
              <Download className="w-4 h-4" />
              下载 {releaseTag}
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
                  {releaseTag} 开源发布 · Windows / macOS
                  <ArrowRight className="w-3.5 h-3.5" />
                </a>

                <h1 className="text-[30px] sm:text-4xl lg:text-[42px] xl:text-[44px] font-semibold tracking-tight text-[#101418] leading-[1.16]">
                  <span className="whitespace-nowrap">找文件、扒软件、看磁盘</span>
                  <br />
                  <span className="text-[#D94E00]">一敲即现。</span>
                </h1>

                <p className="text-base lg:text-[17px] text-[#525D6D] leading-relaxed max-w-[46ch]">
                  基于 Rust 与 Tauri 2.0 打造的原生桌面检索工具。首秒可搜、后台静默全盘建索，将应用解剖清理、磁盘 Treemap 与内置免 UAC 服务融进 {winSetupSize} 安装包，卸载零残留。
                </p>

                <div className="space-y-3 pt-1">
                  <div className="flex flex-wrap items-center gap-3">
                    <a
                      href={primaryDownload.url}
                      className="inline-flex items-center gap-2 px-5 py-2.5 rounded-md bg-[#D94E00] text-white text-sm font-medium hover:bg-[#B84100] active:translate-y-[1px] transition-all whitespace-nowrap"
                    >
                      <Download className="w-4 h-4" />
                      下载 {detectedOs === 'mac' ? 'macOS 版' : 'Windows 版'} ({primaryDownload.size})
                    </a>
                    <a
                      href={REPO_URL}
                      target="_blank"
                      rel="noreferrer"
                      className="inline-flex items-center gap-2 px-4 py-2.5 rounded-md bg-white border border-[#D0D7DE] text-[#101418] text-sm font-medium hover:border-[#101418] transition-colors whitespace-nowrap"
                    >
                      <Github className="w-4 h-4" />
                      查看源码
                    </a>
                  </div>
                  <p className="text-xs text-[#64748B]">
                    支持 Windows 10/11 (x64) 与 macOS (Apple Silicon) ·{' '}
                    <a href="#download" className="text-[#D94E00] hover:underline font-medium">
                      查看全部安装包与 CLI 服务包 →
                    </a>
                  </p>
                </div>
              </div>

              {/* 右侧真实可交互 FileX 控制台 */}
              <div className="lg:col-span-7">
                <LiveDemoConsole />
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
              为毫秒级响应设计的四层 Rust 核心引擎
            </h2>
            <p className="mt-3 text-base text-[#525D6D] leading-relaxed">
              零 GC 紧凑内存目录树直接承接磁盘索引、体积聚合、增量监听与内容预览，把多个割裂的系统工具收拢为一次按键。
            </p>
          </div>

          <div className="mt-12 grid grid-cols-1 lg:grid-cols-12 gap-5">
            {/* Bento 1 (7 col): NTFS MFT + 交互语法演示 */}
            <div className="lg:col-span-7 rounded-lg border border-[#E4E7EC] bg-[#FAFBFD] p-6 lg:p-7 flex flex-col justify-between">
              <div>
                <div className="inline-flex items-center gap-2 text-xs font-medium text-[#C2410C]">
                  <Zap className="w-4 h-4" />
                  三阶段后台静默建索 + NTFS $MFT &amp; USN 直读
                </div>
                <h3 className="mt-2.5 text-xl font-semibold text-[#101418]">
                  首秒先搜常用目录，后台无感扩盘至全机磁盘
                </h3>
                <p className="mt-2 text-sm text-[#525D6D] leading-relaxed max-w-[58ch]">
                  首次打开 1 秒内立即可搜，随后后台按「数据盘优先、C 盘殿后」逐盘静默合并热更新；设置页一键启用内置{' '}
                  <code className="font-mono text-[#101418]">filex-service</code> 后直读 NTFS{' '}
                  <code className="font-mono text-[#101418]">$MFT</code> 与 USN 日志，文件变更沿父链{' '}
                  <code className="font-mono text-[#101418]">O(depth)</code> 实时刷新。
                </p>
              </div>

              <div className="mt-6 rounded-md border border-[#E4E7EC] bg-white p-4 space-y-3">
                <div className="flex flex-wrap gap-1.5">
                  {SYNTAX_EXAMPLES.map((item, idx) => (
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
                  → {SYNTAX_EXAMPLES[syntaxIdx].result}
                </div>
              </div>
            </div>

            {/* Bento 2 (5 col, 深炭黑反差格): Frecency + 实时预览 */}
            <div className="lg:col-span-5 rounded-lg border border-[#1E242E] bg-[#111419] cf-dark-grid text-white p-6 lg:p-7 flex flex-col justify-between">
              <div>
                <div className="inline-flex items-center gap-2 text-xs font-medium text-[#F6821F]">
                  <Layers className="w-4 h-4" />
                  Frecency 智能习惯 + 安全内容预览
                </div>
                <h3 className="mt-2.5 text-xl font-semibold">
                  越用越懂你，不用打开就能看清内容
                </h3>
                <p className="mt-2 text-sm text-[#9AA4B2] leading-relaxed">
                  本地持久化频次与时间衰减权重，高频应用与文件自动置顶；右侧直接预览 6 MB 内高清图片与 16 KB 安全截断代码/JSON。
                </p>
              </div>

              <div className="mt-6 rounded-md border border-[#262C36] bg-[#171B22] p-3.5 font-mono text-[11px] space-y-1.5">
                <div className="flex items-center justify-between text-[#8A94A6] pb-1.5 border-b border-[#262C36]">
                  <span>config.json · 自动格式化预览</span>
                  <span className="text-[#F6821F]">0.4 ms</span>
                </div>
                <pre className="text-[#D4DCE8] leading-relaxed overflow-x-auto">
{`{
  "scanner": "ntfs-mft-direct",
  "watcher": "usn-journal",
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
                  纯键盘闭环 · 自定义热键录制 · 单例防多开
                </div>
                <h3 className="mt-2.5 text-xl font-semibold text-[#101418]">
                  手不离键盘，大屏副屏指哪弹哪
                </h3>
                <p className="mt-2 text-sm text-[#525D6D] leading-relaxed">
                  内置统一设置中心，支持预设直选与自定义快捷键录制并持久化保存；多屏混合 DPI 光标跟随、全局单例防重复多开，后台隐藏 Dock 与任务栏。
                </p>
              </div>

              <div className="mt-6 grid grid-cols-2 gap-2 text-xs">
                {[
                  ['Alt + Space', '全局唤起 / 隐藏'],
                  ['↑ / ↓', '贯通应用与文件'],
                  ['Enter', '直接启动 / 打开'],
                  ['Tab', '解剖软件 / 钻取目录'],
                ].map(([k, desc]) => (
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

            {/* Bento 4 (7 col): Treemap + 空间杀手去重 */}
            <div className="lg:col-span-7 rounded-lg border border-[#E4E7EC] bg-[#FAFBFD] p-6 lg:p-7 flex flex-col justify-between">
              <div>
                <div className="inline-flex items-center gap-2 text-xs font-medium text-[#C2410C]">
                  <Flame className="w-4 h-4" />
                  Squarified Treemap + 两阶段 SHA-256 去重
                </div>
                <h3 className="mt-2.5 text-xl font-semibold text-[#101418]">
                  一眼揪出缓存黑洞与重复大文件
                </h3>
                <p className="mt-2 text-sm text-[#525D6D] leading-relaxed max-w-[58ch]">
                  自动标记 <code className="font-mono text-[#101418]">node_modules</code>、
                  <code className="font-mono text-[#101418]">target</code>、应用缓存并去重嵌套计费；重复大文件先按大小分桶与首尾 8 KB 采样，再做流式 SHA-256 零误报核验。
                </p>
              </div>

              <div className="mt-6 grid grid-cols-1 sm:grid-cols-3 gap-2.5">
                {[
                  { title: '缓存黑洞快筛', stat: '依赖 / 构建 / 日志', note: '支持钻取与进回收站' },
                  { title: 'SHA-256 精确去重', stat: '≥1 / 10 / 50 MB', note: '按冗余空间降序排列' },
                  { title: '原生安全回收站', stat: '二次确认防护', note: '硬拦截根目录误删' },
                ].map((item) => (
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
        <AppWorkbenchSection />

        {/* Section 5: 对比与免 UAC 服务部署说明 */}
        <section id="architecture" className="border-t border-[#E4E7EC] bg-white">
          <div className="max-w-7xl mx-auto px-6 py-20 lg:py-24 space-y-14">
            <div className="max-w-2xl">
              <h2 className="text-3xl md:text-4xl font-semibold tracking-tight text-[#101418]">
                为什么值得用它替代 4 个分散小工具
              </h2>
              <p className="mt-3 text-base text-[#525D6D] leading-relaxed">
                在保持原生级轻量和极速的前提下，把高频桌面文件流整合进统一架构。
              </p>
            </div>

            <div className="overflow-x-auto rounded-lg border border-[#E4E7EC]">
              <table className="w-full text-left border-collapse text-sm">
                <thead>
                  <tr className="bg-[#FAFBFD] border-b border-[#E4E7EC] text-xs font-semibold text-[#525D6D]">
                    <th className="py-3.5 px-5 w-1/4">高频场景</th>
                    <th className="py-3.5 px-5 w-[38%] text-[#C2410C]">FileX（一体化 Rust + Tauri）</th>
                    <th className="py-3.5 px-5 w-[37%]">传统分散方案</th>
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
                    <ShieldCheck className="w-4 h-4" />
                    Windows 内置极速全盘服务（设置页一键启用 · 卸载零残留）
                  </span>
                  <button
                    type="button"
                    onClick={() => copyCommand('filex-service.exe install')}
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded text-xs bg-[#1E242E] text-[#E6EAF0] hover:bg-[#2A3240] cursor-pointer"
                  >
                    {copiedCmd?.includes('filex-service') ? (
                      <Check className="w-3.5 h-3.5 text-[#F6821F]" />
                    ) : (
                      <Copy className="w-3.5 h-3.5" />
                    )}
                    复制
                  </button>
                </div>
                <pre className="text-xs font-mono text-[#D4DCE8] bg-[#0B0D11] border border-[#242A34] rounded p-3 overflow-x-auto">
{`# 推荐：打开 FileX 设置 → 索引与后台 → 一键启用极速服务 (仅 1 次 UAC)
# 命令行独立部署（自动发现全部本地磁盘并立即启动）：
filex-service.exe install`}
                </pre>
                <p className="text-xs text-[#9AA4B2]">
                  自动发现全部本地盘符并以 LocalSystem 权限静默托管 Named Pipe 索引服务，之后普通权限启动 FileX 永不弹 UAC；纯内存零落盘，卸载 FileX 时自动停止并彻底清除服务与全部配置缓存。
                </p>
              </div>

              <div className="rounded-lg border border-[#E4E7EC] bg-[#111419] text-white p-5 space-y-3">
                <div className="flex items-center justify-between gap-2">
                  <span className="inline-flex items-center gap-2 text-xs font-medium text-[#F6821F]">
                    <Terminal className="w-4 h-4" />
                    macOS 开源未公证版本首次打开指引
                  </span>
                  <button
                    type="button"
                    onClick={() => copyCommand('xattr -cr /Applications/FileX.app')}
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded text-xs bg-[#1E242E] text-[#E6EAF0] hover:bg-[#2A3240] cursor-pointer"
                  >
                    {copiedCmd?.includes('xattr') ? (
                      <Check className="w-3.5 h-3.5 text-[#F6821F]" />
                    ) : (
                      <Copy className="w-3.5 h-3.5" />
                    )}
                    复制
                  </button>
                </div>
                <pre className="text-xs font-mono text-[#D4DCE8] bg-[#0B0D11] border border-[#242A34] rounded p-3 overflow-x-auto">
{`xattr -cr /Applications/FileX.app`}
                </pre>
                <p className="text-xs text-[#9AA4B2]">
                  将 DMG 中的 FileX.app 拖入 Applications 后，如系统提示“已损坏”或“无法验证开发者”，在终端执行此行移除下载隔离属性（或在 系统设置 → 隐私与安全性 点击“仍要打开”）即可。
                </p>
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
                  下载 FileX {releaseTag}
                </h2>
                <p className="mt-2.5 text-base text-[#525D6D]">
                  页面自动同步 GitHub Releases 最新版本直链，所有安装包均由官方 Runner 公开构建，MIT 协议免费开源。
                </p>
              </div>
              <a
                href={releaseUrl}
                target="_blank"
                rel="noreferrer"
                className="inline-flex items-center gap-1.5 text-sm font-medium text-[#D94E00] hover:text-[#B84100]"
              >
                前往 GitHub Releases 查看全部版本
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
                      <p className="text-xs text-[#525D6D]">支持 Windows 10 / 11 · 原生 NTFS $MFT 与 USN 引擎</p>
                    </div>
                  </div>
                  <span className="text-xs font-mono text-[#525D6D]">{releaseTag}</span>
                </div>

                <div className="space-y-2.5">
                  {windowsAssets.map((asset) => (
                    <a
                      key={asset.name}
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
                            {asset.label}
                          </span>
                          {asset.recommended && (
                            <span className="text-[10px] px-1.5 py-0.5 rounded bg-[#D94E00] text-white font-medium shrink-0">
                              推荐
                            </span>
                          )}
                        </div>
                        <span className="text-xs font-mono font-semibold text-[#101418] tabular-nums shrink-0">
                          {asset.size}
                        </span>
                      </div>
                      <p className="mt-1 text-xs text-[#525D6D] pl-6">{asset.desc}</p>
                    </a>
                  ))}
                </div>
              </div>

              {/* macOS 下载块 */}
              <div className="rounded-lg border border-[#E4E7EC] bg-white p-6 space-y-4">
                <div className="flex items-center justify-between border-b border-[#E4E7EC] pb-4">
                  <div className="flex items-center gap-2.5">
                    <Layers className="w-5 h-5 text-[#101418]" />
                    <div>
                      <h3 className="text-base font-semibold text-[#101418]">macOS (Apple Silicon)</h3>
                      <p className="text-xs text-[#525D6D]">支持 M1 / M2 / M3 / M4 · 后台无 Dock 纯色菜单栏</p>
                    </div>
                  </div>
                  <span className="text-xs font-mono text-[#525D6D]">{releaseTag}</span>
                </div>

                <div className="space-y-2.5">
                  {macosAssets.map((asset) => (
                    <a
                      key={asset.name}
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
                            {asset.label}
                          </span>
                          {asset.recommended && (
                            <span className="text-[10px] px-1.5 py-0.5 rounded bg-[#101418] text-white font-medium shrink-0">
                              推荐
                            </span>
                          )}
                        </div>
                        <span className="text-xs font-mono font-semibold text-[#101418] tabular-nums shrink-0">
                          {asset.size}
                        </span>
                      </div>
                      <p className="mt-1 text-xs text-[#525D6D] pl-6">{asset.desc}</p>
                    </a>
                  ))}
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
            <span>· MIT Open Source · Built with Rust &amp; Tauri 2.0</span>
          </div>
          <div className="flex items-center gap-5">
            <a href={REPO_URL} target="_blank" rel="noreferrer" className="hover:text-[#101418]">
              GitHub 仓库
            </a>
            <a href={releaseUrl} target="_blank" rel="noreferrer" className="hover:text-[#101418]">
              Releases
            </a>
            <a
              href={`${REPO_URL}/issues`}
              target="_blank"
              rel="noreferrer"
              className="hover:text-[#101418]"
            >
              反馈问题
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
