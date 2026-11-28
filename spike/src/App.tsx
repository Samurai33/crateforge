import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { type FrameStats, type LatencyStats, measureFrames, measureKeyLatency, nextFrame, sleep } from './bench';
import { makeRows } from './data';
import { RacTable } from './RacTable';
import { TanstackTable } from './TanstackTable';
import { type WaveHandle, Waveform } from './Waveform';

type Variant = 'rac' | 'tanstack' | 'waveform';

interface VariantResult {
  variant: Variant;
  mountMs: number;
  scroll?: FrameStats;
  scrollFast?: FrameStats;
  keyLatency?: LatencyStats;
  frames?: FrameStats;
  renderedRows?: number;
}

export interface BenchReport {
  userAgent: string;
  rows: number;
  dpr: number;
  viewport: string;
  results: VariantResult[];
  totalMs: number;
}

declare global {
  interface Window {
    __BENCH__?: BenchReport;
    __TAURI_INTERNALS__?: { invoke: (cmd: string, args: unknown) => Promise<unknown> };
  }
}

const ROW_COUNT = Number(new URLSearchParams(location.search).get('rows') ?? 100_000);
const TABLE_H = 640;
const SCROLL_MS = 4000;

function scroller(): HTMLElement {
  const el = document.querySelector<HTMLElement>('[data-bench-scroller]');
  if (el === null) {
    throw new Error('scroller not found');
  }
  return el;
}

async function reportToHost(report: BenchReport, done: boolean): Promise<void> {
  if (done) {
    window.__BENCH__ = report;
  }
  const tauri = window.__TAURI_INTERNALS__;
  if (tauri !== undefined) {
    try {
      await tauri.invoke('bench_report', { json: JSON.stringify(report), done });
    } catch (e) {
      diag(`ipc-error ${String(e)}`);
    }
  }
}

/** Out-of-band diagnostics for the Tauri host (works even when IPC is denied). */
function diag(msg: string): void {
  if (window.__TAURI_INTERNALS__ === undefined && !navigator.userAgent.includes('AppleWebKit')) {
    return;
  }
  const a = document.createElement('a');
  a.href = `https://cf-diag.invalid/${encodeURIComponent(msg.slice(0, 300))}`;
  a.click();
}
window.addEventListener('error', (e) => {
  diag(`error ${e.message}`);
});
window.addEventListener('unhandledrejection', (e) => {
  diag(`rejection ${String(e.reason)}`);
});
diag(`boot tauri=${String(window.__TAURI_INTERNALS__ !== undefined)}`);

export function App() {
  const rows = useMemo(() => makeRows(ROW_COUNT), []);
  const [variant, setVariant] = useState<Variant | null>(null);
  const [report, setReport] = useState<BenchReport | null>(null);
  const mountedAt = useRef(0);
  const waveRef = useRef<WaveHandle | null>(null);
  const onWaveReady = useCallback((h: WaveHandle) => {
    waveRef.current = h;
  }, []);

  useEffect(() => {
    let cancelled = false;
    const run = async (): Promise<void> => {
      const t0 = performance.now();
      const results: VariantResult[] = [];
      const snapshot = (): BenchReport => ({
        userAgent: navigator.userAgent,
        rows: ROW_COUNT,
        dpr: window.devicePixelRatio,
        viewport: `${window.innerWidth}x${window.innerHeight}`,
        results: [...results],
        totalMs: Math.round(performance.now() - t0),
      });
      // cheapest/most important first; RAC last because it can take minutes at 100k rows
      for (const v of ['tanstack', 'waveform', 'rac'] as const) {
        mountedAt.current = performance.now();
        setVariant(v);
        await nextFrame();
        await nextFrame();
        const mountMs = Math.round(performance.now() - mountedAt.current);
        await sleep(300);
        if (cancelled) {
          return;
        }
        if (v === 'waveform') {
          let offset = 0;
          const frames = await measureFrames(SCROLL_MS, () => {
            offset += 5; // 150 px/s at 30 px/frame-ish playback scroll
            waveRef.current?.draw(offset);
          });
          results.push({ variant: v, mountMs, frames });
          await reportToHost(snapshot(), false);
          continue;
        }
        const el = scroller();
        // steady scroll ≈ wheel scrolling (12 rows / frame)
        const scroll = await measureFrames(SCROLL_MS, () => {
          el.scrollTop += 24 * 12;
        });
        // fast fling (jumps 400 rows / frame) — worst case for virtualization
        const scrollFast = await measureFrames(2000, (f) => {
          el.scrollTop = ((f * 400 * 24) % (ROW_COUNT * 24)) | 0;
        });
        el.scrollTop = 0;
        await sleep(200);
        // keyboard navigation latency (APG grid ArrowDown)
        const focusTarget =
          v === 'rac' ? el.querySelector<HTMLElement>('[role="row"][data-key], [role="row"]:not(:first-child)') : el;
        (focusTarget ?? el).focus();
        await nextFrame();
        const keyLatency = await measureKeyLatency(document.activeElement as HTMLElement, 'ArrowDown', 60);
        const renderedRows = el.querySelectorAll('[role="row"]').length;
        results.push({ variant: v, mountMs, scroll, scrollFast, keyLatency, renderedRows });
        await reportToHost(snapshot(), false);
      }
      const rep = snapshot();
      setVariant(null);
      setReport(rep);
      await reportToHost(rep, true);
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <main>
      <h1>CrateForge T000 — webview perf spike ({ROW_COUNT.toLocaleString()} rows)</h1>
      {variant === 'rac' && <RacTable rows={rows} height={TABLE_H} />}
      {variant === 'tanstack' && <TanstackTable rows={rows} height={TABLE_H} />}
      {variant === 'waveform' && <Waveform width={1200} height={140} onReady={onWaveReady} />}
      {variant !== null && <p aria-live="polite">Running: {variant}…</p>}
      {report !== null && <pre id="bench-result">{JSON.stringify(report, null, 2)}</pre>}
    </main>
  );
}
