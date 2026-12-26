import { useEffect, useState } from 'react';
import {
  MACOS_ASSETS,
  RELEASE_TAG,
  RELEASE_URL,
  WINDOWS_ASSETS,
  type ReleaseAsset,
} from '../data/releases';

const LATEST_RELEASE_API = 'https://api.github.com/repos/Panda2Chan/filex/releases/latest';
const CACHE_KEY = 'filex_latest_release_v1';
const CACHE_TTL_MS = 5 * 60 * 1000;

interface GithubReleaseAsset {
  name: string;
  size: number;
  browser_download_url: string;
}

interface GithubReleasePayload {
  tag_name?: string;
  html_url?: string;
  assets?: GithubReleaseAsset[];
}

export interface LatestReleaseState {
  tag: string;
  releaseUrl: string;
  windowsAssets: ReleaseAsset[];
  macosAssets: ReleaseAsset[];
  liveSynced: boolean;
}

const FALLBACK_STATE: LatestReleaseState = {
  tag: RELEASE_TAG,
  releaseUrl: RELEASE_URL,
  windowsAssets: WINDOWS_ASSETS,
  macosAssets: MACOS_ASSETS,
  liveSynced: false,
};

function formatAssetSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '';
  const mb = bytes / (1024 * 1024);
  return `${mb.toFixed(2)} MB`;
}

function mergeAsset(
  template: ReleaseAsset,
  liveAssets: GithubReleaseAsset[],
  matcher: (name: string) => boolean,
): ReleaseAsset {
  const hit = liveAssets.find((a) => matcher(a.name) && Boolean(a.browser_download_url));
  if (!hit) return template;
  return {
    ...template,
    name: hit.name,
    url: hit.browser_download_url,
    size: formatAssetSize(hit.size) || template.size,
  };
}

function parseReleasePayload(payload: GithubReleasePayload): LatestReleaseState | null {
  const tag = payload.tag_name?.trim();
  const assets = payload.assets ?? [];
  if (!tag || assets.length === 0) return null;

  const windowsAssets: ReleaseAsset[] = [
    mergeAsset(WINDOWS_ASSETS[0], assets, (n) => /-setup\.exe$/i.test(n)),
    mergeAsset(WINDOWS_ASSETS[1], assets, (n) => /\.msi$/i.test(n)),
    mergeAsset(WINDOWS_ASSETS[2], assets, (n) => /cli-service-win64\.zip$/i.test(n)),
  ];

  const macosAssets: ReleaseAsset[] = [
    mergeAsset(MACOS_ASSETS[0], assets, (n) => /aarch64\.dmg$/i.test(n) || /\.dmg$/i.test(n)),
    mergeAsset(MACOS_ASSETS[1], assets, (n) => /cli-service-macos-arm64\.tar\.gz$/i.test(n)),
  ];

  return {
    tag,
    releaseUrl: payload.html_url || `https://github.com/Panda2Chan/filex/releases/tag/${tag}`,
    windowsAssets,
    macosAssets,
    liveSynced: true,
  };
}

export function useLatestRelease(): LatestReleaseState {
  const [state, setState] = useState<LatestReleaseState>(() => {
    if (typeof window === 'undefined') return FALLBACK_STATE;
    try {
      const raw = window.sessionStorage.getItem(CACHE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as { savedAt: number; data: LatestReleaseState };
        if (Date.now() - parsed.savedAt < CACHE_TTL_MS && parsed.data?.tag) {
          return parsed.data;
        }
      }
    } catch {
      // 忽略私密模式或损坏缓存，直接走远端拉取
    }
    return FALLBACK_STATE;
  });

  useEffect(() => {
    if (state.liveSynced) return;
    const controller = new AbortController();

    void fetch(LATEST_RELEASE_API, {
      headers: { Accept: 'application/vnd.github+json' },
      signal: controller.signal,
    })
      .then((res) => (res.ok ? (res.json() as Promise<GithubReleasePayload>) : null))
      .then((payload) => {
        if (!payload) return;
        const next = parseReleasePayload(payload);
        if (!next) return;
        setState(next);
        try {
          window.sessionStorage.setItem(
            CACHE_KEY,
            JSON.stringify({ savedAt: Date.now(), data: next }),
          );
        } catch {
          // 忽略 storage 写入受限
        }
      })
      .catch(() => {
        // 离线或限流时无感降级到内置最新兜底版本，保证下载按钮始终可用
      });

    return () => controller.abort();
  }, [state.liveSynced]);

  return state;
}
