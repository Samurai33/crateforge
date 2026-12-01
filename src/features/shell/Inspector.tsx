import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useState } from 'react';
import { Button, FieldError, Input, Label, TextArea, TextField } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import {
  commands,
  type EditField,
  type TrackColor,
  type TrackDetails_Serialize as TrackDetails,
  type TrackRow_Serialize as TrackRow,
} from '../../bindings';
import { toApiError } from '../../lib/api';
import { useArtUrl } from '../../lib/art';
import { formatBpm, formatCount, formatDate, formatDuration } from '../../lib/format';
import { ColorPicker, RatingPicker } from '../edit/quickTags';
import { TagPanel } from '../tags/TagPanel';

/** DOM id of the first editable field; F2 / "Edit track" focuses it. */
export const FIRST_FIELD_ID = 'inspector-field-title';

/** Editable fields, in display order, with the label key and current value. */
const FIELDS: { field: EditField; label: string; value: (d: TrackDetails) => string; wide?: boolean }[] = [
  { field: 'title', label: 'columns.title', value: (d) => d.title ?? '' },
  { field: 'artist', label: 'columns.artist', value: (d) => d.artist ?? '' },
  { field: 'remixer', label: 'fields.remixer', value: (d) => d.remixer ?? '' },
  { field: 'album', label: 'columns.album', value: (d) => d.album ?? '' },
  { field: 'album_artist', label: 'fields.albumArtist', value: (d) => d.albumArtist ?? '' },
  { field: 'label', label: 'columns.label', value: (d) => d.label ?? '' },
  { field: 'genre', label: 'columns.genre', value: (d) => d.genre ?? '' },
  { field: 'composer', label: 'fields.composer', value: (d) => d.composer ?? '' },
  { field: 'grouping', label: 'fields.grouping', value: (d) => d.grouping ?? '' },
  { field: 'year', label: 'columns.year', value: (d) => (d.year === null ? '' : String(d.year)) },
  { field: 'track_no', label: 'fields.trackNo', value: (d) => (d.trackNo === null ? '' : String(d.trackNo)) },
  { field: 'disc_no', label: 'fields.discNo', value: (d) => (d.discNo === null ? '' : String(d.discNo)) },
  { field: 'bpm', label: 'columns.bpm', value: (d) => (d.bpm === null ? '' : String(d.bpm)) },
  { field: 'key', label: 'columns.key', value: (d) => d.key ?? '' },
  { field: 'comment', label: 'fields.comment', value: (d) => d.comment ?? '', wide: true },
];

/**
 * Right panel (LIB-06): the focused track's tags, editable in place (TAG-01), plus file facts.
 * Each field saves on Enter or when focus leaves it; Escape restores it. Every save is undoable.
 */
export function Inspector({
  track,
  count,
  onEdited,
}: {
  track: TrackRow | undefined;
  count: number;
  onEdited: () => void;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const id = track?.id ?? null;
  const details = useQuery({
    queryKey: ['track', id],
    queryFn: () => (id === null ? null : commands.trackDetails(id)),
    enabled: id !== null,
  });
  const d = details.data ?? null;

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
          {count > 1 && <EditMany count={count} locale={locale} />}
          {track.art && <Cover sha={track.art} />}
          {d === null ? (
            <p className="text-fg-muted">{t('app.loading')}</p>
          ) : (
            <>
              <form
                aria-label={t('inspector.tags')}
                className="flex flex-col gap-2"
                onSubmit={(e) => e.preventDefault()}
              >
                {FIELDS.map((f) => (
                  <EditableField
                    key={`${d.id}-${f.field}`}
                    trackId={d.id}
                    field={f.field}
                    label={t(f.label)}
                    value={f.value(d)}
                    multiline={f.wide === true}
                    onEdited={onEdited}
                  />
                ))}
              </form>
              <QuickFields d={d} onEdited={onEdited} />
              <TagPanel trackId={d.id} trackTags={d.tags} onEdited={onEdited} />
              <FileFacts d={d} locale={locale} />
            </>
          )}
        </>
      )}
    </aside>
  );
}

