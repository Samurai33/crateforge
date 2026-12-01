import { useQuery } from '@tanstack/react-query';
import { Folder, ListMusic, RotateCcw, Zap } from 'lucide-react';
import { type FormEvent, type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import {
  Button,
  Dialog,
  DialogTrigger,
  FieldError,
  Heading,
  Input,
  Label,
  ListBox,
  ListBoxItem,
  Modal,
  ModalOverlay,
  TextField,
} from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../../app/store';
import { commands, type ListKind } from '../../../bindings';
import { formatCount, formatDate } from '../../../lib/format';
import { targetIds } from '../../edit/shared';
import { listPaths, useAddToList, useCreateList, useListAction, useLists } from '../api';
import { useListUi } from '../store';
import { SmartEditor } from './SmartEditor';

const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const primary =
  'min-h-8 rounded-md bg-accent px-3 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2 data-[disabled]:opacity-50';
const input =
  'min-h-8 w-full min-w-0 rounded-md border border-border-strong bg-bg px-2 outline-none focus:outline-2 focus:outline-focus data-[invalid]:border-danger';
const option =
  'flex cursor-default items-center gap-2 rounded px-2 py-1 outline-none data-[focused]:bg-selection data-[focused]:text-selection-fg data-[selected]:font-semibold data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus';

function Shell({ title, children, wide }: { title: string; children: ReactNode; wide?: boolean }) {
  const close = useListUi((s) => s.close);
  return (
    <ModalOverlay
      isOpen
      onOpenChange={(o) => !o && close()}
      isDismissable
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
    >
      <Modal
        className={`max-h-full w-full overflow-y-auto rounded-lg border border-border-strong bg-surface-raised shadow-xl ${wide ? 'max-w-3xl' : 'max-w-md'}`}
      >
        <Dialog className="flex flex-col gap-3 p-4 outline-none">
          <Heading slot="title" className="font-semibold text-base">
            {title}
          </Heading>
          {children}
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

/** All list dialogs; mounted once in the app. */
export function ListDialogs() {
  const dialog = useListUi((s) => s.dialog);
  switch (dialog?.kind) {
    case 'create':
      return <CreateDialog kind={dialog.list} parent={dialog.parent} />;
    case 'rename':
      return <RenameDialog id={dialog.id} name={dialog.name} />;
    case 'duplicate':
      return <DuplicateDialog id={dialog.id} name={dialog.name} asPlaylist={dialog.asPlaylist} />;
    case 'rules':
      return <SmartEditor id={dialog.id} name={dialog.name} parent={dialog.parent} rules={dialog.rules} />;
    case 'move':
      return <MoveDialog id={dialog.id} name={dialog.name} />;
    case 'deleted':
      return <DeletedDialog />;
    case 'addTo':
      return <AddToDialog />;
    case 'repeats':
      return (
        <RepeatsDialog list={dialog.list} name={dialog.name} ids={dialog.ids} repeats={dialog.repeats} />
      );
    default:
      return null;
  }
}

/** A name field + submit; the error (if any) shows under the field. */
function NameForm({
  initial,
  submit,
  submitLabel,
}: {
  initial: string;
  submit: (name: string) => Promise<boolean>;
  submitLabel: string;
}) {
  const { t } = useTranslation();
  const close = useListUi((s) => s.close);
  const [name, setName] = useState(initial);
  const [busy, setBusy] = useState(false);
  const invalid = name.trim() === '' || name.trim().length > 128;
  const onSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (invalid || busy) {
      return;
    }
    setBusy(true);
    if (await submit(name.trim())) {
      close();
    }
    setBusy(false);
  };
  return (
    <form onSubmit={(e) => void onSubmit(e)} className="flex flex-col gap-3">
      <TextField
        autoFocus
        value={name}
        onChange={setName}
        isInvalid={name !== '' && invalid}
        className="flex flex-col gap-1"
      >
        <Label className="font-semibold">{t('lists.name')}</Label>
        <Input className={input} />
        <FieldError className="text-danger text-xs">{t('lists.badName')}</FieldError>
      </TextField>
      <div className="flex justify-end gap-2">
        <Button slot="close" className={btn}>
          {t('common.cancel')}
        </Button>
        <Button type="submit" isDisabled={invalid || busy} className={primary}>
          {submitLabel}
        </Button>
      </div>
    </form>
  );
}

function CreateDialog({ kind, parent }: { kind: ListKind; parent: number | null }) {
  const { t } = useTranslation();
  const create = useCreateList();
  return (
    <Shell title={t(kind === 'folder' ? 'lists.newFolder' : 'lists.newPlaylist')}>
      <NameForm
        initial=""
        submitLabel={t('lists.create')}
        submit={async (name) => (await create(kind, name, parent)) !== undefined}
      />
    </Shell>
  );
}

function RenameDialog({ id, name }: { id: number; name: string }) {
  const { t } = useTranslation();
  const action = useListAction();
  return (
    <Shell title={t('lists.renameTitle', { name })}>
      <NameForm
        initial={name}
        submitLabel={t('lists.rename')}
        submit={async (next) =>
          (await action(() => commands.listRename(id, next), t('lists.renamed', { name: next }))) !==
          undefined
        }
      />
    </Shell>
  );
}

function DuplicateDialog({ id, name, asPlaylist }: { id: number; name: string; asPlaylist: boolean }) {
  const { t } = useTranslation();
  const action = useListAction();
  const open = useListUi((s) => s.open);
  return (
    <Shell title={t(asPlaylist ? 'lists.duplicateAsPlaylist' : 'lists.duplicate')}>
      <NameForm
        initial={name}
        submitLabel={t('lists.create')}
        submit={async (next) => {
          const copy = await action(
            () => (asPlaylist ? commands.listFreeze(id, next) : commands.listDuplicate(id, next)),
            t('lists.created', { name: next }),
          );
          if (typeof copy !== 'number') {
            return false;
          }
          // A duplicated smartlist opens in the editor so its rules can be changed right away.
          const lists = (await commands.listsTree()).find((n) => n.id === copy);
          if (lists?.kind === 'smart') {
            const rules = await commands.listRules(copy);
            open({ kind: 'rules', id: copy, name: next, parent: lists.parent, rules });
            return false; // the editor replaced this dialog
          }
          return true;
        }}
      />
    </Shell>
  );
}

/** Keyboard/menu alternative to dragging a list (UX.md 2.5.7): pick a folder or the top level. */
function MoveDialog({ id, name }: { id: number; name: string }) {
  const { t } = useTranslation();
  const lists = useLists();
  const action = useListAction();
  const close = useListUi((s) => s.close);
  const flat = lists.data ?? [];
  const paths = useMemo(() => listPaths(flat), [flat]);
  // Folders not inside the moved list (a folder can't go into itself).
  const blocked = useMemo(() => {
    const out = new Set<number>([id]);
    for (const n of flat) {
      if (n.id !== null && n.parent !== null && out.has(n.parent)) {
        out.add(n.id);
      }
    }
    return out;
  }, [flat, id]);
  const folders = flat.filter((n) => n.kind === 'folder' && n.id !== null && !blocked.has(n.id));
  const move = (parent: number | null) => {
    const index = flat.filter((n) => n.parent === parent && n.id !== id).length;
    void action(() => commands.listMove(id, parent, index), t('lists.moved', { name })).then(close);
  };
  return (
    <Shell title={t('lists.moveTitle', { name })}>
      <ListBox
        aria-label={t('lists.moveTo')}
        onAction={(key) => move(key === 'top' ? null : Number(key))}
        className="flex max-h-72 flex-col gap-0.5 overflow-auto rounded-md border border-border p-1 outline-none"
      >
        <ListBoxItem id="top" textValue={t('lists.topLevel')} className={option}>
          <ListMusic aria-hidden="true" size={14} />
          {t('lists.topLevel')}
        </ListBoxItem>
        {folders.map((f) => (
          <ListBoxItem
            key={f.id}
            id={f.id ?? 0}
            textValue={paths.get(f.id ?? 0) ?? f.name}
            className={option}
          >
            <Folder aria-hidden="true" size={14} />
            {paths.get(f.id ?? 0) ?? f.name}
          </ListBoxItem>
        ))}
      </ListBox>
      <div className="flex justify-end">
        <Button slot="close" className={btn}>
          {t('common.cancel')}
        </Button>
      </div>
    </Shell>
  );
}

/** "Recently deleted": restore, or empty it for good (asks first). */
function DeletedDialog() {
  const { t, i18n } = useTranslation();
  const closeRef = useRef<HTMLButtonElement>(null);
  const locale = i18n.resolvedLanguage ?? 'en';
  const deleted = useQuery({ queryKey: ['listsDeleted'], queryFn: () => commands.listsDeleted() });
  const action = useListAction();
  const items = deleted.data ?? [];
  return (
    <Shell title={t('lists.recentlyDeleted')} wide>
      <p className="text-fg-muted">{t('lists.deletedIntro')}</p>
      {items.length === 0 ? (
        <p className="py-4 text-center text-fg-muted">{t('lists.noDeleted')}</p>
      ) : (
        <ul className="flex max-h-80 flex-col gap-1 overflow-auto">
          {items.map((d) => (
            <li key={d.id} className="flex items-center gap-2 rounded-md border border-border px-2 py-1">
              {d.kind === 'folder' ? (
                <Folder aria-hidden="true" size={14} />
              ) : d.kind === 'smart' ? (
                <Zap aria-hidden="true" size={14} />
              ) : (
                <ListMusic aria-hidden="true" size={14} />
              )}
              <span className="min-w-0 flex-1 truncate">
                {d.name}
                {d.children > 0 && (
                  <span className="text-fg-muted">
                    {' '}
                    {t('lists.withChildren', {
                      count: d.children,
                      formatted: formatCount(d.children, locale),
                    })}
                  </span>
                )}
              </span>
              <span className="shrink-0 text-fg-muted text-xs">{formatDate(d.deletedAt, locale)}</span>
              <Button
                aria-label={t('lists.restoreLabel', { name: d.name })}
                onPress={() =>
                  void action(
                    () => commands.listRestore(d.id ?? 0),
                    t('lists.restored', { name: d.name }),
                  ).then(() => closeRef.current?.focus())
                }
                className={btn}
              >
                <RotateCcw aria-hidden="true" size={14} />
                {t('lists.restore')}
              </Button>
            </li>
          ))}
        </ul>
      )}
      <div className="flex justify-between gap-2">
        {items.length > 0 ? <EmptyDeleted count={items.length} /> : <span />}
        <Button ref={closeRef} slot="close" className={btn}>
          {t('common.close')}
        </Button>
      </div>
    </Shell>
  );
}

/** Emptying "Recently deleted" can't be undone: a separate alert dialog starting on Cancel. */
function EmptyDeleted({ count }: { count: number }) {
  const { t, i18n } = useTranslation();
  const action = useListAction();
  const formatted = formatCount(count, i18n.resolvedLanguage ?? 'en');
  return (
    <DialogTrigger>
      <Button className="min-h-8 rounded-md border border-danger px-3 text-danger outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus">
        {t('lists.emptyDeleted')}
      </Button>
      <ModalOverlay
        isDismissable
        className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
      >
        <Modal className="w-full max-w-md rounded-lg border border-border-strong bg-surface-raised shadow-xl">
          <Dialog role="alertdialog" className="flex flex-col gap-3 p-4 outline-none">
            {({ close }) => (
              <>
                <Heading slot="title" className="font-semibold text-base">
                  {t('lists.emptyDeletedTitle')}
                </Heading>
                <p>{t('lists.emptyDeletedBody', { count, formatted })}</p>
                <div className="flex justify-end gap-2">
                  <Button autoFocus slot="close" className={btn}>
                    {t('common.cancel')}
                  </Button>
                  <Button
                    onPress={() => {
                      close();
                      void action(() => commands.listsPurge(), t('lists.emptied'));
                    }}
                    className="min-h-8 rounded-md border border-danger px-3 font-semibold text-danger outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
                  >
                    {t('lists.emptyDeletedConfirm', { count, formatted })}
                  </Button>
                </div>
              </>
            )}
          </Dialog>
        </Modal>
      </ModalOverlay>
    </DialogTrigger>
  );
}

/** Adds the grid selection to a playlist, or to a new one (the alternative to dropping on the tree). */
function AddToDialog() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const lists = useLists();
  const action = useListAction();
  const close = useListUi((s) => s.close);
  const [ids, setIds] = useState<number[] | null>(null);
  const [filter, setFilter] = useState('');
  const [newName, setNewName] = useState('');
  useEffect(() => {
    targetIds(false).then(setIds, () => setIds([]));
  }, []);
  const flat = lists.data ?? [];
  const paths = useMemo(() => listPaths(flat), [flat]);
  const playlists = flat.filter(
    (n) =>
      n.kind === 'playlist' &&
      n.id !== null &&
      (paths.get(n.id) ?? n.name).toLocaleLowerCase().includes(filter.trim().toLocaleLowerCase()),
  );
  const count = ids?.length ?? 0;
  const addToList = useAddToList();
  const add = (playlist: number, name: string) => {
    if (!ids || ids.length === 0) {
      return;
    }
    // Closes on success; the repeats question replaces this dialog otherwise.
    void addToList(playlist, name, ids).then((added) => added && close());
  };
  return (
    <Shell
      title={
        ids === null
          ? t('lists.addToLoading')
          : t('lists.addToTitle', { count, formatted: formatCount(count, locale) })
      }
    >
      {ids !== null && ids.length === 0 ? (
        <p role="alert" className="text-danger">
          {t('edit.noSelection')}
        </p>
      ) : (
        <>
          <TextField value={filter} onChange={setFilter} className="flex flex-col gap-1">
            <Label className="font-semibold">{t('lists.findPlaylist')}</Label>
            <Input className={input} />
          </TextField>
          <ListBox
            aria-label={t('nav.playlists')}
            onAction={(key) => add(Number(key), flat.find((n) => n.id === Number(key))?.name ?? '')}
            renderEmptyState={() => <p className="px-2 py-1 text-fg-muted">{t('lists.noMatch')}</p>}
            className="flex max-h-64 flex-col gap-0.5 overflow-auto rounded-md border border-border p-1 outline-none"
          >
            {playlists.map((p) => (
              <ListBoxItem
                key={p.id}
                id={p.id ?? 0}
                textValue={paths.get(p.id ?? 0) ?? p.name}
                className={option}
              >
                <ListMusic aria-hidden="true" size={14} />
                {paths.get(p.id ?? 0) ?? p.name}
              </ListBoxItem>
            ))}
          </ListBox>
          <form
            className="flex items-end gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              const name = newName.trim();
              if (name === '' || !ids || ids.length === 0) {
                return;
              }
              void (async () => {
                // One command = one undo step (create + add).
                const id = await action(
                  () => commands.listCreateWithTracks(null, name, ids),
                  t('lists.created', { name }),
                );
                if (typeof id === 'number') {
                  close();
                  useUi.getState().setList(id);
                }
              })();
            }}
          >
            <TextField value={newName} onChange={setNewName} className="flex min-w-0 flex-1 flex-col gap-1">
              <Label className="font-semibold">{t('lists.newPlaylistFromSelection')}</Label>
              <Input className={input} />
            </TextField>
            <Button type="submit" isDisabled={newName.trim() === ''} className={btn}>
              {t('lists.create')}
            </Button>
          </form>
        </>
      )}
      <div className="flex justify-end">
        <Button slot="close" className={btn}>
          {t('common.cancel')}
        </Button>
      </div>
    </Shell>
  );
}

