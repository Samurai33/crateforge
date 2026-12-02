import type { KeyNotation } from '../bindings';

/** Musical names by Camelot number, minor (A) then major (B). */
const MUSICAL: readonly (readonly [string, string])[] = [
  ['A♭m', 'B'],
  ['E♭m', 'F♯'],
  ['B♭m', 'D♭'],
  ['Fm', 'A♭'],
  ['Cm', 'E♭'],
  ['Gm', 'B♭'],
  ['Dm', 'F'],
  ['Am', 'C'],
  ['Em', 'G'],
  ['Bm', 'D'],
  ['F♯m', 'A'],
  ['D♭m', 'E'],
];

let notation: KeyNotation = 'camelot';

/** Sets the key notation shown everywhere (SYS-11); `true` when it changed. */
export function setKeyNotation(next: KeyNotation): boolean {
  const changed = next !== notation;
  notation = next;
  return changed;
}

/**
 * A stored Camelot key (`8A`, `12B`) in the chosen notation: Open Key (`1m`, `5d`) or musical
 * (`Am`, `E`). Anything that isn't a Camelot key is shown as stored.
 */
export function formatKey(camelot: string | null | undefined): string {
  if (!camelot) {
    return '';
  }
  const m = /^(1[0-2]|[1-9])([AB])$/i.exec(camelot.trim());
  if (!m || notation === 'camelot') {
    return camelot;
  }
  const n = Number(m[1]);
  const minor = m[2]?.toUpperCase() === 'A';
  if (notation === 'openKey') {
    return `${((n + 4) % 12) + 1}${minor ? 'm' : 'd'}`;
  }
  const names = MUSICAL[n - 1];
  return names ? names[minor ? 0 : 1] : camelot;
}

/** `8A` → `{ n: 8, minor: true }`; `null` for anything that isn't a Camelot key. */
function parseCamelot(key: string | null | undefined): { n: number; minor: boolean } | null {
  const m = key ? /^(1[0-2]|[1-9])([AB])$/i.exec(key.trim()) : null;
  return m ? { n: Number(m[1]), minor: m[2]?.toUpperCase() === 'A' } : null;
}

/** Wraps a Camelot number into 1..12. */
const wrap = (n: number) => ((((n - 1) % 12) + 12) % 12) + 1;

/**
 * Whether `other` mixes with the loaded key `playing` (both Camelot), per Settings → mixing.
 * Harmonic: same key, ±1 on the wheel (same letter), relative major/minor (same number, other
 * letter). Fuzzy adds ±2 and +7 (energy boost, same letter) and the parallel key: minor nA ↔
 * major (n+3)B, e.g. 8A (A minor) ↔ 11B (A major), 11B ↔ 8A.
 */
export function isCompatibleKey(
  playing: string | null | undefined,
  other: string | null | undefined,
  mode: 'harmonic' | 'fuzzy',
): boolean {
  const a = parseCamelot(playing);
  const b = parseCamelot(other);
  if (!a || !b) {
    return false;
  }
  const delta = wrap(b.n - a.n + 1) - 1; // 0..11 steps clockwise from a to b
  if (a.minor === b.minor) {
    return delta === 0 || delta === 1 || delta === 11 || (mode === 'fuzzy' && [2, 10, 7].includes(delta));
  }
  const relative = delta === 0;
  const parallel = a.minor ? delta === 3 : delta === 9; // minor→major +3, major→minor −3
  return relative || (mode === 'fuzzy' && parallel);
}
