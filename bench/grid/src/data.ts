import { useCallback, useEffect, useRef, useState } from 'react';
import type { TrackRow_Serialize as TrackRow } from '../../../src/bindings';

/** Same constants as `useTrackWindow` (src/features/library): 200-row pages, 12 kept in memory. */
const PAGE = 200;
const MAX_PAGES = 12;
/** Round trip of a `library_page` IPC call on a warm SQLite (a few ms). */
const LATENCY_MS = 4;

const WORDS = [
  'Midnight',
  'Pulse',
  'Drift',
  'Echo',
  'Neon',
  'Gravity',
  'Velvet',
  'Signal',
  'Harbor',
  'Atlas',
  'Static',
  'Bloom',
  'Tidal',
  'Ember',
  'Orbit',
  'Cipher',
  'Prism',
  'Mirage',
  'Vector',
  'Lumen',
];
const GENRES = ['House', 'Techno', 'Drum & Bass', 'Disco', 'Ambient', 'Hip-Hop', 'Trance', 'Garage'];
const KEYS = ['1A', '2A', '3A', '4A', '5A', '6A', '7A', '8A', '9A', '10A', '11A', '12A', '1B', '8B', '12B'];
const FORMATS = ['mp3', 'flac', 'wav', 'aiff', 'm4a'];

/** Cheap deterministic hash so rows are reproducible without storing 100k objects. */
function mix(i: number, salt: number): number {
  let x = (Math.imul(i + 1, 0x9e3779b1) ^ Math.imul(salt + 1, 0x85ebca6b)) >>> 0;
  x = Math.imul(x ^ (x >>> 15), 0x2c1b3c6d) >>> 0;
  x = Math.imul(x ^ (x >>> 12), 0x297a2d39) >>> 0;
  return (x ^ (x >>> 15)) >>> 0;
}

const pick = <T>(list: readonly T[], i: number, salt: number): T => list[mix(i, salt) % list.length] as T;

/** A synthetic track shaped like the real `library_page` row. */
export function makeRow(i: number): TrackRow {
  const title = `${pick(WORDS, i, 1)} ${pick(WORDS, i, 2)} (${pick(WORDS, i, 3)} Mix)`;
  return {
    id: i + 1,
    title,
    artist: `${pick(WORDS, i, 4)} ${pick(WORDS, i, 5)}`,
    album: `${pick(WORDS, i, 6)} Sessions ${mix(i, 7) % 40}`,
    genre: pick(GENRES, i, 8),
    label: `${pick(WORDS, i, 9)} Records`,
    bpm: 80 + (mix(i, 10) % 9000) / 100,
    key: pick(KEYS, i, 11),
    durationMs: 120_000 + (mix(i, 12) % 360_000),
    bitrate: 320,
    year: 1995 + (mix(i, 13) % 31),
    rating: mix(i, 14) % 6,
    format: pick(FORMATS, i, 15),
    dateAdded: 1_700_000_000_000 + mix(i, 16) * 1000,
    missing: mix(i, 17) % 97 === 0,
    art: null,
    color: null,
    tags: [],
    remixer: null,
    albumArtist: null,
    composer: null,
    grouping: null,
    comment: null,
    trackNo: 1 + (mix(i, 18) % 12),
    energy: 1 + (mix(i, 19) % 10),
    sampleRate: 44_100,
    fileSize: 5_000_000 + (mix(i, 20) % 40_000_000),
    path: `/music/${pick(GENRES, i, 8)}/${i}.${pick(FORMATS, i, 15)}`,
    dateModified: null,
    playCount: mix(i, 21) % 30,
    lastPlayed: null,
    entry: null,
    mix: null,
    producer: null,
    lyricist: null,
    publisher: null,
    comment2: null,
    extra1: null,
    extra2: null,
    danceability: null,
    popularity: null,
    happiness: null,
    dateArchived: null,
    checkStatus: null,
    analyzed: mix(i, 22) % 3 !== 0,
  };
}

export interface BenchWindow {
  getRow: (index: number) => TrackRow | undefined;
  onRangeChange: (start: number, end: number) => void;
}

/**
 * In-memory stand-in for `useTrackWindow`: same page size, same LRU, same "bump a version when a
 * page lands" re-render, with a short fake IPC latency so loading placeholders show up on flings.
 */
export function useBenchWindow(): BenchWindow {
  const pages = useRef(new Map<number, TrackRow[]>());
  const inflight = useRef(new Set<number>());
  const timers = useRef(new Set<number>());
  const [, setVersion] = useState(0);

  useEffect(() => {
    const pending = timers.current;
    return () => {
      for (const t of pending) {
        window.clearTimeout(t);
      }
    };
  }, []);

  const load = useCallback((page: number) => {
    if (pages.current.has(page) || inflight.current.has(page)) {
      return;
    }
    inflight.current.add(page);
    const timer = window.setTimeout(() => {
      timers.current.delete(timer);
      const rows: TrackRow[] = [];
      for (let k = 0; k < PAGE; k++) {
        rows.push(makeRow(page * PAGE + k));
      }
      pages.current.set(page, rows);
      while (pages.current.size > MAX_PAGES) {
        const oldest = pages.current.keys().next().value;
        if (oldest === undefined) {
          break;
        }
        pages.current.delete(oldest);
      }
      inflight.current.delete(page);
      setVersion((v) => v + 1);
    }, LATENCY_MS);
    timers.current.add(timer);
  }, []);

  const getRow = useCallback((index: number) => {
    const page = pages.current.get(Math.floor(index / PAGE));
    return page?.[index % PAGE];
  }, []);

  const onRangeChange = useCallback(
    (start: number, end: number) => {
      for (let p = Math.floor(start / PAGE); p <= Math.floor(end / PAGE); p++) {
        const cached = pages.current.get(p);
        if (cached) {
          pages.current.delete(p);
          pages.current.set(p, cached);
        } else {
          load(p);
        }
      }
    },
    [load],
  );

  return { getRow, onRangeChange };
}
