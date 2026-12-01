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
