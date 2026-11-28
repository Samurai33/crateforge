export interface FrameStats {
  frames: number;
  avgFps: number;
  p95FrameMs: number;
  p99FrameMs: number;
  droppedPct: number; // frames slower than 20 ms
}

export interface LatencyStats {
  samples: number;
  avgMs: number;
  p95Ms: number;
}

function percentile(sorted: number[], p: number): number {
  if (sorted.length === 0) {
    return 0;
  }
  const idx = Math.min(sorted.length - 1, Math.floor((p / 100) * sorted.length));
  return sorted[idx] ?? 0;
}

const round = (n: number): number => Math.round(n * 100) / 100;

/** Calls `step` once per animation frame for `durationMs`, collecting frame-to-frame deltas. */
export function measureFrames(durationMs: number, step: (frame: number) => void): Promise<FrameStats> {
  return new Promise((resolve) => {
    const deltas: number[] = [];
    let start = 0;
    let last = 0;
    let frame = 0;
    const tick = (now: number): void => {
      if (start === 0) {
        start = now;
        last = now;
      } else {
        deltas.push(now - last);
        last = now;
      }
      if (now - start >= durationMs) {
        const sorted = [...deltas].sort((a, b) => a - b);
        const total = deltas.reduce((s, d) => s + d, 0);
        resolve({
          frames: deltas.length,
          avgFps: round(deltas.length / (total / 1000)),
          p95FrameMs: round(percentile(sorted, 95)),
          p99FrameMs: round(percentile(sorted, 99)),
          droppedPct: round((deltas.filter((d) => d > 20).length / Math.max(1, deltas.length)) * 100),
        });
        return;
      }
      step(frame++);
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
}

/** Time from dispatching a key event to the next painted frame (render + layout + paint). */
export async function measureKeyLatency(target: HTMLElement, key: string, samples: number): Promise<LatencyStats> {
  const results: number[] = [];
  for (let i = 0; i < samples; i++) {
    const t0 = performance.now();
    target.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
    await new Promise<void>((r) => {
      requestAnimationFrame(() => {
        // second rAF ≈ after the frame containing the update has been produced
        requestAnimationFrame(() => r());
      });
    });
    results.push(performance.now() - t0);
  }
  const sorted = [...results].sort((a, b) => a - b);
  return {
    samples,
    avgMs: round(results.reduce((s, d) => s + d, 0) / samples),
    p95Ms: round(percentile(sorted, 95)),
  };
}

export function nextFrame(): Promise<void> {
  return new Promise((r) => {
    requestAnimationFrame(() => r());
  });
}

export function sleep(ms: number): Promise<void> {
  return new Promise((r) => {
    setTimeout(r, ms);
  });
}
