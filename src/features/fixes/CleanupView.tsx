import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useVirtualizer } from '@tanstack/react-virtual';
import { Check, Lock, Merge, Search } from 'lucide-react';
import { useMemo, useRef, useState } from 'react';
import {
  Button,
  Checkbox,
  Dialog,
  FieldError,
  Heading,
  Input,
  Label,
  Modal,
  ModalOverlay,
  SearchField,
  TextField,
} from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands, type EditField, type FieldValue, type MergeGroup } from '../../bindings';
import { toApiError } from '../../lib/api';
import { formatCount } from '../../lib/format';

const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const primary =
  'flex min-h-8 items-center gap-1.5 rounded-md bg-accent px-3 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2 data-[disabled]:opacity-50';
const box =
  'flex h-4 w-4 shrink-0 items-center justify-center rounded-sm border border-border-strong group-data-[selected]:bg-accent group-data-[selected]:text-accent-contrast group-data-[indeterminate]:bg-accent group-data-[focus-visible]:outline-2 group-data-[focus-visible]:outline-focus';
const ROW_HEIGHT = 32;
/** Suggestions shown at once (the rest after merging these). */
const MAX_GROUPS = 100;

export type CleanupKind = 'genres' | 'artists';
const FIELD: Record<CleanupKind, EditField> = { genres: 'genre', artists: 'artist' };
/** Artist variants also live in these fields (FIX-06 "include remixer/composer"). */
const ARTIST_ALSO: EditField[] = ['remixer', 'composer', 'album_artist'];

type Pending = { kind: 'rename'; values: string[] } | { kind: 'tags'; values: string[] } | null;

/**
 * Genre & artist cleanup (FIX-05/06): every distinct value with its track count, suggested merges
 * of spelling variants (typo-aware), and rename / merge / remove / lock / copy-to-tags on any
 * selection. Every change is one undoable action.
 */
