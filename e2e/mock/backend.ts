import { type FakeTrack, seedTracks } from './data';

type Args = Record<string, unknown>;
type Emit = (event: string, payload: unknown) => void;

interface Batch {
  id: number;
  label: string;
  at: number;
  changes: number;
  undone: boolean;
  undo: () => void;
  redo: () => void;
}

interface FakeList {
  id: number;
  parent: number | null;
  name: string;
  kind: 'folder' | 'playlist' | 'smart';
  rules: { match: string; rules: unknown[]; limit: unknown } | null;
  entries: number[];
}

interface SmartRule {
  kind: 'rule';
  field: string;
  op: string;
  values?: string[];
}

const NUMERIC = new Set(['bpm', 'year', 'rating', 'energy']);

const TARGET = (app: unknown) => ({
  app,
  fileName: 'rekordbox.xml',
  folder: '/exports',
  modified: null,
  version: '7.0',
  support: 'supported',
  running: false,
  exists: false,
});

/** In-memory stand-in for the Rust side: just enough commands for the release-gate smoke flow. */
export class Backend {
  private tracks: FakeTrack[] = [];
  private edits = new Map<number, Record<string, string>>();
  private archived = new Set<number>();
  private lists: FakeList[] = [];
  private batches: Batch[] = [];
  private redoStack: Batch[] = [];
  private jobs: Record<string, unknown>[] = [];
  private nextId = 1;
  private dupeGroups: number[][] = [];
  /** Last export, for assertions. */
  exported: { app: string; tracks: number; lists: number } | null = null;
  /** Commands the UI called that this mock has no handler for. */
  unhandled = new Set<string>();

  constructor(private readonly emit: Emit) {}

  // ---- helpers ----------------------------------------------------------------------------
  private value(t: FakeTrack, field: string): string {
    const edited = this.edits.get(t.id)?.[field];
    if (edited !== undefined) {
      return edited;
    }
    const v = (t as unknown as Record<string, unknown>)[field];
    return v === undefined || v === null ? '' : String(v);
  }

  private live(): FakeTrack[] {
    return this.tracks.filter((t) => !this.archived.has(t.id));
  }

  private runJob(label: string, kind: string, work: () => void): number {
    const id = this.nextId++;
    const info = (state: string, done: number) => ({
      id,
      kind,
      label,
      state,
      done,
      total: 1,
      message: null,
      error: null,
    });
    this.jobs.unshift(info('running', 0));
    this.emit('job-updated', info('running', 0));
    // Finish on a later tick so the UI sees a real running -> done transition.
    setTimeout(() => {
      work();
      const done = info('done', 1);
      this.jobs[0] = done;
      this.emit('job-updated', done);
    }, 30);
    return id;
  }

  private pushBatch(label: string, changes: number, undo: () => void, redo: () => void): void {
    this.batches.unshift({ id: this.nextId++, label, at: Date.now(), changes, undone: false, undo, redo });
    this.redoStack = [];
  }

  private summary(b: Batch) {
    return { id: b.id, label: b.label, at: b.at, changes: b.changes, undone: b.undone };
  }

  private matchesSearch(t: FakeTrack, search: string | null | undefined): boolean {
    const words = (search ?? '').toLowerCase().split(/\s+/).filter(Boolean);
    const hay = ['title', 'artist', 'album', 'genre'].map((f) => this.value(t, f).toLowerCase());
    return words.every((w) => hay.some((h) => h.split(/\s+/).some((p) => p.startsWith(w))));
  }

  private ruleHolds(t: FakeTrack, r: SmartRule): boolean {
    const raw = this.value(t, r.field);
    const v = (r.values ?? [])[0] ?? '';
    if (NUMERIC.has(r.field)) {
      const n = Number(raw);
      const x = Number(v);
      switch (r.op) {
        case 'gt':
          return n > x;
        case 'lt':
          return n < x;
        case 'ge':
          return n >= x;
        case 'le':
          return n <= x;
        case 'ne':
          return n !== x;
        default:
          return n === x;
      }
    }
    const a = raw.toLowerCase();
    const b = v.toLowerCase();
    switch (r.op) {
      case 'contains':
        return a.includes(b);
      case 'not_contains':
        return !a.includes(b);
      case 'is_not':
        return a !== b;
      case 'starts_with':
        return a.startsWith(b);
      case 'ends_with':
        return a.endsWith(b);
      case 'is_empty':
        return a === '';
      case 'is_not_empty':
        return a !== '';
      default:
        return a === b;
    }
  }

