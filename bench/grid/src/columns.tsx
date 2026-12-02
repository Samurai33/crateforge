import { AlertTriangle, Link2, Star } from 'lucide-react';
import type { TrackRow_Serialize as TrackRow } from '../../../src/bindings';
import type { GridColumn } from '../../../src/components/grid/Grid';
import { formatBpm, formatDate, formatDuration } from '../../../src/lib/format';
import { highlight, NO_TERMS } from '../../../src/lib/highlight';
import { formatKey } from '../../../src/lib/keys';

const LOCALE = 'en';
const MISSING = 'Missing';
/** Every Nth key is drawn as a "compatible key" pill, like the player's harmonic highlight. */
const PILL_EVERY = 5;

const text = (
  id: string,
  header: string,
  width: number,
  get: (r: TrackRow) => string | null,
): GridColumn<TrackRow> => ({
  id,
  header,
  width,
  sortable: true,
  cell: (r) => highlight(get(r), NO_TERMS),
});

const num = (
  id: string,
  header: string,
  width: number,
  get: (r: TrackRow) => number | null,
): GridColumn<TrackRow> => ({ id, header, width, align: 'end', sortable: true, cell: (r) => get(r) });

/**
 * Representative of the app's default track columns (`useColumnCatalog`): the same cell shapes
 * (icon + highlighted text, pill with icon, numeric, formatted dates) and real format helpers,
 * without the i18n/bindings hooks the catalog needs. 12 columns, ~1.4k px wide.
 */
export const COLUMNS: readonly GridColumn<TrackRow>[] = [
  {
    id: 'title',
    header: 'Title',
    width: 280,
    sortable: true,
    edit: (r) => r.title ?? '',
    cell: (r) =>
      r.missing ? (
        <span className="flex items-center gap-1">
          <AlertTriangle role="img" aria-label={MISSING} size={12} className="shrink-0 text-danger" />
          {highlight(r.title, NO_TERMS)}
        </span>
      ) : (
        highlight(r.title, NO_TERMS)
      ),
  },
  text('artist', 'Artist', 200, (r) => r.artist),
  {
    id: 'bpm',
    header: 'BPM',
    width: 72,
    align: 'end',
    sortable: true,
    cell: (r) => formatBpm(r.bpm, LOCALE),
  },
  {
    id: 'key',
    header: 'Key',
    width: 72,
    sortable: true,
    cell: (r) =>
      r.id !== null && r.id % PILL_EVERY === 0 ? (
        <span className="inline-flex items-center gap-1 rounded-full border border-border-strong px-1.5">
          <Link2 aria-hidden="true" size={10} className="shrink-0" />
          {formatKey(r.key)}
        </span>
      ) : (
        formatKey(r.key)
      ),
  },
  {
    id: 'duration',
    header: 'Time',
    width: 64,
    align: 'end',
    sortable: true,
    cell: (r) => formatDuration(r.durationMs),
  },
  text('genre', 'Genre', 140, (r) => r.genre),
  text('album', 'Album', 180, (r) => r.album),
  text('label', 'Label', 140, (r) => r.label),
  num('year', 'Year', 64, (r) => r.year),
  {
    id: 'rating',
    header: 'Rating',
    width: 90,
    sortable: true,
    cell: (r) => (
      <span className="inline-flex items-center gap-0.5">
        <Star aria-hidden="true" size={12} className="shrink-0" />
        {r.rating}
      </span>
    ),
  },
  text('format', 'Format', 72, (r) => r.format),
  {
    id: 'dateAdded',
    header: 'Added',
    width: 110,
    sortable: true,
    cell: (r) => formatDate(r.dateAdded, LOCALE),
  },
];
