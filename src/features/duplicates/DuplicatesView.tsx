import { keepPreviousData, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Check,
  ClipboardCopy,
  Crown,
  Diff,
  EyeOff,
  FolderOpen,
  Lock,
  Merge,
  Play,
  Search,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button, Checkbox, Input, SearchField } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { type Criterion, commands, events, type DupeMember_Serialize as Member } from '../../bindings';
import { Grid, type GridColumn } from '../../components/grid/Grid';
import { toApiError } from '../../lib/api';
import { formatBpm, formatCount, formatDate, formatDuration } from '../../lib/format';
import { formatKey } from '../../lib/keys';
import { usePlayer } from '../player/store';
import { CriteriaList } from './CriteriaList';
import { loadCriteria, loadForm, type ScanForm, saveCriteria, saveForm, toOptions } from './options';
import { ScanPanel } from './ScanPanel';

const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const primary =
  'flex min-h-8 items-center gap-1.5 rounded-md bg-accent px-3 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2 data-[disabled]:opacity-50';
const box =
  'flex h-4 w-4 shrink-0 items-center justify-center rounded-sm border border-border-strong group-data-[selected]:bg-accent group-data-[selected]:text-accent-contrast group-data-[focus-visible]:outline-2 group-data-[focus-visible]:outline-focus';

/** One grid row: a member of a group, with its group's keeper for delta values. */
interface Row {
  group: number;
  member: Member;
  keeper: Member;
  isKeeper: boolean;
  id: number | null;
  /** Can be marked for merging: not the keeper, not in a reference folder. */
  markable: boolean;
}

const MB = 1024 * 1024;
const baseName = (p: string) => p.slice(Math.max(p.lastIndexOf('/'), p.lastIndexOf('\\')) + 1);
const dirName = (p: string) => p.slice(0, Math.max(0, Math.max(p.lastIndexOf('/'), p.lastIndexOf('\\'))));

/** `*` wildcard, case-insensitive, matched anywhere in the path. Blank = no filter. */
function pathFilter(text: string): RegExp | null {
  const q = text.trim();
  if (q === '') {
    return null;
  }
  const source = q
    .split('*')
    .map((s) => s.replace(/[.+?^${}()|[\]\\]/g, '\\$&'))
    .join('.*');
  return new RegExp(source, 'i');
}

/** Rows for the grid: per group the keeper (unless "dupes only") then its duplicates. */
function buildRows(
  groups: { keeper: number; members: Member[] }[],
  overrides: ReadonlyMap<number, number>,
  filter: RegExp | null,
  dupesOnly: boolean,
): { rows: Row[]; groups: number } {
  const rows: Row[] = [];
  let shown = 0;
  groups.forEach((g, gi) => {
    const first = g.members[g.keeper] ?? g.members[0];
    if (!first) {
      return;
    }
    const wanted = overrides.get(gi);
    const keeper = (wanted === undefined ? undefined : g.members.find((m) => m.facts.id === wanted)) ?? first;
    const dupes = g.members
      .filter((m) => m !== keeper)
      .filter((m) => filter === null || filter.test(m.facts.path.replaceAll('\\', '/')));
    if (filter !== null && dupes.length === 0) {
      return;
    }
    shown += 1;
    const make = (member: Member, isKeeper: boolean): Row => ({
      group: gi,
      member,
      keeper,
      isKeeper,
      id: member.facts.id,
      markable: !isKeeper && !member.inReference && member.facts.id !== null,
    });
    if (!dupesOnly) {
      rows.push(make(keeper, true));
    }
    for (const d of dupes) {
      rows.push(make(d, false));
    }
  });
  return { rows, groups: shown };
}

/**
 * Find Duplicates (DD-01..08): scan options, groups with a keeper chosen by ordered criteria,
 * review on the shared grid (dupes only, delta values, path filter), and merge — the keeper
 * inherits playlists, cues, tags and history; the duplicates go to Archive (one undoable action).
 */
