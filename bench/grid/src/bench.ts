export interface FrameStats {
  frames: number;
  fps: number;
  p95_ms: number;
  p99_ms: number;
  dropped_pct: number;
}

function percentile(sorted: number[], p: number): number {
  if (sorted.length === 0) {
    return 0;
  }
  const idx = Math.min(sorted.length - 1, Math.floor((p / 100) * sorted.length));
  return sorted[idx] ?? 0;
}

export const round = (n: number): number => Math.round(n * 100) / 100;

/** Calls `step(frameIndex, nowMs)` once per animation frame for `durationMs`, collecting frame deltas. */
export function measureFrames(
  durationMs: number,
  step: (frame: number, now: number) => void,
): Promise<FrameStats> {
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
          fps: total > 0 ? round(deltas.length / (total / 1000)) : 0,
          p95_ms: round(percentile(sorted, 95)),
          p99_ms: round(percentile(sorted, 99)),
          dropped_pct: round((deltas.filter((d) => d > 20).length / Math.max(1, deltas.length)) * 100),
        });
        return;
      }
      step(frame++, now);
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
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
