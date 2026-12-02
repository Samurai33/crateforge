import {
  AlertTriangle,
  Archive,
  AudioWaveform,
  CircleCheck,
  CircleDashed,
  FileWarning,
  Link2,
  Star,
} from 'lucide-react';
import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import type { ColumnLayout, EditField, TrackRow_Serialize as TrackRow } from '../../bindings';
import type { GridColumn } from '../../components/grid/Grid';
import { ColorLabel } from '../../lib/colors';
import { formatBpm, formatCount, formatDate, formatDuration } from '../../lib/format';
import { highlight, NO_TERMS } from '../../lib/highlight';
import { formatKey, isCompatibleKey } from '../../lib/keys';
import { TagChips } from '../tags/TagChips';

/** A grid column plus what the library needs to know about it. */
export interface LibraryColumn extends GridColumn<TrackRow> {
  /** Off until the user turns it on (column chooser). */
  hiddenByDefault?: boolean;
  /** Field written by in-place editing (F2). */
  editField?: EditField;
}

const str = (v: number | null) => (v === null ? '' : String(v));

/** What cells show beyond the row itself: search matches (LIB-18) and the loaded track's key. */
export interface CellContext {
  /** Folded free-text search terms to mark in text cells. */
  terms: readonly string[];
  /** Camelot key of the track loaded in the player, if any. */
  playingKey: string | null;
  mixing: 'harmonic' | 'fuzzy';
}
const NO_CONTEXT: CellContext = { terms: NO_TERMS, playingKey: null, mixing: 'harmonic' };

