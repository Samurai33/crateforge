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
  private tagCategories = [
    {
      id: 1,
      name: 'Vibe',
      color: 'blue',
      tags: [
        { id: 1, name: 'Dark', count: 3 },
        { id: 2, name: 'Uplifting', count: 5 },
      ],
    },
    { id: 2, name: 'Situation', color: 'orange', tags: [{ id: 3, name: 'Peak time', count: 2 }] },
  ];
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

  private fixScan() {
    return {
      scannedAt: Date.now(),
      counts: [
        { fix: 'remove_original_mix', count: 2 },
        { fix: 'trim_whitespace', count: 5 },
        { fix: 'fix_casing', count: 1 },
      ],
    };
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
      case 'lists_deleted':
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
      case 'list_add_tracks': {
        const l = this.lists.find((x) => x.id === a.list);
        const ids = (a.trackIds as number[]) ?? [];
        if (l?.kind !== 'playlist') {
          return 0;
        }
        const at = (a.at as number | null) ?? l.entries.length;
        l.entries.splice(at, 0, ...ids);
        return ids.length;
      }
      case 'list_move_entries': {
        // Same contract as cf-db: the entries at `positions` move as one block before `before`.
        const l = this.lists.find((x) => x.id === a.list);
        if (!l) {
          return null;
        }
        const positions = new Set(a.positions as number[]);
        const before = Number(a.before);
        const moving = l.entries.filter((_, i) => positions.has(i));
        const stays = l.entries.filter((_, i) => !positions.has(i));
        const at = l.entries.slice(0, before).filter((_, i) => !positions.has(i)).length;
        stays.splice(at, 0, ...moving);
        l.entries = stays;
        return null;
      }
      case 'list_move': {
        // Reparent, then place at `index` among the new siblings (tree order = array order).
        const l = this.lists.find((x) => x.id === a.list);
        if (!l) {
          return null;
        }
        const parent = (a.parent as number | null) ?? null;
        this.lists = this.lists.filter((x) => x !== l);
        l.parent = parent;
        const sibs = this.lists.filter((x) => x.parent === parent);
        const anchor = sibs[Number(a.index)];
        const at = anchor ? this.lists.indexOf(anchor) : this.lists.length;
        this.lists.splice(at, 0, l);
        return null;
      }
      case 'tag_categories_reorder': {
        const ids = a.ids as number[];
        this.tagCategories = [...this.tagCategories].sort((x, y) => ids.indexOf(x.id) - ids.indexOf(y.id));
        return null;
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
      case 'fixes_scan':
        return this.runJob('jobs.fixScan', 'smart_fix', () => undefined);
      case 'health_get':
        return {
          tracks: this.live().length,
          addedWeek: 0,
          missing: 2,
          unanalyzed: 4,
          noCues: this.live().length,
          emptyPlaylists: 0,
          genres: new Set(this.live().map((t) => t.genre)).size,
          lastBackup: Date.now() - 3_600_000,
          hidden: ['tooManyGenres'],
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
      case 'tags_list':
        // A copy, like a real IPC reply: the UI must never hold the mock's own objects.
        return structuredClone(this.tagCategories);
      case 'backups_list': {
        const now = Date.now();
        return [
          { id: '1-manual.db', kind: 'manual', at: now - 3_600_000, size: 52_428_800, compressed: false },
          { id: '2-daily.db.zst', kind: 'daily', at: now - 86_400_000, size: 4_194_304, compressed: true },
          {
            id: '3-job9.db',
            kind: 'beforeChange',
            at: now - 172_800_000,
            size: 1_048_576,
            compressed: false,
          },
        ];
      }
      case 'fixes_counts':
        return this.fixScan();
      case 'fixes_preview':
        return {
          total: 2,
          rows: [
            {
              trackId: 7,
              title: 'Ima Read (Original Mix)',
              artist: 'Zebra Katz',
              changes: [{ field: 'title', old: 'Ima Read (Original Mix)', new: 'Ima Read' }],
            },
            {
              trackId: 1,
              title: 'One More Time (Original Mix)',
              artist: 'Daft Punk',
              changes: [{ field: 'title', old: 'One More Time (Original Mix)', new: 'One More Time' }],
            },
          ],
          lockedSkipped: 1,
        };
      case 'fixes_apply':
        return this.runJob('jobs.fixApply', 'smart_fix', () => undefined);
      case 'fixes_ignore':
      case 'fixes_reset_ignores':
        return 0;
      case 'cleanup_values': {
        const field = String(a.field);
        const counts = new Map<string, number>();
        for (const t of this.live()) {
          const v = this.value(t, field);
          counts.set(v, (counts.get(v) ?? 0) + 1);
        }
        const values = [...counts]
          .sort((x, y) => y[1] - x[1])
          .map(([value, tracks], i) => ({ value, tracks, locked: i === 1 }));
        const names = values.map((v) => v.value);
        return {
          values,
          groups: names.length > 2 ? [{ target: names[0], members: [names[2]], tracks: 9 }] : [],
        };
      }
      case 'cleanup_locked_count':
        return 0;
      case 'broken_report':
        return {
          counts: [
            { status: 'ok', count: 33 },
            { status: 'truncated', count: 2 },
            { status: 'unreadable', count: 1 },
          ],
          rows: [
            {
              id: 8,
              title: 'Track Number 8',
              artist: 'Bonobo',
              status: 'truncated',
              detail: 'ends at 2:10 of 3:30',
            },
            { id: 9, title: 'Track Number 9', artist: 'Jamie xx', status: 'truncated', detail: null },
            {
              id: 10,
              title: 'Track Number 10',
              artist: 'Four Tet',
              status: 'unreadable',
              detail: 'decoder error',
            },
          ],
        };
      case 'broken_scan':
        return this.runJob('jobs.brokenScan', 'check', () => undefined);
      case 'sync_open':
        return this.runJob('jobs.syncRead', 'sync', () => undefined);
      case 'sync_source':
        return {
          app: 'rekordbox',
          fileName: 'rekordbox.xml',
          folder: '/imports',
          modified: 1_700_000_000_000,
          size: 12_345_678,
          version: '7.0',
          support: 'supported',
          tracks: 36,
          playlists: 4,
          streaming: 1,
          analysis: null,
        };
      case 'sync_import_preview':
        return {
          added: 30,
          matched: 6,
          updated: 2,
          playlists: 4,
          entries: 80,
          streaming: 1,
          orphans: 0,
          listsUpdated: ['House only'],
        };
      case 'sync_import':
        return this.runJob('jobs.syncImport', 'sync', () => undefined);
      case 'sync_options_set':
        return null;
      case 'tracks_reloadable_fields':
        return ['title', 'artist', 'album', 'genre', 'year', 'bpm'];
      case 'library_missing_prefix':
        return null;
      case 'library_outside_roots':
        return { count: 0, folder: null };
      case 'fields_set_locked':
        return a.trackIds ? (a.trackIds as number[]).length : 0;
      case 'dupes_ignore':
      case 'dupes_clear_ignores':
        return 0;
      case 'sync_choose_target':
        return TARGET(a.app);
      case 'sync_is_running':
        return false;
      case 'sync_options_get':
        return {
          cuePolicy: 'ifTargetEmpty',
          overflow: 'freeHotSlots',
          protectGrids: true,
          keyFormat: 'camelot',
          tagsTo: 'none',
          excludePrefix: '',
          mirror: false,
        };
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
