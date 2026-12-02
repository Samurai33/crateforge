import type { TFunction } from 'i18next';
import type { TrackField } from '../../bindings';

/** i18n key of every track field's label (same words as the grid columns and the inspector). */
export const TRACK_FIELD_KEY: Record<TrackField, string> = {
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
  key_camelot: 'columns.key',
  key_open: 'fields.keyOpen',
  key_musical: 'fields.keyMusical',
  energy: 'fields.energy',
  rating: 'columns.rating',
  color: 'fields.color',
  path: 'fields.path',
  missing: 'notifications.field.missing',
  incoming: 'notifications.field.incoming',
  date_added: 'columns.added',
  date_archived: 'fields.dateArchived',
  play_count: 'columns.plays',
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
  duration_ms: 'columns.time',
};

/** A track column name (as stored in the history) as a translated label; unknown names show as is. */
export function fieldLabel(t: TFunction, column: string): string {
  const key = (TRACK_FIELD_KEY as Record<string, string | undefined>)[column];
  return key ? t(key) : column;
}

/** Label of an undo batch. `history.reloadTags:<column>` carries the reloaded field after the colon. */
export function batchLabel(t: TFunction, label: string): string {
  const at = label.indexOf(':');
  if (at > 0) {
    return t(label.slice(0, at), { field: fieldLabel(t, label.slice(at + 1)), defaultValue: label });
  }
  return t(label, { defaultValue: label });
}
