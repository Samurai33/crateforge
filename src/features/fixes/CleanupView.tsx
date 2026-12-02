import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Check, Lock, Merge, Search } from 'lucide-react';
import { useCallback, useMemo, useRef, useState } from 'react';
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
import { Grid, type GridColumn } from '../../components/grid/Grid';
import { toApiError } from '../../lib/api';
import { formatCount } from '../../lib/format';
import { LockedNote } from '../edit/shared';

const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const primary =
  'flex min-h-8 items-center gap-1.5 rounded-md bg-accent px-3 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2 data-[disabled]:opacity-50';
const box =
  'flex h-4 w-4 shrink-0 items-center justify-center rounded-sm border border-border-strong group-data-[selected]:bg-accent group-data-[selected]:text-accent-contrast group-data-[indeterminate]:bg-accent group-data-[focus-visible]:outline-2 group-data-[focus-visible]:outline-focus';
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
  const renameValues = pending?.kind === 'rename' ? pending.values : null;
  const locked = useQuery({
    queryKey: ['cleanup', 'locked', field, also, renameValues],
    queryFn: () => commands.cleanupLockedCount(field, also, renameValues ?? []),
    enabled: renameValues !== null,
  });
  const filterRef = useRef<HTMLInputElement>(null);
  const suggestionsRef = useRef<HTMLHeadingElement>(null);
  /** After an action removes or disables the focused control, focus lands somewhere useful (2.4.3);
   *  two frames so it runs after a closing dialog restores focus to its (now disabled) trigger. */
  const focusLater = (el: { current: HTMLElement | null }) =>
    requestAnimationFrame(() => requestAnimationFrame(() => el.current?.focus()));
  // Grid selection = positions in the filtered list; `ticked` keeps values across filters.
  const selection = useMemo(
    () => new Set(shown.flatMap((v, i) => (ticked.has(v.value) ? [i] : []))),
    [shown, ticked],
  );
  const onSelectionChange = useCallback(
    (sel: Set<number>) => {
      setTicked((prev) => {
        const next = new Set(prev);
        for (const v of shown) {
          next.delete(v.value);
        }
        for (const i of sel) {
          const v = shown[i];
          if (v) {
            next.add(v.value);
          }
        }
        return next;
      });
    },
    [shown],
  );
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
  const rename = async (from: string[], to: string | null) => {
    // SAFE-08: how many locked values the change will leave alone, told after it ran.
    const skipped = await commands.cleanupLockedCount(field, also, from).catch(() => 0);
    return commands.cleanupRename(field, also, from, to).then((n) => {
      const done =
        to === null
          ? t('cleanup.removed', { count: n, formatted: fmt(n) })
          : t('cleanup.renamed', { count: n, formatted: fmt(n), to });
      setStatus(
        skipped > 0 ? `${done} ${t('locks.skipped', { count: skipped, formatted: fmt(skipped) })}` : done,
      );
      setTicked(new Set());
      refresh();
      focusLater(filterRef);
    });
  };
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
          headingRef={suggestionsRef}
          onMerge={(g) => void rename(g.members, g.target).then(() => focusLater(suggestionsRef), report)}
          onKeepApart={(g) =>
            void lock([g.target, ...g.members], true).then(() => focusLater(suggestionsRef))
          }
        />
        <div className="flex min-w-0 flex-1 flex-col">
          <div className="flex flex-wrap items-center gap-2 px-3 py-2">
            <SearchField
              aria-label={t('cleanup.filter')}
              value={filter}
              onChange={setFilter}
              className="flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong bg-bg px-2 focus-within:outline-2 focus-within:outline-focus"
            >
              <Search aria-hidden="true" size={14} className="text-fg-muted" />
              <Input
                ref={filterRef}
                placeholder={t('cleanup.filter')}
                className="min-w-40 bg-transparent outline-none"
              />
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
              {t('cleanup.remove', { count: tickedList.length, formatted: fmt(tickedList.length) })}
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
          <ValueGrid
            rows={shown}
            selection={selection}
            onSelectionChange={onSelectionChange}
            kind={kind}
            resetKey={`${field}\u0000${filter}`}
          />
        </div>
      </div>
      <NameDialog
        pending={pending}
        kind={kind}
        lockedCount={renameValues === null ? 0 : (locked.data ?? 0)}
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
          focusLater(filterRef);
        }}
      />
    </section>
  );
}

function Suggestions({
  groups,
  headingRef,
  onMerge,
  onKeepApart,
}: {
  groups: MergeGroup[];
  headingRef: { current: HTMLHeadingElement | null };
  onMerge: (g: MergeGroup) => void;
  onKeepApart: (g: MergeGroup) => void;
}) {
  const { t, i18n } = useTranslation();
  const fmt = (n: number) => formatCount(n, i18n.resolvedLanguage ?? 'en');
  const list = groups.slice(0, MAX_GROUPS);
  return (
    <section
      aria-labelledby="cleanup-suggestions"
      className="flex w-[min(24rem,40%)] shrink-0 flex-col border-border border-r"
    >
      <h2
        id="cleanup-suggestions"
        ref={headingRef}
        tabIndex={-1}
        className="px-3 pt-2 pb-1 font-semibold outline-none focus-visible:outline-2 focus-visible:outline-focus"
      >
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

/** Every value on the shared grid (APG keyboard, Shift/Mod range selection, Space marks). */
function ValueGrid({
  rows,
  selection,
  onSelectionChange,
  kind,
  resetKey,
}: {
  rows: FieldValue[];
  selection: ReadonlySet<number>;
  onSelectionChange: (s: Set<number>) => void;
  kind: CleanupKind;
  resetKey: string;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const columns = useMemo<GridColumn<FieldValue>[]>(
    () => [
      { id: 'value', header: t(`cleanup.${kind}.column`), width: 360, cell: (r) => r.value },
      {
        id: 'locked',
        header: t('cleanup.lockColumn'),
        width: 110,
        cell: (r) =>
          r.locked ? (
            <span className="flex items-center gap-1 text-fg-muted">
              <Lock aria-hidden="true" size={12} />
              {t('cleanup.locked')}
            </span>
          ) : null,
      },
      {
        id: 'tracks',
        header: t('cleanup.tracksColumn'),
        width: 120,
        align: 'end',
        cell: (r) => formatCount(r.tracks, locale),
      },
    ],
    [t, kind, locale],
  );
  const getRow = useCallback((i: number) => rows[i], [rows]);
  const noop = useCallback(() => {}, []);
  return (
    <div className="min-h-0 flex-1 border-border border-t">
      <Grid
        label={t(`cleanup.${kind}.listLabel`)}
        rowCount={rows.length}
        columns={columns}
        getRow={getRow}
        onRangeChange={noop}
        selection={selection}
        onSelectionChange={onSelectionChange}
        loadingLabel={t('app.loading')}
        resetKey={resetKey}
        empty={<p className="px-3 py-4 text-fg-muted">{t('cleanup.noValues')}</p>}
      />
    </div>
  );
}

/** One text field: the new value (rename/merge) or the custom-tag category (copy to tags). */
function NameDialog({
  pending,
  kind,
  lockedCount,
  initial,
  onClose,
  onSubmit,
}: {
  pending: Pending;
  kind: CleanupKind;
  lockedCount: number;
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
          <LockedNote count={lockedCount} />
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