export function CleanupView({ kind }: { kind: CleanupKind }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const field = FIELD[kind];
  const queryClient = useQueryClient();
  const setStatus = useUi((s) => s.setStatus);
  const setError = useUi((s) => s.setError);
  const data = useQuery({ queryKey: ['cleanup', field], queryFn: () => commands.cleanupValues(field) });
  const [filter, setFilter] = useState('');
  const [ticked, setTicked] = useState<Set<string>>(new Set());
  const [includeOther, setIncludeOther] = useState(true);
  const [pending, setPending] = useState<Pending>(null);
  const fmt = (n: number) => formatCount(n, locale);
  const also = kind === 'artists' && includeOther ? ARTIST_ALSO : [];

  const values = data.data?.values ?? [];
  const groups = data.data?.groups ?? [];
  const shown = useMemo(() => {
    const q = filter.trim().toLocaleLowerCase(locale);
    return q === '' ? values : values.filter((v) => v.value.toLocaleLowerCase(locale).includes(q));
  }, [values, filter, locale]);
  const tickedList = values.filter((v) => ticked.has(v.value));
  const anyLocked = tickedList.some((v) => v.locked);

  const refresh = () => {
    void queryClient.invalidateQueries({ queryKey: ['cleanup'] });
    void queryClient.invalidateQueries({ queryKey: ['track'] });
    void queryClient.invalidateQueries({ queryKey: ['health'] });
    useUi.getState().bumpLibrary();
  };
  const report = (e: unknown) => {
    const err = toApiError(e);
    setError(err.code === 'invalid_input' ? t('cleanup.failed') : t(`errors.${err.code}`));
  };
  const rename = (from: string[], to: string | null) =>
    commands.cleanupRename(field, also, from, to).then((n) => {
      setStatus(
        to === null
          ? t('cleanup.removed', { count: n, formatted: fmt(n) })
          : t('cleanup.renamed', { count: n, formatted: fmt(n), to }),
      );
      setTicked(new Set());
      refresh();
    });
  const lock = (vals: string[], locked: boolean) =>
    commands.cleanupLock(field, vals, locked).then(() => {
      setStatus(t(locked ? 'cleanup.lockedDone' : 'cleanup.unlockedDone', { count: vals.length }));
      refresh();
    }, report);

  return (
    <section aria-labelledby="cleanup-heading" className="flex h-full min-h-0 flex-col">
      <header className="flex flex-wrap items-center gap-3 px-3 py-2">
        <h1 id="cleanup-heading" className="font-semibold text-base">
          {t(`cleanup.${kind}.title`)}
        </h1>
        <p className="text-fg-muted" aria-live="polite">
          {data.isLoading
            ? t('app.loading')
            : t(`cleanup.${kind}.summary`, { count: values.length, formatted: fmt(values.length) })}
        </p>
        <span className="flex-1" />
        {kind === 'artists' && (
          <Checkbox
            isSelected={includeOther}
            onChange={setIncludeOther}
            className="group flex items-center gap-2"
          >
            <span className={box}>
              <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
            </span>
            {t('cleanup.artists.includeOther')}
          </Checkbox>
        )}
      </header>
      {data.isError && <p className="px-3 text-danger">{t('cleanup.loadFailed')}</p>}
      <div className="flex min-h-0 flex-1 border-border border-t">
        <Suggestions
          groups={groups}
          onMerge={(g) => void rename(g.members, g.target).catch(report)}
          onKeepApart={(g) => void lock([g.target, ...g.members], true)}
        />
        <div className="flex min-w-0 flex-1 flex-col">
          <div className="flex flex-wrap items-center gap-2 px-3 py-2">
            <SearchField
              aria-label={t('cleanup.filter')}
              value={filter}
              onChange={setFilter}
              className="flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong bg-bg px-2"
            >
              <Search aria-hidden="true" size={14} className="text-fg-muted" />
              <Input placeholder={t('cleanup.filter')} className="min-w-40 bg-transparent outline-none" />
            </SearchField>
            <span className="text-fg-muted" aria-live="polite">
              {t('cleanup.selected', { count: ticked.size, formatted: fmt(ticked.size) })}
            </span>
            <span className="flex-1" />
            <Button
              className={primary}
              isDisabled={ticked.size === 0 || anyLocked}
              onPress={() => setPending({ kind: 'rename', values: [...ticked] })}
            >
              <Merge aria-hidden="true" size={14} />
              {ticked.size > 1 ? t('cleanup.merge') : t('cleanup.rename')}
            </Button>
            <Button
              className={btn}
              isDisabled={ticked.size === 0 || anyLocked}
              onPress={() => void rename([...ticked], null).catch(report)}
            >
              {t('cleanup.remove')}
            </Button>
            <Button
              className={btn}
              isDisabled={ticked.size === 0}
              onPress={() => setPending({ kind: 'tags', values: [...ticked] })}
            >
              {t('cleanup.toTags')}
            </Button>
            <Button
              className={btn}
              isDisabled={ticked.size === 0}
              onPress={() => void lock([...ticked], !tickedList.every((v) => v.locked))}
            >
              <Lock aria-hidden="true" size={14} />
              {tickedList.length > 0 && tickedList.every((v) => v.locked)
                ? t('cleanup.unlock')
                : t('cleanup.lock')}
            </Button>
          </div>
          {anyLocked && <p className="px-3 pb-2 text-fg-muted text-xs">{t('cleanup.lockedHint')}</p>}
          <ValueRows rows={shown} ticked={ticked} setTicked={setTicked} kind={kind} />
        </div>
      </div>
      <NameDialog
        pending={pending}
        kind={kind}
        initial={pending?.kind === 'tags' ? t(`cleanup.${kind}.category`) : (tickedList[0]?.value ?? '')}
        onClose={() => setPending(null)}
        onSubmit={async (name) => {
          if (!pending) {
            return;
          }
          if (pending.kind === 'rename') {
            await rename(pending.values, name);
          } else {
            const n = await commands.cleanupToTags(field, pending.values, name);
            setStatus(t('cleanup.tagged', { count: n, formatted: fmt(n), category: name }));
            void queryClient.invalidateQueries({ queryKey: ['tags'] });
            refresh();
          }
        }}
      />
    </section>
  );
}