/** Every column the track grid offers (LIB-02), in default order. Ids match `TrackColumn`. */
export function useColumnCatalog(ctx: CellContext = NO_CONTEXT): LibraryColumn[] {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const { terms, playingKey, mixing } = ctx;
  return useMemo<LibraryColumn[]>(() => {
    const text = (
      id: string,
      label: string,
      width: number,
      get: (r: TrackRow) => string | null,
      editField?: EditField,
      hiddenByDefault?: boolean,
    ): LibraryColumn => ({
      id,
      header: t(label),
      width,
      sortable: true,
      cell: (r) => highlight(get(r), terms),
      ...(editField ? { editField, edit: (r: TrackRow) => get(r) ?? '' } : {}),
      ...(hiddenByDefault ? { hiddenByDefault } : {}),
    });
    const mb = (bytes: number | null) =>
      bytes === null
        ? ''
        : new Intl.NumberFormat(locale, { style: 'unit', unit: 'megabyte', maximumFractionDigits: 1 }).format(
            bytes / 1_000_000,
          );
    const score = (id: string, label: string, get: (r: TrackRow) => number | null): LibraryColumn => ({
      id,
      header: t(label),
      width: 80,
      align: 'end',
      sortable: true,
      hiddenByDefault: true,
      editField: id as EditField,
      edit: (r) => str(get(r)),
      cell: (r) => get(r),
    });
    return [
      {
        id: 'title',
        header: t('columns.title'),
        width: 280,
        sortable: true,
        editField: 'title',
        edit: (r) => r.title ?? '',
        cell: (r) =>
          r.missing ? (
            <span className="flex items-center gap-1">
              <AlertTriangle
                role="img"
                aria-label={t('library.missing')}
                size={12}
                className="shrink-0 text-danger"
              />
              {highlight(r.title, terms)}
            </span>
          ) : (
            highlight(r.title, terms)
          ),
      },
      text('artist', 'columns.artist', 200, (r) => r.artist, 'artist'),
      {
        id: 'bpm',
        header: t('columns.bpm'),
        width: 72,
        align: 'end',
        sortable: true,
        editField: 'bpm',
        edit: (r) => str(r.bpm),
        cell: (r) => formatBpm(r.bpm, locale),
      },
      {
        id: 'key',
        header: t('columns.key'),
        width: 72,
        sortable: true,
        editField: 'key',
        edit: (r) => formatKey(r.key),
        cell: (r) =>
          playingKey !== null && isCompatibleKey(playingKey, r.key, mixing) ? (
            <span className="inline-flex items-center gap-1 rounded-full border border-border-strong px-1.5">
              <Link2 aria-hidden="true" size={10} className="shrink-0" />
              {formatKey(r.key)}
              <span className="sr-only">{t('library.compatibleKey')}</span>
            </span>
          ) : (
            formatKey(r.key)
          ),
      },
      {
        id: 'duration',
        header: t('columns.time'),
        width: 64,
        align: 'end',
        sortable: true,
        cell: (r) => formatDuration(r.durationMs),
      },
      text('genre', 'columns.genre', 140, (r) => r.genre, 'genre'),
      text('album', 'columns.album', 180, (r) => r.album, 'album'),
      text('label', 'columns.label', 150, (r) => r.label, 'label'),
      {
        id: 'year',
        header: t('columns.year'),
        width: 60,
        align: 'end',
        sortable: true,
        editField: 'year',
        edit: (r) => str(r.year),
        cell: (r) => r.year,
      },
      {
        id: 'rating',
        header: t('columns.rating'),
        width: 86,
        sortable: true,
        cell: (r) =>
          r.rating ? <Stars count={r.rating} label={t('rating.stars', { count: r.rating })} /> : '',
      },
      {
        id: 'tags',
        header: t('columns.tags'),
        width: 180,
        cell: (r) => (r.tags.length > 0 ? <TagChips tags={r.tags} /> : ''),
      },
      {
        id: 'color',
        header: t('columns.color'),
        width: 96,
        cell: (r) => (r.color ? <ColorLabel color={r.color} /> : ''),
      },
      {
        id: 'bitrate',
        header: t('columns.bitrate'),
        width: 76,
        align: 'end',
        sortable: true,
        cell: (r) => r.bitrate,
      },
      { id: 'format', header: t('columns.format'), width: 70, sortable: true, cell: (r) => r.format },
      {
        id: 'date_added',
        header: t('columns.added'),
        width: 120,
        sortable: true,
        cell: (r) => formatDate(r.dateAdded, locale),
      },
      text('remixer', 'fields.remixer', 150, (r) => r.remixer, 'remixer', true),
      text('album_artist', 'fields.albumArtist', 150, (r) => r.albumArtist, 'album_artist', true),
      text('composer', 'fields.composer', 150, (r) => r.composer, 'composer', true),
      text('grouping', 'fields.grouping', 120, (r) => r.grouping, 'grouping', true),
      text('comment', 'fields.comment', 200, (r) => r.comment, 'comment', true),
      {
        id: 'track_no',
        header: t('fields.trackNo'),
        width: 60,
        align: 'end',
        sortable: true,
        hiddenByDefault: true,
        editField: 'track_no',
        edit: (r) => str(r.trackNo),
        cell: (r) => r.trackNo,
      },
      {
        id: 'energy',
        header: t('fields.energy'),
        width: 64,
        align: 'end',
        sortable: true,
        hiddenByDefault: true,
        cell: (r) => r.energy,
      },
      {
        id: 'sample_rate',
        header: t('fields.sampleRate'),
        width: 90,
        align: 'end',
        sortable: true,
        hiddenByDefault: true,
        cell: (r) => (r.sampleRate === null ? '' : formatCount(r.sampleRate, locale)),
      },
      {
        id: 'size',
        header: t('fields.size'),
        width: 80,
        align: 'end',
        sortable: true,
        hiddenByDefault: true,
        cell: (r) => mb(r.fileSize),
      },
      {
        id: 'path',
        header: t('fields.path'),
        width: 300,
        sortable: true,
        hiddenByDefault: true,
        cell: (r) => <span title={r.path}>{r.path}</span>,
      },
      {
        id: 'folder',
        header: t('columns.folder'),
        width: 200,
        hiddenByDefault: true,
        cell: (r) =>
          r.path
            .slice(0, Math.max(0, r.path.lastIndexOf('/')))
            .split('/')
            .pop() ?? '',
      },
      {
        id: 'extension',
        header: t('columns.extension'),
        width: 70,
        hiddenByDefault: true,
        cell: (r) => {
          const name = r.path.split('/').pop() ?? '';
          return name.includes('.') ? (name.split('.').pop() ?? '').toLowerCase() : '';
        },
      },
      {
        id: 'date_modified',
        header: t('columns.modified'),
        width: 120,
        sortable: true,
        hiddenByDefault: true,
        cell: (r) => formatDate(r.dateModified, locale),
      },
      text('mix', 'fields.mix', 140, (r) => r.mix, 'mix', true),
      text('producer', 'fields.producer', 150, (r) => r.producer, 'producer', true),
      text('lyricist', 'fields.lyricist', 150, (r) => r.lyricist, 'lyricist', true),
      text('publisher', 'fields.publisher', 150, (r) => r.publisher, 'publisher', true),
      text('comment2', 'fields.comment2', 200, (r) => r.comment2, 'comment2', true),
      text('extra1', 'fields.extra1', 140, (r) => r.extra1, 'extra1', true),
      text('extra2', 'fields.extra2', 140, (r) => r.extra2, 'extra2', true),
      score('danceability', 'fields.danceability', (r) => r.danceability),
      score('popularity', 'fields.popularity', (r) => r.popularity),
      score('happiness', 'fields.happiness', (r) => r.happiness),
      {
        id: 'date_archived',
        header: t('fields.dateArchived'),
        width: 120,
        sortable: true,
        hiddenByDefault: true,
        cell: (r) => formatDate(r.dateArchived, locale),
      },
      {
        id: 'analyzed',
        header: t('columns.analysis'),
        width: 72,
        sortable: true,
        cell: (r) => {
          const label = t(r.analyzed ? 'status.analyzed' : 'status.notAnalyzed');
          const Icon = r.analyzed ? AudioWaveform : CircleDashed;
          return <StatusIcon icon={Icon} label={label} />;
        },
      },
      {
        id: 'file_status',
        header: t('columns.fileStatus'),
        width: 72,
        sortable: true,
        cell: (r) => {
          const state = fileState(r);
          const Icon = FILE_ICON[state];
          return (
            <StatusIcon
              icon={Icon}
              label={t(`status.file.${state}`)}
              className={state === 'missing' || state === 'broken' ? 'text-danger' : undefined}
            />
          );
        },
      },
      {
        id: 'play_count',
        header: t('columns.plays'),
        width: 64,
        align: 'end',
        sortable: true,
        hiddenByDefault: true,
        cell: (r) => r.playCount,
      },
      {
        id: 'last_played',
        header: t('columns.lastPlayed'),
        width: 120,
        sortable: true,
        hiddenByDefault: true,
        cell: (r) => formatDate(r.lastPlayed, locale),
      },
    ];
  }, [t, locale, terms, playingKey, mixing]);
}