  private smartMembers(list: FakeList): FakeTrack[] {
    const rules = (list.rules?.rules ?? []) as SmartRule[];
    const all = list.rules?.match !== 'any';
    return this.live().filter((t) => {
      const hits = rules.filter((r) => r.kind === 'rule').map((r) => this.ruleHolds(t, r));
      if (hits.length === 0) {
        return true;
      }
      return all ? hits.every(Boolean) : hits.some(Boolean);
    });
  }

  private source(query: Args): FakeTrack[] {
    const source = (query.source ?? { kind: 'library' }) as { kind: string; id?: number };
    let base = this.live();
    if (source.kind === 'list') {
      const list = this.lists.find((l) => l.id === source.id);
      if (list) {
        base =
          list.kind === 'smart'
            ? this.smartMembers(list)
            : list.entries.flatMap((id) => this.live().filter((t) => t.id === id));
      }
    }
    const rows = base.filter((t) => this.matchesSearch(t, query.search as string | null | undefined));
    const sort = ((query.sort ?? []) as { column: string; descending: boolean }[])[0];
    if (sort) {
      const field =
        sort.column === 'duration' ? 'durationMs' : sort.column === 'date_added' ? 'id' : sort.column;
      const numeric = NUMERIC.has(field) || field === 'durationMs' || field === 'id';
      rows.sort((a, b) => {
        const x = this.value(a, field);
        const y = this.value(b, field);
        const c = numeric ? Number(x) - Number(y) : x.localeCompare(y);
        return sort.descending ? -c : c;
      });
    }
    return rows;
  }

  private row(t: FakeTrack, entry: number | null = null) {
    const v = (f: string) => this.value(t, f);
    return {
      id: t.id,
      title: v('title'),
      artist: v('artist'),
      album: v('album'),
      genre: v('genre'),
      label: null,
      bpm: t.bpm,
      key: t.key,
      durationMs: t.durationMs,
      bitrate: t.bitrate,
      year: t.year,
      rating: null,
      format: t.format,
      dateAdded: 1_700_000_000_000 + t.id * 1000,
      missing: false,
      art: null,
      color: null,
      tags: [],
      remixer: null,
      albumArtist: null,
      composer: null,
      grouping: null,
      comment: null,
      trackNo: null,
      energy: null,
      sampleRate: 44100,
      fileSize: t.fileSize,
      path: t.path,
      dateModified: 1_700_000_000_000,
      playCount: 0,
      lastPlayed: null,
      entry,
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
      analyzed: true,
    };
  }

  private details(t: FakeTrack) {
    return {
      ...this.row(t),
      discNo: null,
      keyOpen: null,
      keyMusical: null,
      bitDepth: 16,
      channels: 2,
      fieldMeta: [],
    };
  }

  private facts(t: FakeTrack) {
    return {
      id: t.id,
      path: t.path,
      format: t.format,
      bitrate: t.bitrate,
      sampleRate: 44100,
      durationMs: t.durationMs,
      cueCount: 0,
      hasBeatgrid: false,
      playlistCount: 0,
      playCount: 0,
      dateAdded: 1_700_000_000_000 + t.id * 1000,
      missing: false,
      title: this.value(t, 'title'),
      artist: this.value(t, 'artist'),
      album: this.value(t, 'album'),
      genre: this.value(t, 'genre'),
      year: t.year,
      comment: null,
      bpm: t.bpm,
      keyCamelot: t.key,
      fileSize: t.fileSize,
    };
  }

  private tree() {
    return this.lists.map((l) => ({
      id: l.id,
      parent: l.parent,
      name: l.name,
      kind: l.kind,
      tracks: l.kind === 'playlist' ? l.entries.length : null,
      duplicates: false,
      rules: l.rules,
    }));
  }