function Suggestions({
  groups,
  onMerge,
  onKeepApart,
}: {
  groups: MergeGroup[];
  onMerge: (g: MergeGroup) => void;
  onKeepApart: (g: MergeGroup) => void;
}) {
  const { t, i18n } = useTranslation();
  const fmt = (n: number) => formatCount(n, i18n.resolvedLanguage ?? 'en');
  const list = groups.slice(0, MAX_GROUPS);
  return (
    <section
      aria-labelledby="cleanup-suggestions"
      className="flex w-96 shrink-0 flex-col border-border border-r"
    >
      <h2 id="cleanup-suggestions" className="px-3 pt-2 pb-1 font-semibold">
        {t('cleanup.suggestions', { count: groups.length, formatted: fmt(groups.length) })}
      </h2>
      {groups.length > MAX_GROUPS && (
        <p className="px-3 text-fg-muted text-xs">
          {t('cleanup.firstSuggestions', { shown: fmt(MAX_GROUPS) })}
        </p>
      )}
      {groups.length === 0 ? (
        <p className="px-3 py-2 text-fg-muted">{t('cleanup.noSuggestions')}</p>
      ) : (
        <ul className="flex min-h-0 flex-1 flex-col gap-2 overflow-auto p-3">
          {list.map((g) => (
            <li
              key={g.target}
              className="flex flex-col gap-1.5 rounded-md border border-border bg-surface px-3 py-2"
            >
              <p className="min-w-0 break-words">
                {t('cleanup.groupLine', { members: g.members.join(', '), target: g.target })}
              </p>
              <p className="text-fg-muted text-xs">
                {t('cleanup.groupTracks', { count: g.tracks, formatted: fmt(g.tracks) })}
              </p>
              <div className="flex flex-wrap gap-2">
                <Button
                  className={btn}
                  aria-label={t('cleanup.mergeInto', { target: g.target, members: g.members.join(', ') })}
                  onPress={() => onMerge(g)}
                >
                  <Merge aria-hidden="true" size={14} />
                  {t('cleanup.mergeShort')}
                </Button>
                <Button
                  className={btn}
                  aria-label={t('cleanup.keepApartLabel', { target: g.target })}
                  onPress={() => onKeepApart(g)}
                >
                  {t('cleanup.keepApart')}
                </Button>
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** Virtualized values with a checkbox each (large libraries have tens of thousands of artists). */
function ValueRows({
  rows,
  ticked,
  setTicked,
  kind,
}: {
  rows: FieldValue[];
  ticked: Set<string>;
  setTicked: (s: Set<string>) => void;
  kind: CleanupKind;
}) {
  const { t, i18n } = useTranslation();
  const fmt = (n: number) => formatCount(n, i18n.resolvedLanguage ?? 'en');
  const scrollRef = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 10,
  });
  return (
    <div ref={scrollRef} className="min-h-0 flex-1 overflow-auto border-border border-t">
      <ul
        aria-label={t(`cleanup.${kind}.listLabel`)}
        className="relative m-0 list-none p-0"
        style={{ height: virtualizer.getTotalSize() }}
      >
        {virtualizer.getVirtualItems().map((item) => {
          const row = rows[item.index];
          if (!row) {
            return null;
          }
          return (
            <li
              key={item.key}
              aria-setsize={rows.length}
              aria-posinset={item.index + 1}
              className="absolute left-0 flex w-full items-center gap-3 border-border/50 border-b px-3"
              style={{ transform: `translateY(${item.start}px)`, height: ROW_HEIGHT }}
            >
              <Checkbox
                isSelected={ticked.has(row.value)}
                onChange={(on) => {
                  const next = new Set(ticked);
                  if (on) {
                    next.add(row.value);
                  } else {
                    next.delete(row.value);
                  }
                  setTicked(next);
                }}
                className="group flex min-w-0 flex-1 items-center gap-2"
              >
                <span className={box}>
                  <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
                </span>
                <span className="min-w-0 flex-1 truncate">{row.value}</span>
              </Checkbox>
              {row.locked && (
                <span className="flex shrink-0 items-center gap-1 text-fg-muted text-xs">
                  <Lock aria-hidden="true" size={12} />
                  {t('cleanup.locked')}
                </span>
              )}
              <span className="w-24 shrink-0 text-right text-fg-muted tabular-nums">
                {t('cleanup.tracks', { count: row.tracks, formatted: fmt(row.tracks) })}
              </span>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

/** One text field: the new value (rename/merge) or the custom-tag category (copy to tags). */
function NameDialog({
  pending,
  kind,
  initial,
  onClose,
  onSubmit,
}: {
  pending: Pending;
  kind: CleanupKind;
  initial: string;
  onClose: () => void;
  onSubmit: (name: string) => Promise<void>;
}) {
  const { t, i18n } = useTranslation();
  const [name, setName] = useState('');
  const [error, setError] = useState<string | undefined>(undefined);
  const [openFor, setOpenFor] = useState<Pending>(null);
  // Fresh text each time the dialog opens.
  if (pending !== openFor) {
    setOpenFor(pending);
    setName(initial);
    setError(undefined);
  }
  const isTags = pending?.kind === 'tags';
  const count = pending?.values.length ?? 0;
  const formatted = formatCount(count, i18n.resolvedLanguage ?? 'en');
  return (
    <ModalOverlay
      isOpen={pending !== null}
      onOpenChange={(o) => !o && onClose()}
      isDismissable
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
    >
      <Modal className="max-h-full w-full max-w-md overflow-y-auto rounded-lg border border-border-strong bg-surface-raised shadow-xl">
        <Dialog className="flex flex-col gap-3 p-4 outline-none">
          <Heading slot="title" className="font-semibold text-base">
            {isTags
              ? t('cleanup.toTagsTitle')
              : count > 1
                ? t('cleanup.mergeTitle')
                : t('cleanup.renameTitle')}
          </Heading>
          <p className="text-fg-muted">
            {isTags
              ? t('cleanup.toTagsIntro', { count, formatted })
              : t(`cleanup.${kind}.renameIntro`, { count, formatted })}
          </p>
          <form
            className="flex flex-col gap-3"
            onSubmit={(e) => {
              e.preventDefault();
              if (name.trim() === '') {
                setError(t('cleanup.nameRequired'));
                return;
              }
              onSubmit(name.trim()).then(onClose, (err: unknown) =>
                setError(
                  toApiError(err).code === 'invalid_input'
                    ? t('cleanup.failed')
                    : t(`errors.${toApiError(err).code}`),
                ),
              );
            }}
          >
            <TextField
              value={name}
              onChange={(v) => {
                setName(v);
                setError(undefined);
              }}
              isInvalid={error !== undefined}
              autoFocus
              className="flex flex-col gap-1"
            >
              <Label className="font-semibold">
                {isTags ? t('cleanup.category') : t('cleanup.newValue')}
              </Label>
              <Input className="min-h-8 rounded-md border border-border-strong bg-bg px-2 outline-none focus:outline-2 focus:outline-focus" />
              <FieldError className="text-danger text-xs">{error}</FieldError>
            </TextField>
            <div className="flex justify-end gap-2">
              <Button slot="close" className={btn}>
                {t('common.cancel')}
              </Button>
              <Button type="submit" className={primary}>
                {isTags ? t('cleanup.toTagsApply') : count > 1 ? t('cleanup.merge') : t('cleanup.rename')}
              </Button>
            </div>
          </form>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}
