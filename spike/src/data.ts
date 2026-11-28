export interface TrackRow {
  id: number;
  [key: string]: string | number;
}

export interface ColumnDef {
  key: string;
  name: string;
  width: number;
}

const WORDS = [
  'deep', 'night', 'drive', 'acid', 'groove', 'shadow', 'sun', 'echo', 'pulse', 'velvet',
  'neon', 'storm', 'silk', 'rush', 'orbit', 'tribe', 'mirage', 'cobalt', 'ember', 'vortex',
];
const KEYS = ['1A', '2A', '3A', '4A', '5A', '6A', '7A', '8A', '9A', '10A', '11A', '12A',
  '1B', '2B', '3B', '4B', '5B', '6B', '7B', '8B', '9B', '10B', '11B', '12B'];
const GENRES = ['House', 'Tech House', 'Techno', 'Deep House', 'Melodic Techno', 'Drum & Bass', 'Afro House'];

export const COLUMNS: ColumnDef[] = [
  { key: 'title', name: 'Title', width: 220 },
  { key: 'artist', name: 'Artist', width: 160 },
  { key: 'remixer', name: 'Remixer', width: 120 },
  { key: 'album', name: 'Album', width: 160 },
  { key: 'label', name: 'Label', width: 120 },
  { key: 'genre', name: 'Genre', width: 120 },
  { key: 'bpm', name: 'BPM', width: 64 },
  { key: 'key', name: 'Key', width: 56 },
  { key: 'energy', name: 'Energy', width: 64 },
  { key: 'rating', name: 'Rating', width: 64 },
  { key: 'duration', name: 'Time', width: 64 },
  { key: 'bitrate', name: 'Bitrate', width: 72 },
  { key: 'year', name: 'Year', width: 56 },
  { key: 'format', name: 'Format', width: 64 },
  { key: 'plays', name: 'Plays', width: 56 },
  { key: 'cues', name: 'Cues', width: 56 },
  { key: 'added', name: 'Added', width: 100 },
  { key: 'comment', name: 'Comment', width: 200 },
  { key: 'tags', name: 'Tags', width: 160 },
  { key: 'path', name: 'Path', width: 320 },
];

/** Deterministic PRNG so every webview benchmarks identical data. */
function mulberry32(seed: number): () => number {
  let a = seed;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function pick<T>(rnd: () => number, list: readonly T[]): T {
  const item = list[Math.floor(rnd() * list.length)];
  if (item === undefined) {
    throw new Error('empty list');
  }
  return item;
}

function words(rnd: () => number, n: number): string {
  return Array.from({ length: n }, () => pick(rnd, WORDS)).join(' ');
}

export function makeRows(count: number): TrackRow[] {
  const rnd = mulberry32(42);
  const rows: TrackRow[] = new Array<TrackRow>(count);
  for (let i = 0; i < count; i++) {
    const secs = 180 + Math.floor(rnd() * 360);
    rows[i] = {
      id: i,
      title: words(rnd, 2 + Math.floor(rnd() * 3)),
      artist: words(rnd, 1 + Math.floor(rnd() * 2)),
      remixer: rnd() > 0.6 ? words(rnd, 1) : '',
      album: words(rnd, 2),
      label: `${words(rnd, 1)} records`,
      genre: pick(rnd, GENRES),
      bpm: (110 + rnd() * 40).toFixed(2),
      key: pick(rnd, KEYS),
      energy: 1 + Math.floor(rnd() * 10),
      rating: Math.floor(rnd() * 6),
      duration: `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, '0')}`,
      bitrate: pick(rnd, [320, 256, 1411, 192]),
      year: 1995 + Math.floor(rnd() * 31),
      format: pick(rnd, ['MP3', 'FLAC', 'AIFF', 'WAV', 'M4A']),
      plays: Math.floor(rnd() * 80),
      cues: Math.floor(rnd() * 9),
      added: `2026-${String(1 + Math.floor(rnd() * 12)).padStart(2, '0')}-${String(1 + Math.floor(rnd() * 28)).padStart(2, '0')}`,
      comment: rnd() > 0.5 ? words(rnd, 4) : '',
      tags: rnd() > 0.4 ? `#${pick(rnd, WORDS)} #${pick(rnd, WORDS)}` : '',
      path: `/Volumes/DJ/Music/${words(rnd, 1)}/${words(rnd, 3)}.mp3`,
    };
  }
  return rows;
}