  // ---- command dispatch -------------------------------------------------------------------
  handle(cmd: string, a: Args): unknown {
    switch (cmd) {
      case 'app_info':
        return { name: 'CrateForge', version: '0.0.0-e2e', os: 'e2e', arch: 'x64' };
      case 'library_page': {
        const q = a.query as Args;
        const rows = this.source(q);
        const offset = Number(q.offset ?? 0);
        const limit = Number(q.limit ?? 200);
        const inList = ((q.source ?? { kind: 'library' }) as { kind: string }).kind === 'list';
        return {
          total: rows.length,
          offset,
          rows: rows.slice(offset, offset + limit).map((t, i) => this.row(t, inList ? offset + i : null)),
          missing: 0,
          totalDurationMs: rows.reduce((n, t) => n + t.durationMs, 0),
        };
      }
      case 'library_track_ids':
      case 'list_entries_at': {
        const rows = this.source(a.query as Args);
        const ranges = a.ranges as [number, number][];
        return ranges.flatMap(([s, e]) => rows.slice(s, e).map((t) => t.id));
      }
      case 'library_suggest':
      case 'views_list':
      case 'tags_list':
      case 'lists_deleted':
      case 'backups_list':
      case 'library_relocate_plan':
      case 'library_remaps':
      case 'library_query_explain':
        return [];
      case 'library_import_folder':
        return this.runJob('jobs.import', 'import', () => {
          this.tracks = seedTracks();
          this.edits.clear();
          this.archived.clear();
        });
      case 'jobs_list':
        return this.jobs;
      case 'track_details': {
        const t = this.tracks.find((x) => x.id === a.track);
        return t ? this.details(t) : null;
      }
      case 'track_activity':
        return { cues: [], playlists: [], edits: [], links: [] };
      case 'tracks_field_summary': {
        const ids = a.trackIds as number[];
        const ts = this.tracks.filter((t) => ids.includes(t.id));
        return ['title', 'artist', 'album', 'genre'].map((field) => {
          const vals = new Set(ts.map((t) => this.value(t, field)));
          return { field, value: vals.size === 1 ? [...vals][0] : null, mixed: vals.size > 1 };
        });
      }
      case 'track_edit': {
        const ids = a.trackIds as number[];
        const field = String(a.field);
        const value = a.value === null ? '' : String(a.value);
        const before = new Map<number, string | undefined>();
        for (const id of ids) {
          before.set(id, this.edits.get(id)?.[field]);
        }
        const apply = () => {
          for (const id of ids) {
            this.edits.set(id, { ...this.edits.get(id), [field]: value });
          }
        };
        const revert = () => {
          for (const [id, old] of before) {
            const cur = { ...this.edits.get(id) };
            if (old === undefined) {
              delete cur[field];
            } else {
              cur[field] = old;
            }
            this.edits.set(id, cur);
          }
        };
        apply();
        this.pushBatch('history.edit', ids.length, revert, apply);
        return ids.length;
      }
      case 'history_list':
        return this.batches.map((b) => this.summary(b));
      case 'history_undo': {
        const b = this.batches.find((x) => !x.undone);
        if (!b) {
          return null;
        }
        b.undo();
        b.undone = true;
        this.redoStack.unshift(b);
        return this.summary(b);
      }
      case 'history_redo': {
        const b = this.redoStack.shift();
        if (!b) {
          return null;
        }
        b.redo();
        b.undone = false;
        return this.summary(b);
      }
      case 'history_details':
        return { items: [], total: 0 };
      case 'tracks_duration':
        return 0;
      case 'lists_tree':
        return this.tree();
      case 'smart_fields':
        return [
          { field: 'genre', kind: 'text', ops: ['is', 'is_not', 'contains', 'not_contains'] },
          { field: 'artist', kind: 'text', ops: ['is', 'is_not', 'contains', 'not_contains'] },
          { field: 'title', kind: 'text', ops: ['is', 'is_not', 'contains', 'not_contains'] },
          { field: 'bpm', kind: 'number', ops: ['eq', 'ne', 'lt', 'le', 'gt', 'ge', 'between'] },
        ];
      case 'list_save_smart': {
        const rules = a.rules as FakeList['rules'];
        const existing = this.lists.find((l) => l.id === a.list);
        if (existing) {
          existing.name = String(a.name);
          existing.rules = rules;
          return existing.id;
        }
        const list: FakeList = {
          id: this.nextId++,
          parent: (a.parent as number | null) ?? null,
          name: String(a.name),
          kind: 'smart',
          rules,
          entries: [],
        };
        this.lists.push(list);
        this.pushBatch(
          'history.playlist',
          1,
          () => {
            this.lists = this.lists.filter((l) => l !== list);
          },
          () => {
            this.lists.push(list);
          },
        );
        return list.id;
      }
      case 'list_create': {
        const list: FakeList = {
          id: this.nextId++,
          parent: (a.parent as number | null) ?? null,
          name: String(a.name),
          kind: a.kind as FakeList['kind'],
          rules: a.kind === 'smart' ? { match: 'all', rules: [], limit: null } : null,
          entries: [],
        };
        this.lists.push(list);
        return list.id;
      }
      case 'list_rules': {
        const l = this.lists.find((x) => x.id === a.list);
        return l?.rules ?? { match: 'all', rules: [], limit: null };
      }
      case 'smart_count': {
        const probe: FakeList = {
          id: -1,
          parent: null,
          name: '',
          kind: 'smart',
          rules: a.rules as FakeList['rules'],
          entries: [],
        };
        return this.smartMembers(probe).length;
      }
      case 'list_has_tracks':
        return [];
      case 'fixes_counts':
        return { scannedAt: null, counts: [] };
      case 'fixes_scan':
        return this.runJob('jobs.fixScan', 'smart_fix', () => undefined);
      case 'health_get':
        return {
          tracks: this.live().length,
          addedWeek: 0,
          missing: 0,
          unanalyzed: 0,
          noCues: this.live().length,
          emptyPlaylists: 0,
          genres: new Set(this.live().map((t) => t.genre)).size,
          lastBackup: null,
          hidden: [],
        };
      case 'settings_get':
      case 'settings_set':
        return {
          startScreen: 'library',
          dateFormat: 'iso',
          keyNotation: 'camelot',
          mixing: 'harmonic',
          shortcuts: [],
          appPaths: [],
        };
      case 'menu_set_labels':
      case 'player_stop':
      case 'job_cancel':
        return null;
      case 'dupes_scan':
        return this.runJob('jobs.dupeScan', 'find_dupes', () => {
          const byKey = new Map<string, number[]>();
          for (const t of this.live()) {
            const key = `${this.value(t, 'artist')}|${this.value(t, 'title')}`.toLowerCase();
            byKey.set(key, [...(byKey.get(key) ?? []), t.id]);
          }
          this.dupeGroups = [...byKey.values()].filter((g) => g.length > 1);
        });
      case 'dupes_results': {
        const groups = this.dupeGroups
          .map((ids) => {
            const members = ids
              .map((id) => this.tracks.find((t) => t.id === id))
              .filter((t): t is FakeTrack => t !== undefined && !this.archived.has(t.id))
              .sort((x, y) => y.bitrate - x.bitrate);
            return {
              keeper: 0,
              members: members.map((t, i) => ({
                facts: this.facts(t),
                score: i === 0 ? 100 : 98,
                inReference: false,
              })),
            };
          })
          .filter((g) => g.members.length > 1);
        return {
          scannedAt: this.dupeGroups.length > 0 ? Date.now() : null,
          kind: 'tags',
          total: groups.length,
          groups,
        };
      }
      case 'dupes_merge': {
        const groups = a.groups as [number, number[]][];
        const losers = groups.flatMap(([, l]) => l);
        const prev = new Set(this.archived);
        for (const id of losers) {
          this.archived.add(id);
        }
        const now = new Set(this.archived);
        this.pushBatch(
          'history.mergeDuplicates',
          losers.length,
          () => {
            this.archived = new Set(prev);
          },
          () => {
            this.archived = new Set(now);
          },
        );
        return this.runJob('jobs.mergeDuplicates', 'find_dupes', () => undefined);
      }
      case 'dupes_ignore':
      case 'dupes_clear_ignores':
        return 0;
      case 'sync_choose_target':
        return TARGET(a.app);
      case 'sync_is_running':
        return false;
      case 'sync_options_get':
        return null;
      case 'sync_export_preview':
        return {
          plan: {
            tracksAdded: this.live().length,
            tracksUpdated: 0,
            tracksRemoved: 0,
            playlistsAdded: this.lists.length,
            playlistsUpdated: 0,
            playlistsRemoved: 0,
            cuesWritten: 0,
            cueWarnings: [],
            fieldsLost: [],
          },
          blockers: [],
          target: TARGET(a.app),
        };
      case 'sync_export':
        return this.runJob('jobs.syncExport', 'sync', () => {
          this.exported = { app: String(a.app), tracks: this.live().length, lists: this.lists.length };
        });
      case 'sync_last_report':
        return {
          verify: { ok: true, mismatches: [] },
          rolledBack: false,
          backupFile: '',
          removeInRekordbox: [...this.archived].map((id) => {
            const t = this.tracks.find((x) => x.id === id);
            return t ? `${t.artist} - ${t.title}` : String(id);
          }),
          openAppToFinish: false,
          otherDrive: 0,
        };
      default:
        this.unhandled.add(cmd);
        return null;
    }
  }
}
