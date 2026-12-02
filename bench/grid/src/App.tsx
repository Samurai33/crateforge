import { useCallback, useEffect, useRef, useState } from 'react';
import type { TrackRow_Serialize as TrackRow } from '../../../src/bindings';
import { Grid } from '../../../src/components/grid/Grid';
import { type FrameStats, measureFrames, nextFrame, round, sleep } from './bench';
import { COLUMNS } from './columns';
import { useBenchWindow } from './data';

const LABEL = 'Tracks';
const LOADING = 'Loading';

/** Dev overrides (`?rows=1000&steady=2000`); CI uses the defaults. */
const params = new URLSearchParams(window.location.search);
const num = (name: string, fallback: number): number => {
  const n = Number(params.get(name));
  return Number.isFinite(n) && n > 0 ? n : fallback;
};
const ROWS = num('rows', 100_000);
const STEADY_MS = num('steady', 5000);
const FLING_MS = num('fling', 3000);
const KEYS_MS = num('keys', 3000);
const WARMUP_MS = num('warmup', 1500);
const ROW_H = 24;
/** Steady scroll: a brisk trackpad swipe held constant, ~5 rows per frame at 60 Hz. */
const STEADY_PX_PER_S = 7200;
/** Fling: a scrollbar drag / fast wheel jumps this many rows every frame. */
const FLING_ROWS_PER_FRAME = 400;
/** Key repeat: PageDown every other frame (~30 Hz, the OS auto-repeat ceiling). */
const KEY_EVERY_FRAMES = 2;
const DOM_SAMPLE_EVERY = 5;

export interface BenchReport {
  fps: number;
  p95_ms: number;
  fling_fps: number;
  dom_nodes_max: number;
  fling_p95_ms: number;
  keyboard_fps: number;
  keyboard_p95_ms: number;
  steady: FrameStats;
  fling: FrameStats;
  keyboard: FrameStats;
  rows: number;
  dpr: number;
  viewport: string;
  user_agent: string;
  total_s: number;
  variants?: Record<string, { fps: number; p95_ms: number; fling_fps: number; keyboard_fps: number }>;
  repeats?: { fps: number; p95_ms: number; fling_fps: number }[];
}

interface TauriInternals {
  invoke: (cmd: string, args: Record<string, unknown>) => Promise<unknown>;
}
declare global {
  interface Window {
    __TAURI_INTERNALS__?: TauriInternals;
    __BENCH__?: unknown;
  }
}

/** Prints through the Tauri host (stdout) and exits it; in a plain browser, parks it on `window`. */
async function reportToHost(report: unknown): Promise<void> {
  window.__BENCH__ = report;
  const tauri = window.__TAURI_INTERNALS__;
  if (tauri !== undefined) {
    await tauri.invoke('bench_report', { json: JSON.stringify(report) });
  }
}

function gridElement(): HTMLElement {
  const el = document.querySelector<HTMLElement>('[role="grid"]');
  if (el === null) {
    throw new Error('grid element not found');
  }
  return el;
}

function keydown(target: HTMLElement, key: string): void {
  target.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
}

async function runScenarios(): Promise<BenchReport> {
  const t0 = performance.now();
  const grid = gridElement();
  let domMax = 0;
  const sampleDom = (frame: number): void => {
    if (frame % DOM_SAMPLE_EVERY === 0) {
      domMax = Math.max(domMax, grid.getElementsByTagName('*').length);
    }
  };
  const maxTop = (): number => Math.max(0, grid.scrollHeight - grid.clientHeight);

  // Warm-up: JIT, first pages, style caches. Not reported.
  const warmStart = performance.now();
  await measureFrames(WARMUP_MS, (_f, now) => {
    grid.scrollTop = ((now - warmStart) / 1000) * STEADY_PX_PER_S;
  });
  grid.scrollTop = 0;
  await sleep(300);
  await nextFrame();

  // 1. Steady scroll at constant speed.
  const steadyStart = performance.now();
  const steady = await measureFrames(STEADY_MS, (f, now) => {
    grid.scrollTop = ((now - steadyStart) / 1000) * STEADY_PX_PER_S;
    sampleDom(f);
  });

  // 2. Fling: huge jumps every frame, bouncing between the ends (windows load behind it).
  let dir = 1;
  grid.scrollTop = 0;
  await sleep(200);
  const fling = await measureFrames(FLING_MS, (f) => {
    const next = grid.scrollTop + dir * FLING_ROWS_PER_FRAME * ROW_H;
    if (next >= maxTop() || next <= 0) {
      dir = -dir;
    }
    grid.scrollTop = Math.max(0, Math.min(maxTop(), next));
    sampleDom(f);
  });

  // 3. Keyboard: PageDown run from the top (focus follows, selection updates on every press).
  grid.scrollTop = 0;
  grid.focus();
  keydown(grid, 'Home');
  await sleep(300);
  const keyboard = await measureFrames(KEYS_MS, (f) => {
    if (f % KEY_EVERY_FRAMES === 0) {
      keydown(grid, 'PageDown');
    }
    sampleDom(f);
  });

  return {
    fps: steady.fps,
    p95_ms: steady.p95_ms,
    fling_fps: fling.fps,
    dom_nodes_max: domMax,
    fling_p95_ms: fling.p95_ms,
    keyboard_fps: keyboard.fps,
    keyboard_p95_ms: keyboard.p95_ms,
    steady,
    fling,
    keyboard,
    rows: ROWS,
    dpr: window.devicePixelRatio,
    viewport: `${window.innerWidth}x${window.innerHeight}`,
    user_agent: navigator.userAgent,
    total_s: round((performance.now() - t0) / 1000),
  };
}

