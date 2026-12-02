import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Lock, LockOpen } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import {
  Button,
  FieldError,
  Input,
  Label,
  Tab,
  TabList,
  TabPanel,
  Tabs,
  Text,
  TextArea,
  TextField,
  ToggleButton,
} from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { type InspectorTab, useUi } from '../../app/store';
import {
  commands,
  type EditField,
  type FieldMetaInfo,
  type TrackColor,
  type TrackDetails_Serialize as TrackDetails,
  type TrackRow_Serialize as TrackRow,
} from '../../bindings';
import { toApiError } from '../../lib/api';
import { useArtUrl } from '../../lib/art';
import { formatBpm, formatCount, formatDate, formatDuration } from '../../lib/format';
import { ColorPicker, RatingPicker } from '../edit/quickTags';
import { trackFieldOf } from '../edit/shared';
import { announceBatch } from '../notifications/api';
import { TagPanel } from '../tags/TagPanel';

const INSPECTOR_TABS: InspectorTab[] = ['tags', 'file', 'cues', 'playlists', 'history', 'sync'];

/** DOM id of the first editable field; F2 / "Edit track" focuses it. */
export const FIRST_FIELD_ID = 'inspector-field-title';

/** Editable fields, in display order, with the label key and current value. */
interface FieldDef {
  field: EditField;
  label: string;
  value: (d: TrackDetails) => string;
  wide?: boolean;
}

const FIELDS: FieldDef[] = [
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

const score = (n: number | null) => (n === null ? '' : String(n));

/** LIB-17 extra fields, shown under their own heading. */
const EXTRA_FIELDS: FieldDef[] = [
  { field: 'mix', label: 'fields.mix', value: (d) => d.mix ?? '' },
  { field: 'producer', label: 'fields.producer', value: (d) => d.producer ?? '' },
  { field: 'lyricist', label: 'fields.lyricist', value: (d) => d.lyricist ?? '' },
  { field: 'publisher', label: 'fields.publisher', value: (d) => d.publisher ?? '' },
  { field: 'comment2', label: 'fields.comment2', value: (d) => d.comment2 ?? '', wide: true },
  { field: 'extra1', label: 'fields.extra1', value: (d) => d.extra1 ?? '' },
  { field: 'extra2', label: 'fields.extra2', value: (d) => d.extra2 ?? '' },
  { field: 'danceability', label: 'fields.danceability', value: (d) => score(d.danceability) },
  { field: 'popularity', label: 'fields.popularity', value: (d) => score(d.popularity) },
  { field: 'happiness', label: 'fields.happiness', value: (d) => score(d.happiness) },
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
  const tab = useUi((s) => s.inspectorTab);
  const setTab = useUi((s) => s.setInspectorTab);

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
            <Tabs
              selectedKey={tab}
              onSelectionChange={(k) => setTab(k as InspectorTab)}
              className="flex flex-col gap-3"
            >
              <TabList
                aria-label={t('inspector.tabs')}
                className="flex flex-wrap gap-1 border-border border-b pb-1"
              >
                {INSPECTOR_TABS.map((k) => (
                  <Tab
                    key={k}
                    id={k}
                    className="cursor-default rounded-md px-2 py-1 text-fg-muted outline-none data-[hovered]:text-fg data-[selected]:bg-selection data-[selected]:font-semibold data-[selected]:text-selection-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
                  >
                    {t(`inspector.tab.${k}`)}
                  </Tab>
                ))}
              </TabList>
              <TabPanel id="tags" className="outline-none">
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
                      meta={d.fieldMeta.find((m) => m.field === trackFieldOf(f.field))}
                      onEdited={onEdited}
                    />
                  ))}
                  <h3 className="mt-2 border-border border-t pt-2 font-semibold text-fg-muted text-xs">
                    {t('inspector.extra')}
                  </h3>
                  {EXTRA_FIELDS.map((f) => (
                    <EditableField
                      key={`${d.id}-${f.field}`}
                      trackId={d.id}
                      field={f.field}
                      label={t(f.label)}
                      value={f.value(d)}
                      multiline={f.wide === true}
                      meta={d.fieldMeta.find((m) => m.field === trackFieldOf(f.field))}
                      onEdited={onEdited}
                    />
                  ))}
                </form>
                <QuickFields key={d.id} d={d} onEdited={onEdited} />
                <TagPanel trackId={d.id} trackTags={d.tags} onEdited={onEdited} />
              </TabPanel>
              <TabPanel id="file" className="outline-none">
                <FileFacts d={d} locale={locale} />
              </TabPanel>
              <TabPanel id="cues" className="outline-none">
                <ActivityTab kind="cues" trackId={d.id} />
              </TabPanel>
              <TabPanel id="playlists" className="outline-none">
                <ActivityTab kind="playlists" trackId={d.id} />
              </TabPanel>
              <TabPanel id="history" className="outline-none">
                <ActivityTab kind="history" trackId={d.id} />
              </TabPanel>
              <TabPanel id="sync" className="outline-none">
                <ActivityTab kind="sync" trackId={d.id} />
              </TabPanel>
            </Tabs>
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
  meta,
  onEdited,
}: {
  trackId: number | null;
  field: EditField;
  label: string;
  value: string;
  multiline: boolean;
  meta: FieldMetaInfo | undefined;
  onEdited: () => void;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const setStatus = useUi((s) => s.setStatus);
  const [draft, setDraft] = useState(value);
  const [error, setError] = useState<string | undefined>(undefined);
  const inputRef = useRef<HTMLInputElement>(null);
  const focusRequested = useUi((s) => field === 'title' && trackId !== null && s.titleFocusFor === trackId);

  // F2 / "Edit track" with the inspector closed or still loading: focus once this field exists.
  useEffect(() => {
    if (focusRequested && inputRef.current) {
      inputRef.current.focus();
      useUi.getState().requestTitleFocus(null);
    }
  }, [focusRequested]);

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
        // Shown under the field; the draft stays so the save can be retried (Escape reverts).
        const message =
          err.code === 'invalid_input'
            ? t(`edit.invalid.${field}`, { defaultValue: t('edit.invalid.generic') })
            : t(`errors.${err.code}`);
        setError(message);
        // FieldError isn't live, and a blur save leaves the user in another field.
        setStatus(t('edit.notSaved', { field: label, error: message }));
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
      <div className="flex items-center gap-1">
        <Label className="text-fg-muted text-xs">{label}</Label>
        {meta && meta.source !== 'unknown' && (
          <Text slot="description" className="text-fg-muted text-xs opacity-80">
            {t('locks.sourceShort', { source: t(`locks.source.${meta.source}`) })}
          </Text>
        )}
        <span className="flex-1" />
        <LockToggle trackId={trackId} field={field} label={label} locked={meta?.locked === true} />
      </div>
      {multiline ? (
        <TextArea rows={3} className={inputClass} />
      ) : (
        <Input ref={inputRef} id={field === 'title' ? FIRST_FIELD_ID : undefined} className={inputClass} />
      )}
      <FieldError className="text-danger text-xs">{error}</FieldError>
    </TextField>
  );
}