/** Some tracks are already in the playlist: skip them (default) or add them again (PL-13). */
function RepeatsDialog({
  list,
  name,
  ids,
  repeats,
}: {
  list: number;
  name: string;
  ids: number[];
  repeats: number[];
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const action = useListAction();
  const close = useListUi((s) => s.close);
  const present = new Set(repeats);
  const fresh = ids.filter((id) => !present.has(id));
  const count = ids.length - fresh.length;
  const add = (tracks: number[]) => {
    close();
    if (tracks.length === 0) {
      announce(t('lists.nothingNew', { name }));
      return;
    }
    void action(() => commands.listAddTracks(list, tracks, null), t('lists.added', { name }));
  };
  return (
    <Shell title={t('lists.repeatsTitle', { name })}>
      <p>{t('lists.repeatsBody', { count, formatted: formatCount(count, locale), name })}</p>
      <div className="flex flex-wrap justify-end gap-2">
        <Button slot="close" className={btn}>
          {t('common.cancel')}
        </Button>
        <Button onPress={() => add(ids)} className={btn}>
          {t('lists.addAnyway')}
        </Button>
        <Button autoFocus onPress={() => add(fresh)} className={primary}>
          {t('lists.skipRepeats', { count: fresh.length, formatted: formatCount(fresh.length, locale) })}
        </Button>
      </div>
    </Shell>
  );
}

function announce(text: string) {
  useUi.getState().setStatus(text);
}