function EditableField({
  trackId,
  field,
  label,
  value,
  multiline,
  onEdited,
}: {
  trackId: number | null;
  field: EditField;
  label: string;
  value: string;
  multiline: boolean;
  onEdited: () => void;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const setStatus = useUi((s) => s.setStatus);
  const [draft, setDraft] = useState(value);
  const [error, setError] = useState<string | undefined>(undefined);

  // A new value from the database (undo, another edit) replaces the draft.
  useEffect(() => {
    setDraft(value);
    setError(undefined);
  }, [value]);

  const save = () => {
    if (trackId === null || draft === value) {
      return;
    }
    commands.trackEdit([trackId], field, draft.trim() === '' ? null : draft).then(
      () => {
        setError(undefined);
        void queryClient.invalidateQueries({ queryKey: ['track', trackId] });
        onEdited();
        setStatus(t('edit.saved', { field: label }));
      },
      (e) => {
        const err = toApiError(e);
        if (err.code === 'invalid_input') {
          setError(t(`edit.invalid.${field}`, { defaultValue: t('edit.invalid.generic') }));
        } else {
          setDraft(value);
          setStatus(t(`errors.${err.code}`));
        }
      },
    );
  };

  const inputClass =
    'w-full min-w-0 rounded-md border border-border-strong bg-bg px-2 py-1 outline-none focus:outline-2 focus:outline-focus data-[invalid]:border-danger';
  return (
    <TextField
      value={draft}
      onChange={(v) => {
        setDraft(v);
        setError(undefined);
      }}
      onBlur={save}
      onKeyDown={(e) => {
        if (e.key === 'Escape' && draft !== value) {
          e.preventDefault();
          setDraft(value);
          setError(undefined);
        } else if (e.key === 'Enter' && !multiline) {
          e.preventDefault();
          save();
        }
      }}
      isInvalid={error !== undefined}
      className="flex flex-col gap-0.5"
    >
      <Label className="text-fg-muted text-xs">{label}</Label>
      {multiline ? (
        <TextArea rows={3} className={inputClass} />
      ) : (
        <Input id={field === 'title' ? FIRST_FIELD_ID : undefined} className={inputClass} />
      )}
      <FieldError className="text-danger text-xs">{error}</FieldError>
    </TextField>
  );
}

/** Read-only file facts. */
function FileFacts({ d, locale }: { d: TrackDetails; locale: string }) {
  const { t } = useTranslation();
  const kb = (bytes: number | null) =>
    bytes === null
      ? null
      : new Intl.NumberFormat(locale, { style: 'unit', unit: 'megabyte', maximumFractionDigits: 1 }).format(
          bytes / 1_000_000,
        );
  const facts: [string, string | number | null][] = [
    ['columns.time', formatDuration(d.durationMs)],
    ['columns.format', d.format],
    ['columns.bitrate', d.bitrate],
    ['fields.sampleRate', d.sampleRate],
    ['fields.size', kb(d.fileSize)],
    ['columns.bpm', formatBpm(d.bpm, locale)],
    ['fields.keyOpen', d.keyOpen],
    ['fields.keyMusical', d.keyMusical],
    ['columns.added', formatDate(d.dateAdded, locale)],
    ['fields.path', d.path],
  ];
  return (
    <section aria-labelledby="inspector-file" className="mt-4">
      <h3 id="inspector-file" className="mb-2 font-semibold">
        {t('inspector.file')}
      </h3>
      {d.missing && <p className="mb-2 text-danger">{t('library.missing')}</p>}
      <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5">
        {facts.map(([key, value]) => (
          <div key={key} className="contents">
            <dt className="text-fg-muted">{t(key)}</dt>
            <dd className="m-0 break-words">
              {value === null || value === '' ? t('inspector.none') : value}
            </dd>
          </div>
        ))}
      </dl>
    </section>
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

/** Several tracks selected: the form shows the focused one; bulk edit acts on all of them. */
function EditMany({ count, locale }: { count: number; locale: string }) {
  const { t } = useTranslation();
  const setDialog = useUi((s) => s.setDialog);
  const formatted = formatCount(count, locale);
  return (
    <div className="mb-3 flex flex-col items-start gap-2">
      <p className="text-fg-muted">{t('inspector.multi', { count, formatted })}</p>
      <Button
        onPress={() => setDialog('bulkEdit')}
        className="min-h-8 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface-raised data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
      >
        {t('inspector.editMany', { count, formatted })}
      </Button>
    </div>
  );
}

/** Rating and color of the focused track; each change is one undo step. */
function QuickFields({ d, onEdited }: { d: TrackDetails; onEdited: () => void }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const setStatus = useUi((s) => s.setStatus);
  const save = (field: EditField, value: string | null) => {
    if (d.id === null) {
      return;
    }
    commands.trackEdit([d.id], field, value).then(
      () => {
        void queryClient.invalidateQueries({ queryKey: ['track', d.id] });
        onEdited();
      },
      (e) => setStatus(t(`errors.${toApiError(e).code}`)),
    );
  };
  return (
    <div className="mt-3 flex flex-col gap-3">
      <RatingPicker value={d.rating ?? 0} onChange={(n) => save('rating', n === 0 ? null : String(n))} />
      <ColorPicker value={d.color} onChange={(c: TrackColor | null) => save('color', c)} />
    </div>
  );
}
