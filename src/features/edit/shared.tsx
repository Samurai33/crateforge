import { Lock } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import {
  type BulkPreview_Serialize as BulkPreview,
  commands,
  type EditField,
  type TrackField,
} from '../../bindings';
import { formatCount } from '../../lib/format';
import { sourceOf } from '../library/useTrackWindow';

/** i18n key of each editable field's label (same labels as the grid and inspector). */
export const FIELD_LABEL: Record<EditField, string> = {
  title: 'columns.title',
  artist: 'columns.artist',
  remixer: 'fields.remixer',
  album: 'columns.album',
  album_artist: 'fields.albumArtist',
  label: 'columns.label',
  genre: 'columns.genre',
  composer: 'fields.composer',
  grouping: 'fields.grouping',
  comment: 'fields.comment',
  year: 'columns.year',
  track_no: 'fields.trackNo',
  disc_no: 'fields.discNo',
  bpm: 'columns.bpm',
  key: 'columns.key',
  rating: 'columns.rating',
  energy: 'fields.energy',
  color: 'fields.color',
  mix: 'fields.mix',
  producer: 'fields.producer',
  lyricist: 'fields.lyricist',
  publisher: 'fields.publisher',
  comment2: 'fields.comment2',
  extra1: 'fields.extra1',
  extra2: 'fields.extra2',
  danceability: 'fields.danceability',
  popularity: 'fields.popularity',
  happiness: 'fields.happiness',
};

/** Text fields (support prepend / append / find & replace). */
export const TEXT_FIELDS: EditField[] = [
  'title',
  'artist',
  'remixer',
  'album',
  'album_artist',
  'label',
  'genre',
  'composer',
  'grouping',
  'comment',
  'mix',
  'producer',
  'lyricist',
  'publisher',
  'comment2',
  'extra1',
  'extra2',
];

/** Every field a lock can cover, in display order (the "Lock fields…" dialog). */
export const LOCKABLE_FIELDS: EditField[] = [
  'title',
  'artist',
  'remixer',
  'album',
  'album_artist',
  'label',
  'genre',
  'composer',
  'grouping',
  'comment',
  'year',
  'track_no',
  'disc_no',
  'bpm',
  'key',
  'rating',
  'energy',
  'color',
  ...TEXT_FIELDS.slice(10),
  'danceability',
  'popularity',
  'happiness',
];

/** The `track` column that holds an editable field's lock (SAFE-08). */
export function trackFieldOf(field: EditField): TrackField {
  return field === 'key' ? 'key_camelot' : field;
}

/** "n locked values will be skipped" with a lock icon; nothing when `count` is 0 (SAFE-08). */
export function LockedNote({ count }: { count: number }) {
  const { t, i18n } = useTranslation();
  if (count <= 0) {
    return null;
  }
  return (
    <p className="flex items-center gap-1.5 text-fg-muted text-xs">
      <Lock aria-hidden="true" size={12} className="shrink-0" />
      {t('locks.skipped', { count, formatted: formatCount(count, i18n.resolvedLanguage ?? 'en') })}
    </p>
  );
}

/** Sorted positions → `[start, end)` ranges (a select-all of 100k rows is one range). */
export function toRanges(positions: number[]): [number, number][] {
  const sorted = [...positions].sort((a, b) => a - b);
  const out: [number, number][] = [];
  for (const p of sorted) {
    const last = out[out.length - 1];
    if (last && p === last[1]) {
      last[1] = p + 1;
    } else if (!last || p > last[1]) {
      out.push([p, p + 1]);
    }
  }
  return out;
}

/** Track ids of the selection, or of the whole current list when `allIfNone` and nothing is selected. */
export async function targetIds(allIfNone: boolean): Promise<number[]> {
  const { selection, listTotal, search, sort, listId } = useUi.getState();
  const ranges: [number, number][] =
    selection.length > 0 ? toRanges(selection) : allIfNone && listTotal > 0 ? [[0, listTotal]] : [];
  if (ranges.length === 0) {
    return [];
  }
  const ids = await commands.libraryTrackIds(
    { offset: 0, limit: 1, sort, search: search.trim() === '' ? null : search, source: sourceOf(listId) },
    ranges,
  );
  return ids.filter((id): id is number => id !== null);
}

/** "12 changes on 8 tracks", or "Nothing would change." */
function usePreviewSummary(preview: BulkPreview | null): string {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  if (preview === null) {
    return '';
  }
  if (preview.changes === 0) {
    return t('edit.preview.none');
  }
  return t('edit.preview.summary', {
    count: preview.tracks,
    formatted: formatCount(preview.tracks, locale),
    changes: t('edit.preview.changes', {
      count: preview.changes,
      formatted: formatCount(preview.changes, locale),
    }),
  });
}

/** Announces the preview's summary (the region exists before the preview does, so it's read). */
export function PreviewStatus({ preview }: { preview: BulkPreview | null }) {
  const summary = usePreviewSummary(preview);
  return (
    <p role="status" className="sr-only">
      {summary}
    </p>
  );
}

/** The summary + the first changes, old → new. Bounded (≤ 200 rows from Rust). */
export function PreviewList({ preview }: { preview: BulkPreview }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const summary = usePreviewSummary(preview);
  const none = t('inspector.none');
  return (
    <section aria-labelledby="bulk-preview" className="flex min-h-0 flex-col gap-2">
      <h3 id="bulk-preview" className="font-semibold">
        {summary}
      </h3>
      {preview.sample.length > 0 && (
        <ul className="max-h-64 overflow-auto rounded-md border border-border">
          {preview.sample.map((c) => (
            <li key={`${c.trackId}-${c.field}`} className="border-border border-b px-2 py-1 last:border-b-0">
              <p className="truncate text-fg-muted text-xs">
                {t('edit.preview.row', { title: c.title ?? none, field: t(FIELD_LABEL[c.field]) })}
              </p>
              <p className="break-words">
                {t('edit.preview.change', { old: c.old ?? none, new: c.new ?? none })}
              </p>
            </li>
          ))}
        </ul>
      )}
      <LockedNote count={preview.lockedSkipped} />
      {preview.changes > preview.sample.length && (
        <p className="text-fg-muted text-xs">
          {t('edit.preview.more', {
            formatted: formatCount(preview.changes - preview.sample.length, locale),
          })}
        </p>
      )}
    </section>
  );
}