/** The layout's order (unknown ids dropped, new columns appended) and hidden set. */
export function resolvedLayout(
  catalog: LibraryColumn[],
  layout: ColumnLayout,
): { order: string[]; hidden: Set<string> } {
  if (layout.order.length === 0) {
    return {
      order: catalog.map((c) => c.id),
      hidden: new Set(catalog.filter((c) => c.hiddenByDefault).map((c) => c.id)),
    };
  }
  const known = new Set(catalog.map((c) => c.id));
  const order = layout.order.filter((id) => known.has(id));
  for (const c of catalog) {
    if (!order.includes(c.id)) {
      order.push(c.id);
    }
  }
  return { order, hidden: new Set(layout.hidden.filter((id) => known.has(id))) };
}

/** Visible columns in layout order with the layout's widths. */
export function visibleColumns(catalog: LibraryColumn[], layout: ColumnLayout): LibraryColumn[] {
  const { order, hidden } = resolvedLayout(catalog, layout);
  const widths = new Map(layout.widths);
  return order
    .filter((id) => !hidden.has(id))
    .map((id) => catalog.find((c) => c.id === id))
    .filter((c): c is LibraryColumn => c !== undefined)
    .map((c) => ({ ...c, width: widths.get(c.id) ?? c.width }));
}

/** Filled stars for a rating; the text equivalent is for assistive tech (icons are hidden). */
function Stars({ count, label }: { count: number; label: string }) {
  return (
    <span className="inline-flex items-center">
      {Array.from({ length: count }, (_, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: fixed-length decorative icons
        <Star key={i} aria-hidden="true" size={11} className="fill-current" />
      ))}
      <span className="sr-only">{label}</span>
    </span>
  );
}

type FileState = 'ok' | 'missing' | 'archived' | 'broken';
const FILE_ICON = {
  ok: CircleCheck,
  missing: AlertTriangle,
  archived: Archive,
  broken: FileWarning,
} as const;

/** Worst state first: missing, then archived, then a failed decode check (LIB-18). */
function fileState(r: TrackRow): FileState {
  if (r.missing) {
    return 'missing';
  }
  if (r.dateArchived !== null) {
    return 'archived';
  }
  if (r.checkStatus !== null && r.checkStatus !== 'ok') {
    return 'broken';
  }
  return 'ok';
}

/** An icon plus its text (visually hidden, and the tooltip): the icon is never the only signal. */
function StatusIcon({
  icon: Icon,
  label,
  className,
}: {
  icon: typeof Star;
  label: string;
  className?: string | undefined;
}) {
  return (
    <span title={label} className={`inline-flex items-center ${className ?? ''}`}>
      <Icon aria-hidden="true" size={14} />
      <span className="sr-only">{label}</span>
    </span>
  );
}
