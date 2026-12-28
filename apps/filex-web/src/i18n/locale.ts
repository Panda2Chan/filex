export type Locale = 'en' | 'zh';

const STORAGE_KEY = 'filex_web_locale_v1';

function normalizeLocale(raw: string | null | undefined): Locale | null {
  if (!raw) return null;
  const lower = raw.trim().toLowerCase();
  if (lower.startsWith('zh')) return 'zh';
  if (lower.startsWith('en')) return 'en';
  return null;
}

/**
 * 解析站点语言优先级：
 * 1. URL 查询参数 `?lang=zh` / `?lang=en`
 * 2. 用户手动切换后保存在 localStorage 的偏好
 * 3. 浏览器首选语言（`zh*` 自动进中文，其他语言一律默认英文）
 */
export function detectInitialLocale(): Locale {
  if (typeof window === 'undefined') return 'en';

  try {
    const params = new URLSearchParams(window.location.search);
    const queryLocale = normalizeLocale(params.get('lang'));
    if (queryLocale) return queryLocale;
  } catch {
    // 忽略异常 URL
  }

  try {
    const saved = normalizeLocale(window.localStorage.getItem(STORAGE_KEY));
    if (saved) return saved;
  } catch {
    // 忽略私密模式 storage 限制
  }

  const browserPrimary =
    (typeof navigator !== 'undefined' &&
      ((Array.isArray(navigator.languages) && navigator.languages[0]) || navigator.language)) ||
    '';

  return browserPrimary.trim().toLowerCase().startsWith('zh') ? 'zh' : 'en';
}

export function saveLocalePreference(locale: Locale): void {
  if (typeof window === 'undefined') return;
  try {
    window.localStorage.setItem(STORAGE_KEY, locale);
  } catch {
    // 忽略 storage 写入受限
  }
}
