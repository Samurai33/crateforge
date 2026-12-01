import type { Criterion, DupeScanOptions_Deserialize, EditField, ScanKind } from '../../bindings';

export const KINDS: ScanKind[] = ['exact', 'tags', 'filename', 'filenameFields', 'fieldsNoOrder'];
/** Fields a Tags scan can compare, in the order they are sent. */
export const TAG_FIELDS: EditField[] = [
  'title',
  'artist',
  'remixer',
  'album',
  'genre',
  'label',
  'comment',
  'year',
];
/** Keeper preference, first wins (docs/features/duplicates.md §5). */
export const DEFAULT_CRITERIA: Criterion[] = [
  'inReferenceFolder',
  'notMissing',
  'lossless',
  'bitrate',
  'sampleRate',
  'duration',
  'cues',
  'beatgrid',
  'playlists',
  'playCount',
  'oldestAdded',
  'cleanPath',
];

export interface ScanForm {
  kind: ScanKind;
  threshold: number;
  wordWeighting: boolean;
  similarWords: boolean;
  /** Seconds; 0 = durations are not compared. */
  toleranceSec: number;
  tags: EditField[];
  referenceFolders: string[];
  excludedFolders: string[];
}

export const defaultThreshold = (kind: ScanKind): number => (kind === 'tags' ? 90 : 80);

export const DEFAULT_FORM: ScanForm = {
  kind: 'exact',
  threshold: 90,
  wordWeighting: true,
  similarWords: false,
  toleranceSec: 3,
  tags: ['artist', 'title', 'remixer'],
  referenceFolders: [],
  excludedFolders: [],
};

const FORM_KEY = 'cf.dupes.options';
const CRITERIA_KEY = 'cf.dupes.criteria';

const isStrings = (v: unknown): v is string[] => Array.isArray(v) && v.every((x) => typeof x === 'string');

const num = (v: unknown, min: number, max: number, d: number): number =>
  typeof v === 'number' && Number.isFinite(v) ? Math.min(max, Math.max(min, v)) : d;

/** Last scan options (browser storage may be blocked or hold junk: fall back to defaults). */
export function loadForm(): ScanForm {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(FORM_KEY) ?? 'null');
    if (typeof raw !== 'object' || raw === null) {
      return DEFAULT_FORM;
    }
    const o = raw as Partial<Record<keyof ScanForm, unknown>>;
    const kind = KINDS.find((k) => k === o.kind) ?? DEFAULT_FORM.kind;
    const saved = isStrings(o.tags) ? o.tags : [];
    const tags = TAG_FIELDS.filter((f) => saved.includes(f));
    return {
      kind,
      threshold: num(o.threshold, 50, 100, defaultThreshold(kind)),
      wordWeighting: typeof o.wordWeighting === 'boolean' ? o.wordWeighting : true,
      similarWords: typeof o.similarWords === 'boolean' ? o.similarWords : false,
      toleranceSec: num(o.toleranceSec, 0, 3600, 3),
      tags: tags.length > 0 ? tags : DEFAULT_FORM.tags,
      referenceFolders: isStrings(o.referenceFolders) ? o.referenceFolders : [],
      excludedFolders: isStrings(o.excludedFolders) ? o.excludedFolders : [],
    };
  } catch {
    return DEFAULT_FORM;
  }
}

export function saveForm(form: ScanForm): void {
  try {
    localStorage.setItem(FORM_KEY, JSON.stringify(form));
  } catch {
    // storage unavailable: the options just aren't remembered
  }
}

/** Saved keeper order; unknown entries are dropped and missing ones appended so each appears once. */
export function loadCriteria(): Criterion[] {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(CRITERIA_KEY) ?? 'null');
    if (isStrings(raw)) {
      const kept = DEFAULT_CRITERIA.filter((c) => raw.includes(c)).sort(
        (a, b) => raw.indexOf(a) - raw.indexOf(b),
      );
      return [...kept, ...DEFAULT_CRITERIA.filter((c) => !kept.includes(c))];
    }
  } catch {
    // fall through to the default order
  }
  return DEFAULT_CRITERIA;
}

export function saveCriteria(criteria: Criterion[]): void {
  try {
    localStorage.setItem(CRITERIA_KEY, JSON.stringify(criteria));
  } catch {
    // storage unavailable
  }
}

export function toOptions(f: ScanForm): DupeScanOptions_Deserialize {
  return {
    kind: f.kind,
    matching: {
      threshold: f.threshold,
      wordWeighting: f.wordWeighting,
      matchSimilarWords: f.similarWords,
      durationToleranceMs: f.toleranceSec > 0 ? Math.round(f.toleranceSec * 1000) : null,
    },
    tags: TAG_FIELDS.filter((x) => f.tags.includes(x)),
    referenceFolders: f.referenceFolders,
    excludedFolders: f.excludedFolders,
  };
}