export function DuplicatesView() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const fmt = useCallback((n: number) => formatCount(n, locale), [locale]);
  const queryClient = useQueryClient();
  const setStatus = useUi((s) => s.setStatus);
  const setError = useUi((s) => s.setError);
  const [form, setForm] = useState<ScanForm>(loadForm);
  const [criteria, setCriteria] = useState<Criterion[]>(loadCriteria);
  const [scanning, setScanning] = useState(false);
  const [progress, setProgress] = useState('');
  const [scanJob, setScanJob] = useState<number | null>(null);
  const lastBucket = useRef(-1);
  const scanBtnRef = useRef<HTMLButtonElement>(null);
  const [activeIdx, setActiveIdx] = useState(0);
  /** A/B preview pair: A = the group's keeper, B = the duplicate, and which one is loaded. */
  const [ab, setAb] = useState<{ a: Member; b: Member; side: 'A' | 'B' } | null>(null);
  const [filter, setFilter] = useState('');
  const [dupesOnly, setDupesOnly] = useState(false);
  const [delta, setDelta] = useState(false);
  const [ticked, setTicked] = useState<ReadonlySet<number>>(new Set());
  const [overrides, setOverrides] = useState<ReadonlyMap<number, number>>(new Map());
  const [copyCues, setCopyCues] = useState(true);
  const [fillEmptyFields, setFillEmptyFields] = useState(true);
  const filterRef = useRef<HTMLInputElement>(null);
  /** After an action disables or removes the focused control, focus lands somewhere useful (2.4.3). */
  const focusFilter = () =>
    requestAnimationFrame(() => requestAnimationFrame(() => filterRef.current?.focus()));

  const results = useQuery({
    queryKey: ['dupes', 'results', criteria],
    queryFn: () => commands.dupesResults(criteria),
    placeholderData: keepPreviousData,
  });
  const data = results.data;
  // Fresh results: client-side keeper swaps and marks no longer apply.
  // biome-ignore lint/correctness/useExhaustiveDependencies: reset exactly when new results arrive
  useEffect(() => {
    setOverrides(new Map());
    setTicked(new Set());
  }, [data]);

  // Scan progress (the app-level listener announces the outcome).
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void events.jobUpdated
      .listen((e) => {
        const job = e.payload;
        if (job.label !== 'jobs.dupeScan') {
          return;
        }
        const running = job.state === 'queued' || job.state === 'running';
        setScanning(running);
        setScanJob(running ? job.id : null);
        if (!running) {
          lastBucket.current = -1;
          setProgress('');
          if (job.state === 'cancelled') {
            useUi.getState().setStatus(t('dupes.scan.cancelled'));
          }
        } else if (job.total > 0) {
          // The progress text sits in a live region: update it every ~10 % only.
          const bucket = Math.floor((job.done / job.total) * 10);
          if (bucket !== lastBucket.current) {
            lastBucket.current = bucket;
            setProgress(t('dupes.scan.progress', { done: fmt(job.done), total: fmt(job.total) }));
          }
        }
      })
      .then((fn) => {
        unlisten = fn;
      });
    return () => unlisten?.();
  }, [fmt, t]);

  const re = useMemo(() => pathFilter(filter), [filter]);
  const { rows, groups: groupsShown } = useMemo(
    () => buildRows(data?.groups ?? [], overrides, re, dupesOnly),
    [data, overrides, re, dupesOnly],
  );
  const selectedRows = useMemo(
    () => rows.filter((r) => r.markable && r.id !== null && ticked.has(r.id)),
    [rows, ticked],
  );
  const selection = useMemo(
    () => new Set(rows.flatMap((r, i) => (r.id !== null && ticked.has(r.id) && r.markable ? [i] : []))),
    [rows, ticked],
  );
  const onSelectionChange = useCallback(
    (sel: Set<number>) => {
      setTicked((prev) => {
        const next = new Set(prev);
        for (const r of rows) {
          if (r.id !== null) {
            next.delete(r.id);
          }
        }
        for (const i of sel) {
          const r = rows[i];
          if (r?.markable && r.id !== null) {
            next.add(r.id);
          }
        }
        return next;
      });
    },
    [rows],
  );

  const report = (e: unknown) => setError(t(`errors.${toApiError(e).code}`));
  const updateForm = (f: ScanForm) => {
    setForm(f);
    saveForm(f);
  };
  const updateCriteria = (c: Criterion[]) => {
    setCriteria(c);
    saveCriteria(c);
  };

  const scan = () => {
    if (scanning) {
      return;
    }
    setScanning(true);
    setStatus(t('dupes.scan.started'));
    commands.dupesScan(toOptions(form)).then(setScanJob, (e: unknown) => {
      setScanning(false);
      report(e);
    });
  };

  const cancelScan = () => {
    if (scanJob !== null) {
      void commands.jobCancel(scanJob);
    }
    requestAnimationFrame(() => scanBtnRef.current?.focus());
  };

  const trackTitle = (m: Member) => m.facts.title ?? baseName(m.facts.path);

  /** Loads A or B in the player (autoplay) and continues from `positionMs`. */
  const loadSide = (pair: { a: Member; b: Member }, side: 'A' | 'B', positionMs: number | null) => {
    const row = side === 'A' ? pair.a : pair.b;
    const id = row.facts.id;
    if (id === null) {
      return;
    }
    usePlayer.getState().setNowPlaying({
      id,
      title: row.facts.title ?? null,
      artist: row.facts.artist ?? null,
      bpm: row.facts.bpm ?? null,
      art: null,
    });
    commands
      .playerLoad(id, true)
      .then(() => (positionMs !== null && positionMs > 0 ? commands.playerSeek(positionMs) : null))
      .then(() => {
        setAb({ ...pair, side });
        setStatus(t('dupes.preview.playing', { side, title: trackTitle(row) }));
      }, report);
  };
  const focusedRow = rows[activeIdx];
  const canPreview = focusedRow !== undefined && !focusedRow.isKeeper && focusedRow.id !== null;
  const playAB = () => {
    if (focusedRow && canPreview) {
      loadSide({ a: focusedRow.keeper, b: focusedRow.member }, 'A', null);
    }
  };
  const switchAB = () => {
    if (!ab) {
      playAB();
      return;
    }
    loadSide(ab, ab.side === 'A' ? 'B' : 'A', usePlayer.getState().status?.positionMs ?? null);
  };
  const reveal = () => {
    if (focusedRow?.id != null) {
      commands.trackReveal(focusedRow.id).catch(report);
    }
  };
  const copyCsv = () => {
    const esc = (v: string | number) => {
      let s = String(v);
      if (typeof v === 'string' && /^[=+\-@\t\r]/.test(s)) {
        s = `'${s}`;
      }
      return /[",\r\n]/.test(s) ? `"${s.replaceAll('"', '""')}"` : s;
    };
    const header = [
      'group',
      'keeper',
      'match',
      'title',
      'artist',
      'path',
      'format',
      'bitrate',
      'duration',
      'size',
    ].map((k) => t(`dupes.csv.${k}`));
    const lines = rows.map((r) =>
      [
        r.group + 1,
        t(r.isKeeper ? 'dupes.csv.yes' : 'dupes.csv.no'),
        r.isKeeper ? '' : Math.round(r.member.score),
        r.member.facts.title ?? '',
        r.member.facts.artist ?? '',
        r.member.facts.path,
        r.member.facts.format ?? '',
        r.member.facts.bitrate ?? '',
        formatDuration(r.member.facts.durationMs ?? null),
        r.member.facts.fileSize ?? '',
      ]
        .map(esc)
        .join(','),
    );
    const text = [header.map(esc).join(','), ...lines].join('\r\n');
    navigator.clipboard.writeText(text).then(
      () => setStatus(t('dupes.csv.copied', { count: rows.length, formatted: fmt(rows.length) })),
      () => setError(t('dupes.csv.failed')),
    );
  };

  const clearIgnores = () => {
    commands.dupesClearIgnores().then((n) => {
      setStatus(t('dupes.ignoresCleared', { count: n, formatted: fmt(n) }));
      void queryClient.invalidateQueries({ queryKey: ['dupes'] });
    }, report);
  };

  const makeKeeper = () => {
    const next = new Map(overrides);
    for (const r of selectedRows) {
      if (r.id !== null) {
        next.set(r.group, r.id);
      }
    }
    setOverrides(next);
    setTicked(new Set());
    setStatus(
      t('dupes.keeperChanged', {
        count: selectedRows.length,
        formatted: fmt(selectedRows.length),
        files: selectedRows.map((r) => baseName(r.member.facts.path)).join(', '),
      }),
    );
    focusFilter();
  };

  const ignore = () => {
    const pairs = selectedRows.flatMap((r): [number, number][] =>
      r.keeper.facts.id !== null && r.id !== null ? [[r.keeper.facts.id, r.id]] : [],
    );
    commands.dupesIgnore(pairs).then(() => {
      setStatus(t('dupes.ignored', { count: pairs.length, formatted: fmt(pairs.length) }));
      void queryClient.invalidateQueries({ queryKey: ['dupes'] });
      focusFilter();
    }, report);
  };

  const oneMarkPerGroup =
    selectedRows.length > 0 && new Set(selectedRows.map((r) => r.group)).size === selectedRows.length;

  const mergeGroups = useMemo(() => {
    const byGroup = new Map<number, [number, number[]]>();
    for (const r of selectedRows) {
      const k = r.keeper.facts.id;
      if (k === null || r.id === null) {
        continue;
      }
      const entry = byGroup.get(r.group) ?? [k, []];
      entry[1].push(r.id);
      byGroup.set(r.group, entry);
    }
    return [...byGroup.values()];
  }, [selectedRows]);
  const mergeCount = mergeGroups.reduce((n, [, d]) => n + d.length, 0);

  const merge = () => {
    if (mergeCount === 0) {
      return;
    }
    commands.dupesMerge(mergeGroups, { copyCues, fillEmptyFields }).then(() => {
      setStatus(t('dupes.mergeStarted', { count: mergeCount, formatted: fmt(mergeCount) }));
      setTicked(new Set());
      focusFilter();
    }, report);
  };

  const markAll = () => setTicked(new Set(rows.flatMap((r) => (r.markable && r.id !== null ? [r.id] : []))));
  const total = data?.total ?? 0;
  const returned = data?.groups.length ?? 0;
  const scanned = data?.scannedAt != null;

  const columns = useMemo<GridColumn<Row>[]>(() => {
    const text = (id: string, header: string, width: number, get: (m: Member) => string) => ({
      id,
      header,
      width,
      cell: (r: Row) => (
        <Differs
          row={r}
          delta={delta}
          value={get(r.member)}
          keeperValue={get(r.keeper)}
          label={t('dupes.differs')}
        />
      ),
    });
    const num = (
      id: string,
      header: string,
      width: number,
      get: (m: Member) => number | null,
      show: (n: number) => string,
    ): GridColumn<Row> => ({
      id,
      header,
      width,
      align: 'end',
      cell: (r) => {
        const v = get(r.member);
        const k = get(r.keeper);
        const cls = r.isKeeper ? 'font-semibold' : undefined;
        if (v === null) {
          return null;
        }
        if (!delta || r.isKeeper || k === null) {
          return <span className={cls}>{show(v)}</span>;
        }
        const d = v - k;
        return (
          <span>
            <span className="sr-only">{t('dupes.deltaPrefix')} </span>
            {d === 0 ? t('dupes.same') : `${d > 0 ? '+' : '−'}${show(Math.abs(d))}`}
          </span>
        );
      },
    });
    return [
      {
        id: 'mark',
        header: t('dupes.col.mark'),
        width: 56,
        cell: (r) =>
          r.markable ? (
            r.id !== null && ticked.has(r.id) ? (
              <span className="flex items-center">
                <Check aria-hidden="true" size={14} />
                <span className="sr-only">{t('dupes.marked')}</span>
              </span>
            ) : (
              <span className="sr-only">{t('dupes.notMarked')}</span>
            )
          ) : (
            <span className="flex items-center">
              <Lock aria-hidden="true" size={14} />
              <span className="sr-only">{t('dupes.locked')}</span>
            </span>
          ),
      },
      {
        id: 'group',
        header: t('dupes.col.group'),
        width: 64,
        cell: (r) => (
          <span className={r.isKeeper ? 'font-semibold' : undefined}>
            {t('dupes.groupNumber', { n: fmt(r.group + 1) })}
          </span>
        ),
      },
      {
        id: 'match',
        header: t('dupes.col.match'),
        width: 150,
        cell: (r) => (
          <span className="flex items-center gap-1.5">
            {r.isKeeper ? (
              <span className="flex items-center gap-1 rounded-sm border border-border-strong px-1 font-semibold text-xs">
                <Crown aria-hidden="true" size={12} />
                {t('dupes.keeper')}
              </span>
            ) : r.member.inReference ? (
              <span className="flex items-center gap-1 rounded-sm border border-border-strong px-1 text-xs">
                <Lock aria-hidden="true" size={12} />
                {t('dupes.reference')}
              </span>
            ) : null}
            {!r.isKeeper && (
              <span>
                {new Intl.NumberFormat(locale, { style: 'percent' }).format(Math.round(r.member.score) / 100)}
              </span>
            )}
          </span>
        ),
      },
      text('title', t('columns.title'), 200, (m) => m.facts.title ?? ''),
      text('artist', t('columns.artist'), 160, (m) => m.facts.artist ?? ''),
      text('file', t('dupes.col.file'), 220, (m) => baseName(m.facts.path)),
      text('folder', t('columns.folder'), 240, (m) => dirName(m.facts.path)),
      text('format', t('columns.format'), 70, (m) => m.facts.format ?? ''),
      num('bitrate', t('columns.bitrate'), 80, (m) => m.facts.bitrate ?? null, fmt),
      num(
        'duration',
        t('columns.time'),
        80,
        (m) => m.facts.durationMs ?? null,
        (n) => formatDuration(n),
      ),
      num(
        'size',
        t('dupes.col.size'),
        90,
        (m) => m.facts.fileSize ?? null,
        (n) =>
          t('dupes.megabytes', {
            value: new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }).format(n / MB),
          }),
      ),
      num(
        'bpm',
        t('columns.bpm'),
        70,
        (m) => m.facts.bpm ?? null,
        (n) => formatBpm(n, locale),
      ),
      text('key', t('columns.key'), 60, (m) => formatKey(m.facts.keyCamelot)),
      num('cues', t('dupes.col.cues'), 60, (m) => m.facts.cueCount, fmt),
      num('playlists', t('dupes.col.playlists'), 80, (m) => m.facts.playlistCount, fmt),
      {
        id: 'added',
        header: t('columns.added'),
        width: 110,
        cell: (r) => formatDate(r.member.facts.dateAdded, locale),
      },
    ];
  }, [t, fmt, locale, delta, ticked]);

  const getRow = useCallback((i: number) => rows[i], [rows]);
  const noop = useCallback(() => {}, []);

  return (
    <section aria-labelledby="dupes-heading" className="flex h-full min-h-0 flex-col overflow-auto">
      <header className="flex flex-wrap items-center gap-3 px-3 py-2">
        <h1 id="dupes-heading" className="font-semibold text-base">
          {t('nav.duplicates')}
        </h1>
        <p role="status" className="text-fg-muted">
          {results.isLoading
            ? t('app.loading')
            : !scanned
              ? t('dupes.neverScanned')
              : t('dupes.summary', { count: total, formatted: fmt(total) })}
        </p>
        {total > returned && returned > 0 && (
          <p className="text-fg-muted text-xs">
            {t('dupes.firstGroups', { shown: fmt(returned), total: fmt(total) })}
          </p>
        )}
      </header>
      <ScanPanel
        form={form}
        onChange={updateForm}
        onScan={scan}
        scanning={scanning}
        scanRef={scanBtnRef}
        onCancel={cancelScan}
        progress={progress}
        onQuickFixes={() => useUi.getState().setView('quickFixes')}
      />
      <CriteriaList criteria={criteria} onChange={updateCriteria} announce={setStatus} />
      {results.isError && <p className="px-3 text-danger">{t('dupes.loadFailed')}</p>}
      <div className="flex flex-wrap items-center gap-2 border-border border-t px-3 py-2">
        <SearchField
          aria-label={t('dupes.filter')}
          value={filter}
          onChange={setFilter}
          className="flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong bg-bg px-2 focus-within:outline-2 focus-within:outline-focus"
        >
          <Search aria-hidden="true" size={14} className="text-fg-muted" />
          <Input
            ref={filterRef}
            placeholder={t('dupes.filterPlaceholder')}
            className="min-w-48 bg-transparent outline-none"
          />
        </SearchField>
        <Tick selected={dupesOnly} onChange={setDupesOnly}>
          {t('dupes.dupesOnly')}
        </Tick>
        <Tick selected={delta} onChange={setDelta}>
          {t('dupes.delta')}
        </Tick>
        <span className="flex-1" />
        <Button className={btn} isDisabled={rows.length === 0} onPress={markAll}>
          {t('dupes.markAll')}
        </Button>
        <Button className={btn} isDisabled={rows.length === 0} onPress={() => setTicked(new Set())}>
          {t('dupes.markNone')}
        </Button>
        <Button className={btn} isDisabled={!oneMarkPerGroup} onPress={makeKeeper}>
          <Crown aria-hidden="true" size={14} />
          {t('dupes.makeKeeper')}
        </Button>
        <Button className={btn} isDisabled={selectedRows.length === 0} onPress={ignore}>
          <EyeOff aria-hidden="true" size={14} />
          {t('dupes.ignore')}
        </Button>
        <Button className={btn} onPress={clearIgnores}>
          {t('dupes.clearIgnores')}
        </Button>
      </div>
      {selectedRows.length > 0 && !oneMarkPerGroup && (
        <p className="px-3 pb-1 text-fg-muted text-xs">{t('dupes.oneKeeperPerGroup')}</p>
      )}
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2 px-3 pb-2">
        <Tick selected={copyCues} onChange={setCopyCues}>
          {t('dupes.copyCues')}
        </Tick>
        <Tick selected={fillEmptyFields} onChange={setFillEmptyFields}>
          {t('dupes.fillEmpty')}
        </Tick>
        <Button
          className={primary}
          isDisabled={mergeCount === 0}
          onPress={merge}
          aria-describedby="dupes-merge-preview"
        >
          <Merge aria-hidden="true" size={14} />
          {t('dupes.merge', { count: mergeCount, formatted: fmt(mergeCount) })}
        </Button>
        <p id="dupes-merge-preview" className="min-w-0 flex-1 text-fg-muted text-xs">
          {mergeCount === 0
            ? t('dupes.markHint')
            : t('dupes.mergePreview', {
                count: mergeCount,
                formatted: fmt(mergeCount),
                groups: t('dupes.groupCount', {
                  count: mergeGroups.length,
                  formatted: fmt(mergeGroups.length),
                }),
              })}
        </p>
      </div>
      <p className="px-3 pb-1 text-fg-muted text-xs" role="status">
        {rows.length > 0
          ? t('dupes.showing', {
              count: rows.length,
              formatted: fmt(rows.length),
              groups: t('dupes.groupCount', { count: groupsShown, formatted: fmt(groupsShown) }),
              marked: fmt(selectedRows.length),
            })
          : ''}
      </p>
      <div className="flex flex-wrap items-center gap-2 px-3 pb-2">
        <Button className={btn} isDisabled={!canPreview && !ab} onPress={switchAB} aria-keyshortcuts="B">
          <Play aria-hidden="true" size={14} />
          {ab ? t('dupes.preview.switch') : t('dupes.preview.play')}
        </Button>
        <Button className={btn} isDisabled={focusedRow?.id == null} onPress={reveal}>
          <FolderOpen aria-hidden="true" size={14} />
          {t('dupes.reveal')}
        </Button>
        <Button className={btn} isDisabled={rows.length === 0} onPress={copyCsv}>
          <ClipboardCopy aria-hidden="true" size={14} />
          {t('dupes.csv.copy')}
        </Button>
        <p className="min-w-0 flex-1 text-fg-muted text-xs">{t('dupes.preview.hint')}</p>
      </div>
      {/* biome-ignore lint/a11y/noStaticElementInteractions: only listens for the B shortcut bubbling from the grid */}
      {/* biome-ignore lint/a11y/noNoninteractiveElementInteractions: same listener, no semantics of its own */}
      <div
        className="min-h-64 flex-1 border-border border-t"
        onKeyDown={(e) => {
          if (
            e.code === 'KeyB' &&
            !e.ctrlKey &&
            !e.metaKey &&
            !e.altKey &&
            !e.shiftKey &&
            (e.target as HTMLElement).getAttribute('role') === 'grid'
          ) {
            e.preventDefault();
            switchAB();
          }
        }}
      >
        <Grid
          onActiveChange={setActiveIdx}
          label={t('dupes.gridLabel')}
          rowCount={rows.length}
          columns={columns}
          getRow={getRow}
          onRangeChange={noop}
          selectionMode="toggle"
          isRowDisabled={(r) => !r.markable}
          onDisabledPress={() => setStatus(t('dupes.cannotMark'))}
          selection={selection}
          onSelectionChange={onSelectionChange}
          loadingLabel={t('app.loading')}
          resetKey={`${filter}\u0000${dupesOnly}\u0000${data?.scannedAt ?? ''}\u0000${criteria.join()}`}
          empty={
            <p className="px-3 py-4 text-fg-muted">
              {scanned ? t('dupes.none') : t('dupes.neverScannedHint')}
            </p>
          }
        />
      </div>
    </section>
  );
}

function Tick({
  selected,
  onChange,
  children,
}: {
  selected: boolean;
  onChange: (v: boolean) => void;
  children: string;
}) {
  return (
    <Checkbox isSelected={selected} onChange={onChange} className="group flex items-center gap-2">
      <span className={box}>
        <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
      </span>
      {children}
    </Checkbox>
  );
}

/** A text cell; with delta values on, a copy whose value differs from the keeper's gets an icon and text. */
function Differs({
  row,
  delta,
  value,
  keeperValue,
  label,
}: {
  row: Row;
  delta: boolean;
  value: string;
  keeperValue: string;
  label: string;
}) {
  const differs = delta && !row.isKeeper && value !== keeperValue;
  return (
    <span className={`flex min-w-0 items-center gap-1 ${row.isKeeper ? 'font-semibold' : ''}`}>
      {differs && <Diff aria-hidden="true" size={12} className="shrink-0" />}
      <span className="truncate">{value}</span>
      {differs && <span className="sr-only">{label}</span>}
    </span>
  );
}