/** SAFE-08: a locked field changes only by a direct edit (or undo); pressed = locked. */
function LockToggle({
  trackId,
  field,
  label,
  locked,
}: {
  trackId: number | null;
  field: EditField;
  label: string;
  locked: boolean;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const setError = useUi((s) => s.setError);
  return (
    <ToggleButton
      aria-label={t('locks.lockField', { field: label })}
      isSelected={locked}
      isDisabled={trackId === null}
      onChange={(next) => {
        if (trackId === null) {
          return;
        }
        commands.fieldsSetLocked([trackId], [trackFieldOf(field)], next).then(
          () => {
            void queryClient.invalidateQueries({ queryKey: ['track', trackId] });
            void queryClient.invalidateQueries({ queryKey: ['library'] });
            void announceBatch(t(next ? 'locks.lockedField' : 'locks.unlockedField', { field: label }));
          },
          (e) => setError(t(`errors.${toApiError(e).code}`)),
        );
      }}
      className="flex min-h-6 min-w-6 items-center justify-center rounded text-fg-muted outline-none data-[hovered]:text-fg data-[selected]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
    >
      {locked ? <Lock aria-hidden="true" size={12} /> : <LockOpen aria-hidden="true" size={12} />}
    </ToggleButton>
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
    ['fields.dateArchived', formatDate(d.dateArchived, locale)],
    ['fields.path', d.path],
  ];
  return (
    <section aria-label={t('inspector.file')}>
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
      <Button
        onPress={() => setDialog('recipe')}
        className="min-h-8 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface-raised data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
      >
        {t('inspector.recipe')}
      </Button>
    </div>
  );
}

/** Rating and color of the focused track; each change is one undo step. */
function QuickFields({ d, onEdited }: { d: TrackDetails; onEdited: () => void }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [error, setError] = useState<{ field: EditField; text: string } | null>(null);
  const save = (field: EditField, value: string | null) => {
    if (d.id === null) {
      return;
    }
    setError(null);
    commands.trackEdit([d.id], field, value).then(
      () => {
        void queryClient.invalidateQueries({ queryKey: ['track', d.id] });
        onEdited();
      },
      (e) => setError({ field, text: t(`errors.${toApiError(e).code}`) }),
    );
  };
  const errorFor = (field: EditField) =>
    error?.field === field && (
      <p role="alert" className="text-danger text-xs">
        {error.text}
      </p>
    );
  return (
    <div className="mt-3 flex flex-col gap-3">
      <div className="flex flex-col gap-1">
        <RatingPicker value={d.rating ?? 0} onChange={(n) => save('rating', n === 0 ? null : String(n))} />
        {errorFor('rating')}
      </div>
      <div className="flex flex-col gap-1">
        <ColorPicker value={d.color} onChange={(c: TrackColor | null) => save('color', c)} />
        {errorFor('color')}
      </div>
    </div>
  );
}

type ActivityKind = 'cues' | 'playlists' | 'history' | 'sync';

/** Cues, playlists, history and sync tabs: one query per track, shared by the four tabs. */
function ActivityTab({ kind, trackId }: { kind: ActivityKind; trackId: number | null }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const activity = useQuery({
    queryKey: ['track', trackId, 'activity'],
    queryFn: () => (trackId === null ? null : commands.trackActivity(trackId)),
    enabled: trackId !== null,
  });
  const a = activity.data;
  if (!a) {
    return <p className="text-fg-muted">{t('app.loading')}</p>;
  }
  const empty = (key: string) => <p className="text-fg-muted">{t(key)}</p>;
  const none = t('inspector.none');
  switch (kind) {
    case 'cues':
      return a.cues.length === 0 ? (
        empty('inspector.noCues')
      ) : (
        <ul className="flex flex-col gap-1">
          {a.cues.map((c) => (
            <li key={`${c.kind}-${c.startMs}`} className="flex justify-between gap-2">
              <span>{c.label ?? t(`cues.${c.kind}`, { defaultValue: c.kind })}</span>
              <span className="text-fg-muted tabular-nums">{formatDuration(c.startMs)}</span>
            </li>
          ))}
        </ul>
      );
    case 'playlists':
      return a.playlists.length === 0 ? (
        empty('inspector.noPlaylists')
      ) : (
        <ul className="flex list-disc flex-col gap-1 pl-4">
          {a.playlists.map((p) => (
            <li key={p}>{p}</li>
          ))}
        </ul>
      );
    case 'sync':
      return a.links.length === 0 ? (
        empty('inspector.noLinks')
      ) : (
        <ul className="flex flex-col gap-1">
          {a.links.map((l) => (
            <li key={l.app}>{l.app}</li>
          ))}
        </ul>
      );
    case 'history':
      return a.edits.length === 0 ? (
        empty('inspector.noHistory')
      ) : (
        <ol className="flex flex-col gap-2">
          {a.edits.map((e, i) => (
            <li
              // biome-ignore lint/suspicious/noArrayIndexKey: log entries have no id here; order is fixed
              key={i}
              className={`flex flex-col border-border border-b pb-1 ${e.undone ? 'opacity-70' : ''}`}
            >
              <span className="text-fg-muted text-xs">
                {t(e.undone ? 'inspector.historyMetaUndone' : 'inspector.historyMeta', {
                  date: new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' }).format(
                    e.at ?? 0,
                  ),
                  action: t(e.label, { defaultValue: e.label }),
                })}
              </span>
              <span className="font-semibold">
                {t(FIELD_KEYS[e.field] ?? 'inspector.field', { field: e.field })}
              </span>
              <span className="break-words">
                {t('edit.preview.change', { old: e.old ?? none, new: e.new ?? none })}
              </span>
            </li>
          ))}
        </ol>
      );
  }
}

/** Logged column → label key (columns not listed show their raw name). */
const FIELD_KEYS: Record<string, string> = {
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
  rating: 'columns.rating',
  color: 'columns.color',
  energy: 'fields.energy',
  path: 'fields.path',
  missing: 'library.missing',
  tag: 'columns.tags',
};
