import { useTranslation } from 'react-i18next';
import type { TrackRow_Serialize as TrackRow } from '../../bindings';
import { useArtUrl } from '../../lib/art';
import { formatBpm, formatCount, formatDate, formatDuration } from '../../lib/format';

/** Right panel with the selected track's details (LIB-06; editing arrives in E06). */
export function Inspector({ track, count }: { track: TrackRow | undefined; count: number }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const fields: [string, string | number | null][] = track
    ? [
        ['columns.title', track.title],
        ['columns.artist', track.artist],
        ['columns.album', track.album],
        ['columns.genre', track.genre],
        ['columns.label', track.label],
        ['columns.bpm', formatBpm(track.bpm, locale)],
        ['columns.key', track.key],
        ['columns.time', formatDuration(track.durationMs)],
        ['columns.year', track.year],
        ['columns.bitrate', track.bitrate],
        ['columns.format', track.format],
        ['columns.added', formatDate(track.dateAdded, locale)],
      ]
    : [];
  return (
    <aside
      aria-labelledby="inspector-heading"
      className="h-full overflow-auto border-border border-l bg-surface p-3"
    >
      <h2 id="inspector-heading" className="mb-3 font-semibold">
        {t('inspector.title')}
      </h2>
      {track === undefined ? (
        <p className="text-fg-muted">{t('inspector.empty')}</p>
      ) : (
        <>
          {count > 1 && (
            <p className="mb-2 text-fg-muted">
              {t('inspector.multi', { count, formatted: formatCount(count, locale) })}
            </p>
          )}
          {track.art && <Cover sha={track.art} />}
          <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5">
            {fields.map(([key, value]) => (
              <div key={key} className="contents">
                <dt className="text-fg-muted">{t(key)}</dt>
                <dd className="m-0 break-words">
                  {value === null || value === '' ? t('inspector.none') : value}
                </dd>
              </div>
            ))}
          </dl>
        </>
      )}
    </aside>
  );
}

/** Album art (decorative: the album name is listed below). Hidden if the cache file is gone. */
function Cover({ sha }: { sha: string }) {
  const url = useArtUrl(sha);
  if (!url) {
    return null;
  }
  return (
    <img
      src={url}
      alt=""
      width={160}
      height={160}
      className="mb-3 aspect-square w-40 rounded-md border border-border object-cover"
    />
  );
}
