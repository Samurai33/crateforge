import { convertFileSrc } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';

/**
 * URL of a cached album-art thumbnail. Served only by our `cfart` protocol, which accepts nothing
 * but `<sha256>.jpg` names from the art cache (SECURITY.md §2); `convertFileSrc` picks the
 * platform form (`cfart://localhost/…`, or `http://cfart.localhost/…` on Windows).
 */
export function artUrl(sha: string): string {
  return convertFileSrc(`${sha}.jpg`, 'cfart');
}

/**
 * The thumbnail URL once it has loaded, `null` before that or if the cache file is gone — so
 * callers never render a broken image.
 */
export function useArtUrl(sha: string | null | undefined): string | null {
  const [loaded, setLoaded] = useState<string | null>(null);
  useEffect(() => {
    // Never show the previous track's cover while the next one loads.
    setLoaded(null);
    if (!sha) {
      return;
    }
    const url = artUrl(sha);
    const img = new Image();
    let live = true;
    img.onload = () => live && setLoaded(url);
    img.onerror = () => live && setLoaded(null);
    img.src = url;
    return () => {
      live = false;
    };
  }, [sha]);
  return loaded;
}
