import { useEffect, useRef } from 'react';

const SECONDS = 360;
const PX_PER_SEC = 150;
const COLS = SECONDS * PX_PER_SEC; // detailed waveform columns for a 6-min track

/** Synthetic 3-band waveform data (u8 per band per column), like ANA-01 output. */
function makeWave(): Uint8Array {
  const data = new Uint8Array(COLS * 3);
  for (let i = 0; i < COLS; i++) {
    const beat = (i % 75) < 12 ? 1 : 0.35; // kick every ~0.5 s
    data[i * 3] = Math.floor(255 * beat * (0.6 + 0.4 * Math.sin(i / 900)));
    data[i * 3 + 1] = Math.floor(160 * (0.5 + 0.5 * Math.sin(i / 37)));
    data[i * 3 + 2] = Math.floor(110 * (0.5 + 0.5 * Math.cos(i / 11)));
  }
  return data;
}

const WAVE = makeWave();

export interface WaveHandle {
  draw: (offsetCols: number) => void;
}

/** Scrolling detailed waveform drawn with Canvas 2D (what the player/editor needs every frame). */
export function Waveform({ width, height, onReady }: { width: number; height: number; onReady: (h: WaveHandle) => void }) {
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = ref.current;
    if (canvas === null) {
      return;
    }
    const dpr = window.devicePixelRatio || 1;
    canvas.width = width * dpr;
    canvas.height = height * dpr;
    const ctx = canvas.getContext('2d', { alpha: false });
    if (ctx === null) {
      return;
    }
    ctx.scale(dpr, dpr);
    const mid = height / 2;
    const draw = (offset: number): void => {
      ctx.fillStyle = '#0b0d10';
      ctx.fillRect(0, 0, width, height);
      const bands: [number, string][] = [
        [0, '#3b82f6'],
        [1, '#f59e0b'],
        [2, '#f1f5f9'],
      ];
      for (const [band, color] of bands) {
        ctx.fillStyle = color;
        ctx.beginPath();
        for (let x = 0; x < width; x++) {
          const col = (offset + x) % COLS;
          const v = (WAVE[col * 3 + band] ?? 0) / 255;
          const h = v * mid * (band === 0 ? 1 : band === 1 ? 0.7 : 0.45);
          ctx.rect(x, mid - h, 1, h * 2);
        }
        ctx.fill();
      }
      ctx.fillStyle = '#ef4444';
      ctx.fillRect(width / 2, 0, 2, height);
    };
    draw(0);
    onReady({ draw });
  }, [width, height, onReady]);

  return <canvas ref={ref} role="img" aria-label="Waveform benchmark" style={{ width, height, display: 'block' }} />;
}
