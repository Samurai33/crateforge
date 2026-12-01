import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useRef } from 'react';
import { useUi } from '../../../app/store';
import { commands, events, type Overview } from '../../../bindings';

/** Overview waveform of a track (ANA-01): cached by Rust, computed by a background job on first use. */
export function useWaveform(trackId: number | null): Overview | null {
  const queryClient = useQueryClient();
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    void events.waveformReady
      .listen((e) => {
        void queryClient.invalidateQueries({ queryKey: ['waveform', e.payload.trackId] });
      })
      .then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [queryClient]);

  const query = useQuery({
    queryKey: ['waveform', trackId],
    queryFn: () => (trackId === null ? null : commands.waveformOverview(trackId)),
    enabled: trackId !== null,
    staleTime: Number.POSITIVE_INFINITY,
    retry: false,
  });
  return query.data ?? null;
}

const BANDS = ['--cf-wave-low', '--cf-wave-mid', '--cf-wave-high'] as const;

/**
 * Draws the 3-band overview with the played part at full strength. Purely decorative
 * (`aria-hidden`): the slider on top carries position, value text and keyboard control.
 */
export function Waveform({ overview, progress }: { overview: Overview; progress: number }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const theme = useUi((s) => s.theme);

  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext('2d');
    if (!canvas || !ctx) {
      return;
    }
    const dpr = window.devicePixelRatio || 1;
    const width = Math.max(1, Math.round(canvas.clientWidth * dpr));
    const height = Math.max(1, Math.round(canvas.clientHeight * dpr));
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    const style = getComputedStyle(canvas);
    const colors = BANDS.map((v) => style.getPropertyValue(v).trim());
    const mid = height / 2;
    const cols = overview.columns;
    const playedX = progress * width;
    ctx.clearRect(0, 0, width, height);
    for (let x = 0; x < width; x++) {
      const c = Math.min(cols - 1, Math.floor((x / width) * cols));
      ctx.globalAlpha = x <= playedX ? 1 : 0.45;
      // Low (widest) first, then mid and high on top, like the 3-band displays DJs know.
      for (let band = 0; band < 3; band++) {
        const peak = (overview.data[c * 6 + band * 2] ?? 0) / 255;
        const h = Math.max(dpr * 0.5, peak * mid);
        ctx.fillStyle = colors[band] ?? '';
        ctx.fillRect(x, mid - h, 1, h * 2);
      }
    }
    ctx.globalAlpha = 1;
    ctx.fillStyle = style.getPropertyValue('--cf-text').trim();
    ctx.fillRect(Math.round(playedX), 0, Math.max(1, Math.round(dpr)), height);
    // `theme` only triggers a redraw with the new token colors.
    void theme;
  }, [overview, progress, theme]);

  return (
    <div aria-hidden="true" className="absolute inset-0">
      <canvas ref={ref} className="h-full w-full" />
    </div>
  );
}