/** Each variant runs the scenarios this many times; every metric is the median (CI VMs are noisy). */
const REPEATS = num('repeats', 3);

function median(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.floor(sorted.length / 2)] ?? 0;
}

/** Per-metric median of repeated runs; DOM nodes = the max seen. */
function medianReport(runs: BenchReport[]): BenchReport {
  const first = runs[0];
  if (first === undefined) {
    throw new Error('no runs');
  }
  const m = (pick: (r: BenchReport) => number): number => median(runs.map(pick));
  return {
    ...first,
    fps: m((r) => r.fps),
    p95_ms: m((r) => r.p95_ms),
    fling_fps: m((r) => r.fling_fps),
    fling_p95_ms: m((r) => r.fling_p95_ms),
    keyboard_fps: m((r) => r.keyboard_fps),
    keyboard_p95_ms: m((r) => r.keyboard_p95_ms),
    dom_nodes_max: Math.max(...runs.map((r) => r.dom_nodes_max)),
    repeats: runs.map((r) => ({ fps: r.fps, p95_ms: r.p95_ms, fling_fps: r.fling_fps })),
  };
}

/** Style variants measured in the same run (diagnostics); the bar applies to `base`. */
const VARIANTS = ['base', 'hints'] as const;
type Variant = (typeof VARIANTS)[number];

export function App() {
  const data = useBenchWindow();
  const [variant, setVariant] = useState<Variant>('base');
  const [selection, setSelection] = useState<ReadonlySet<number>>(new Set());
  const [result, setResult] = useState<string | null>(null);
  const started = useRef(false);

  const onSelectionChange = useCallback((next: Set<number>) => setSelection(next), []);

  useEffect(() => {
    if (started.current) {
      return;
    }
    started.current = true;
    const run = async (): Promise<void> => {
      let report: BenchReport | { error: string };
      try {
        // Wait for the first window so the run starts on real rows.
        for (let i = 0; i < 200 && data.getRow(0) === undefined; i++) {
          await sleep(25);
        }
        // Variants interleave (A B A B …) so VM noise hits them alike.
        const repeated: Record<Variant, BenchReport[]> = { base: [], hints: [] };
        for (let i = 0; i < REPEATS; i++) {
          for (const v of VARIANTS) {
            setVariant(v);
            await sleep(300);
            await nextFrame();
            repeated[v].push(await runScenarios());
          }
        }
        const runs: Partial<Record<Variant, BenchReport>> = {};
        for (const v of VARIANTS) {
          runs[v] = medianReport(repeated[v]);
        }
        const base = runs.base;
        if (base === undefined) {
          throw new Error('base variant missing');
        }
        report = {
          ...base,
          variants: Object.fromEntries(
            Object.entries(runs).map(([k, r]) => [
              k,
              { fps: r.fps, p95_ms: r.p95_ms, fling_fps: r.fling_fps, keyboard_fps: r.keyboard_fps },
            ]),
          ),
        };
      } catch (e) {
        report = { error: String(e) };
      }
      setResult(JSON.stringify(report, null, 2));
      await reportToHost(report);
    };
    window.addEventListener('error', (e) => {
      void reportToHost({ error: `window error: ${e.message}` });
    });
    void run();
  }, [data]);

  return (
    <div className="flex h-full flex-col" data-variant={variant}>
      <div className="min-h-0 flex-1">
        <Grid<TrackRow>
          label={LABEL}
          rowCount={ROWS}
          columns={COLUMNS}
          getRow={data.getRow}
          onRangeChange={data.onRangeChange}
          selection={selection}
          onSelectionChange={onSelectionChange}
          loadingLabel={LOADING}
          rowHeight={ROW_H}
        />
      </div>
      {result !== null && <pre className="max-h-48 overflow-auto border-border border-t p-2">{result}</pre>}
    </div>
  );
}
