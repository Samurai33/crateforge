import { useQuery, useQueryClient } from '@tanstack/react-query';
import { ArrowDown, ArrowUp, GripVertical, Plus, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import {
  Button,
  Dialog,
  DialogTrigger,
  DropIndicator,
  FieldError,
  GridList,
  GridListItem,
  Heading,
  Input,
  type Key,
  Label,
  Modal,
  ModalOverlay,
  TextField,
  useDragAndDrop,
} from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands, type TagCategory_Serialize as TagCategory } from '../../bindings';
import { toApiError } from '../../lib/api';
import { formatCount } from '../../lib/format';
import { ColorPicker } from '../edit/quickTags';

const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const input =
  'min-h-8 w-full min-w-0 rounded-md border border-border-strong bg-bg px-2 outline-none focus:outline-2 focus:outline-focus data-[invalid]:border-danger';
const fieldError = 'text-danger text-xs';

/**
 * Runs a change and resolves to the error message to show (translated), or `null` on success.
 * `inline`: the caller shows the error next to its field, so the dialog-level message stays quiet.
 */
type Change = (p: Promise<unknown>, opts?: { done?: string; inline?: boolean }) => Promise<string | null>;
/** Moves an item one place up (-1) or down (1) in its list (TAG-12; the keyboard path to reordering). */
type Move = (direction: -1 | 1) => void;

const iconBtn =
  'flex min-h-8 min-w-8 shrink-0 items-center justify-center rounded text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-40';

/** Move up / Move down buttons of one category or tag. `moveKey` lets focus follow the item. */
function MoveButtons({
  moveKey,
  name,
  isFirst,
  isLast,
  move,
}: {
  moveKey: string;
  name: string;
  isFirst: boolean;
  isLast: boolean;
  move: Move;
}) {
  const { t } = useTranslation();
  return (
    <>
      <Button
        data-move={`${moveKey}:up`}
        aria-label={t('tags.moveUp', { name })}
        isDisabled={isFirst}
        onPress={() => move(-1)}
        className={iconBtn}
      >
        <ArrowUp aria-hidden="true" size={14} />
      </Button>
      <Button
        data-move={`${moveKey}:down`}
        aria-label={t('tags.moveDown', { name })}
        isDisabled={isLast}
        onPress={() => move(1)}
        className={iconBtn}
      >
        <ArrowDown aria-hidden="true" size={14} />
      </Button>
    </>
  );
}

/** The ids with the item at `index` swapped one place in `direction`. */
function moved<T>(ids: T[], index: number, direction: -1 | 1): T[] {
  const next = [...ids];
  const to = index + direction;
  const [item] = next.splice(index, 1);
  if (item !== undefined && to >= 0 && to <= next.length) {
    next.splice(to, 0, item);
  }
  return next;
}

/**
 * The ids after dropping `keys` before/after `target` (TAG-12 drag and drop). Unknown keys or a
 * target that is itself being moved leave the order alone.
 */
function reordered(
  ids: number[],
  keys: Set<Key>,
  target: Key,
  position: 'before' | 'after' | 'on',
): number[] {
  const moving = ids.filter((id) => keys.has(id));
  const rest = ids.filter((id) => !keys.has(id));
  const at = rest.indexOf(Number(target));
  if (moving.length === 0 || at < 0) {
    return ids;
  }
  rest.splice(position === 'after' ? at + 1 : at, 0, ...moving);
  return rest;
}

/** Drop indicator between two rows: a thick accent line while it is the current drop target. */
function indicator(target: Parameters<typeof DropIndicator>[0]['target']) {
  return (
    <DropIndicator
      target={target}
      className={({ isDropTarget }) => (isDropTarget ? 'h-1 rounded bg-accent' : 'h-0')}
    />
  );
}

/** One row of a draggable list: a handle (mouse and keyboard drag, WCAG 2.5.7 has Move up/down too). */
const dragRow =
  'flex items-start gap-2 rounded-md outline-none data-[dragging]:opacity-50 data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus';

function DragHandle() {
  return (
    <Button
      slot="drag"
      className="mt-1 flex min-h-8 min-w-6 shrink-0 cursor-grab items-center justify-center rounded text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
    >
      <GripVertical aria-hidden="true" size={14} />
    </Button>
  );
}

/** Create, rename, color and delete tag categories and tags (TAG-03). */
export function ManageTagsDialog({ onEdited }: { onEdited: () => void }) {
  const { t } = useTranslation();
  const open = useUi((s) => s.dialog === 'manageTags');
  const setDialog = useUi((s) => s.setDialog);
  const queryClient = useQueryClient();
  const tags = useQuery({ queryKey: ['tags'], queryFn: () => commands.tagsList(), enabled: open });
  const [newCategory, setNewCategory] = useState('');
  const [newCategoryError, setNewCategoryError] = useState<string | null>(null);
  // Messages live inside the dialog: while a modal is open everything outside it (including the
  // app's live region) is hidden from assistive tech.
  const [message, setMessage] = useState<{ error: boolean; text: string } | null>(null);

  useEffect(() => {
    if (!open) {
      setMessage(null);
      setNewCategoryError(null);
    }
  }, [open]);

  // The lists use keyboardNavigationBehavior="tab", and react-aria then stops every key from a
  // row's children except Tab (Escape included), so the modal never sees it. Listen in the capture
  // phase on the dialog itself: Escape from a field or button inside a row still closes it.
  // Popovers are portaled outside the dialog element, so their own Escape is left alone.
  const dialogRef = useCallback(
    (el: HTMLElement | null) => {
      if (!el) {
        return;
      }
      const onKey = (e: KeyboardEvent) => {
        const target = e.target instanceof HTMLElement ? e.target : null;
        if (
          e.key === 'Escape' &&
          !e.isComposing &&
          target?.closest('[role="row"]') &&
          target.getAttribute('role') !== 'row'
        ) {
          // A name field saves on blur: blur it first so a typed name is kept in every engine.
          target.blur();
          setDialog(null);
        }
      };
      el.addEventListener('keydown', onKey, true);
      return () => el.removeEventListener('keydown', onKey, true);
    },
    [setDialog],
  );

  // After a move the list re-renders: put focus back on the button that was used (or its twin
  // when the item reached the end of the list and that button is now disabled).
  const focusAfter = useRef<string | null>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: runs when the refetched list lands
  useEffect(() => {
    const key = focusAfter.current;
    if (key === null) {
      return;
    }
    focusAfter.current = null;
    const twin = key.endsWith(':up') ? key.replace(/:up$/, ':down') : key.replace(/:down$/, ':up');
    // Next frame: the list has re-rendered and the browser has already dropped the focus from a
    // button that just became disabled (focusing earlier would be undone by that fixup).
    const frame = requestAnimationFrame(() => {
      for (const k of [key, twin]) {
        const el = document.querySelector<HTMLButtonElement>(`[data-move="${CSS.escape(k)}"]`);
        if (el && !el.disabled) {
          el.focus();
          return;
        }
      }
    });
    return () => cancelAnimationFrame(frame);
  }, [tags.data]);

  const change: Change = (p, opts = {}) =>
    p.then(
      () => {
        void queryClient.invalidateQueries({ queryKey: ['tags'] });
        void queryClient.invalidateQueries({ queryKey: ['track'] });
        onEdited();
        setMessage(opts.done ? { error: false, text: opts.done } : null);
        return null;
      },
      (e: unknown) => {
        const code = toApiError(e).code;
        const text = t(
          code === 'conflict'
            ? 'tags.duplicate'
            : code === 'invalid_input'
              ? 'tags.badName'
              : `errors.${code}`,
        );
        setMessage(opts.inline ? null : { error: true, text });
        return text;
      },
    );

  /** Saves a new category order; the status line names the new position (also for drag and drop). */
  const saveCategoryOrder = (ids: number[], name: string, index: number) =>
    void change(commands.tagCategoriesReorder(ids), {
      done: t('tags.movedTo', { name, position: index + 1, total: ids.length }),
    });
  const saveTagOrder = (category: TagCategory, ids: number[], name: string, index: number) =>
    void change(commands.tagsReorder(category.id ?? 0, ids), {
      done: t('tags.movedTo', { name, position: index + 1, total: ids.length }),
    });
  const { dragAndDropHooks: categoryDnd } = useDragAndDrop({
    getItems: (keys) =>
      [...keys].map((k) => ({
        'cf-tag-category': String(k),
        'text/plain': tags.data?.find((c) => c.id === k)?.name ?? '',
      })),
    acceptedDragTypes: ['cf-tag-category'],
    getAllowedDropOperations: () => ['move'],
    renderDropIndicator: indicator,
    onReorder: (e) => {
      const all = (tags.data ?? []).map((c) => c.id ?? 0);
      const ids = reordered(all, e.keys, e.target.key, e.target.dropPosition);
      const first = [...e.keys][0];
      if (ids.join() !== all.join() && first !== undefined) {
        saveCategoryOrder(
          ids,
          tags.data?.find((c) => c.id === first)?.name ?? '',
          ids.indexOf(Number(first)),
        );
      }
    },
  });

  return (
    <ModalOverlay
      isOpen={open}
      onOpenChange={(o) => !o && setDialog(null)}
      isDismissable
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
    >
      <Modal className="max-h-full w-full max-w-2xl overflow-y-auto rounded-lg border border-border-strong bg-surface-raised shadow-xl">
        <Dialog ref={dialogRef} className="flex flex-col gap-4 p-4 outline-none">
          <Heading slot="title" className="font-semibold text-base">
            {t('tags.manageTitle')}
          </Heading>
          <p className="text-fg-muted">{t('tags.manageIntro')}</p>
          <GridList
            aria-label={t('tags.categoriesList')}
            items={(tags.data ?? []).map((c) => ({ ...c, key: c.id ?? 0 }))}
            selectionMode="none"
            // Arrows move between rows; Tab and arrows inside the fields keep working in a row.
            keyboardNavigationBehavior="tab"
            dragAndDropHooks={categoryDnd}
            className="flex flex-col gap-4"
          >
            {(c) => {
              const all = tags.data ?? [];
              const i = all.findIndex((x) => x.id === c.id);
              return (
                <GridListItem id={c.key} textValue={c.name} className={`${dragRow} p-0`}>
                  <CategoryEditor
                    category={c}
                    change={change}
                    isFirst={i === 0}
                    isLast={i === all.length - 1}
                    moveCategory={(direction) => {
                      focusAfter.current = `cat${c.id}:${direction < 0 ? 'up' : 'down'}`;
                      saveCategoryOrder(
                        moved(
                          all.map((x) => x.id ?? 0),
                          i,
                          direction,
                        ),
                        c.name,
                        i + direction,
                      );
                    }}
                    moveTag={(tagIndex, direction) => {
                      const tag = c.tags[tagIndex];
                      if (tag === undefined) {
                        return;
                      }
                      focusAfter.current = `tag${tag.id}:${direction < 0 ? 'up' : 'down'}`;
                      saveTagOrder(
                        c,
                        moved(
                          c.tags.map((x) => x.id ?? 0),
                          tagIndex,
                          direction,
                        ),
                        tag.name,
                        tagIndex + direction,
                      );
                    }}
                    saveTagOrder={saveTagOrder}
                  />
                </GridListItem>
              );
            }}
          </GridList>
          <form
            className="flex items-start gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              if (newCategory.trim() !== '') {
                void change(commands.tagCategoryCreate(newCategory, null), {
                  done: t('tags.categoryAdded'),
                  inline: true,
                }).then((error) => {
                  setNewCategoryError(error);
                  if (error === null) {
                    setNewCategory('');
                  }
                });
              }
            }}
          >
            <TextField
              value={newCategory}
              onChange={(v) => {
                setNewCategory(v);
                setNewCategoryError(null);
              }}
              isInvalid={newCategoryError !== null}
              className="flex min-w-0 flex-1 flex-col gap-1"
            >
              <Label className="font-semibold">{t('tags.newCategory')}</Label>
              <Input placeholder={t('tags.newCategoryHint')} className={input} />
              <FieldError className={fieldError}>{newCategoryError}</FieldError>
            </TextField>
            <Button type="submit" className={`${btn} mt-6`}>
              <Plus aria-hidden="true" size={14} />
              {t('tags.addCategory')}
            </Button>
          </form>
          {/* Always rendered, so screen readers pick up changes to it. */}
          <div role="status" className="min-h-5">
            {message && !message.error && <p>{message.text}</p>}
          </div>
          {message?.error && (
            <p role="alert" className="text-danger">
              {message.text}
            </p>
          )}
          <div className="flex justify-end">
            <Button slot="close" className={btn}>
              {t('common.close')}
            </Button>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

/** A text field that saves on Enter / blur and shows a refused save inline. */
function NameField({
  value,
  label,
  visibleLabel,
  save,
}: {
  value: string;
  label: string;
  visibleLabel: boolean;
  save: (name: string) => Promise<string | null>;
}) {
  const [name, setName] = useState(value);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => setName(value), [value]);
  const commit = () => {
    if (name !== value) {
      void save(name).then(setError);
    }
  };
  return (
    <TextField
      value={name}
      onChange={(v) => {
        setName(v);
        setError(null);
      }}
      onBlur={commit}
      onKeyDown={(e) => e.key === 'Enter' && commit()}
      isInvalid={error !== null}
      {...(visibleLabel ? {} : { 'aria-label': label })}
      className="flex min-w-0 flex-1 flex-col gap-1"
    >
      {visibleLabel && <Label className="text-fg-muted text-xs">{label}</Label>}
      <Input className={input} />
      <FieldError className={fieldError}>{error}</FieldError>
    </TextField>
  );
}

function CategoryEditor({
  category,
  change,
  isFirst,
  isLast,
  moveCategory,
  moveTag,
  saveTagOrder,
}: {
  category: TagCategory;
  change: Change;
  isFirst: boolean;
  isLast: boolean;
  moveCategory: Move;
  moveTag: (index: number, direction: -1 | 1) => void;
  saveTagOrder: (category: TagCategory, ids: number[], name: string, index: number) => void;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const [newTag, setNewTag] = useState('');
  const [newTagError, setNewTagError] = useState<string | null>(null);
  const id = category.id ?? 0;
  // Tags reorder within their own category only: the drag type carries the category id.
  const dragType = `cf-tag-${id}`;
  const { dragAndDropHooks: tagDnd } = useDragAndDrop({
    getItems: (keys) => [...keys].map((k) => ({ [dragType]: String(k) })),
    acceptedDragTypes: [dragType],
    getAllowedDropOperations: () => ['move'],
    renderDropIndicator: indicator,
    onReorder: (e) => {
      const all = category.tags.map((x) => x.id ?? 0);
      const ids = reordered(all, e.keys, e.target.key, e.target.dropPosition);
      const first = [...e.keys][0];
      if (ids.join() !== all.join() && first !== undefined) {
        saveTagOrder(
          category,
          ids,
          category.tags.find((x) => x.id === first)?.name ?? '',
          ids.indexOf(Number(first)),
        );
      }
    },
  });

  return (
    <section className="flex min-w-0 flex-1 flex-col gap-2 rounded-md border border-border p-3">
      <div className="flex flex-wrap items-start gap-2">
        <DragHandle />
        <NameField
          value={category.name}
          label={t('tags.categoryName')}
          visibleLabel
          save={(name) => change(commands.tagCategoryUpdate(id, name, category.color), { inline: true })}
        />
        <div className="mt-5 w-40">
          <ColorPicker
            value={category.color}
            onChange={(c) => void change(commands.tagCategoryUpdate(id, category.name, c))}
          />
        </div>
        <div className="mt-5 flex">
          <MoveButtons
            moveKey={`cat${category.id}`}
            name={category.name}
            isFirst={isFirst}
            isLast={isLast}
            move={moveCategory}
          />
        </div>
        <ConfirmDelete
          label={t('tags.deleteCategory', { name: category.name })}
          title={t('tags.confirmDeleteCategoryTitle', { name: category.name })}
          body={t('tags.confirmDeleteCategoryBody', {
            count: category.tags.length,
            formatted: formatCount(category.tags.length, locale),
          })}
          onConfirm={() =>
            void change(commands.tagCategoryDelete(id), { done: t('tags.deleted', { name: category.name }) })
          }
        />
      </div>
      <GridList
        aria-label={t('tags.tagsList', { category: category.name })}
        items={category.tags.map((tag) => ({ ...tag, key: tag.id ?? 0 }))}
        selectionMode="none"
        keyboardNavigationBehavior="tab"
        dragAndDropHooks={tagDnd}
        className="flex flex-col gap-1"
      >
        {(tag) => {
          const i = category.tags.findIndex((x) => x.id === tag.id);
          return (
            <TagRow
              tag={tag}
              change={change}
              isFirst={i === 0}
              isLast={i === category.tags.length - 1}
              move={(direction) => moveTag(i, direction)}
            />
          );
        }}
      </GridList>
      <form
        className="flex items-start gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (newTag.trim() !== '') {
            void change(commands.tagCreate(id, newTag), {
              done: t('tags.tagAdded', { name: newTag.trim() }),
              inline: true,
            }).then((error) => {
              setNewTagError(error);
              if (error === null) {
                setNewTag('');
              }
            });
          }
        }}
      >
        <TextField
          value={newTag}
          onChange={(v) => {
            setNewTag(v);
            setNewTagError(null);
          }}
          isInvalid={newTagError !== null}
          className="flex min-w-0 flex-1 flex-col gap-1"
        >
          <Label className="text-fg-muted text-xs">{t('tags.newTagIn', { category: category.name })}</Label>
          <Input className={input} />
          <FieldError className={fieldError}>{newTagError}</FieldError>
        </TextField>
        <Button type="submit" className={`${btn} mt-5`}>
          <Plus aria-hidden="true" size={14} />
          {t('tags.addTag')}
        </Button>
      </form>
    </section>
  );
}

function TagRow({
  tag,
  change,
  isFirst,
  isLast,
  move,
}: {
  tag: TagCategory['tags'][number] & { key: number };
  change: Change;
  isFirst: boolean;
  isLast: boolean;
  move: Move;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const id = tag.id ?? 0;
  const tracks = { count: tag.count, formatted: formatCount(tag.count, locale) };
  return (
    <GridListItem id={tag.key} textValue={tag.name} className={dragRow}>
      <DragHandle />
      <NameField
        value={tag.name}
        label={t('tags.tagName')}
        visibleLabel={false}
        save={(name) => change(commands.tagRename(id, name), { inline: true })}
      />
      <span className="mt-2 shrink-0 text-fg-muted text-xs tabular-nums">{t('tags.count', tracks)}</span>
      <MoveButtons moveKey={`tag${tag.id}`} name={tag.name} isFirst={isFirst} isLast={isLast} move={move} />
      <ConfirmDelete
        label={t('tags.deleteTag', { name: tag.name })}
        title={t('tags.confirmDeleteTagTitle', { name: tag.name })}
        body={t('tags.confirmDeleteTagBody', tracks)}
        onConfirm={() => void change(commands.tagDelete(id), { done: t('tags.deleted', { name: tag.name }) })}
      />
    </GridListItem>
  );
}

/**
 * Deleting a tag can't be undone, so it asks in an alert dialog that names what goes, starts on
 * Cancel and labels the destructive button with the item (UX.md §1) — never a repeat press in place.
 */
function ConfirmDelete({
  label,
  title,
  body,
  onConfirm,
}: {
  label: string;
  title: string;
  body: string;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();
  return (
    <DialogTrigger>
      <Button
        aria-label={label}
        className="flex min-h-8 min-w-8 shrink-0 items-center justify-center rounded text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
      >
        <Trash2 aria-hidden="true" size={14} />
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
                  {title}
                </Heading>
                <p>{body}</p>
                <div className="flex justify-end gap-2">
                  <Button autoFocus slot="close" className={btn}>
                    {t('common.cancel')}
                  </Button>
                  <Button
                    onPress={() => {
                      close();
                      onConfirm();
                    }}
                    className="min-h-8 rounded-md border border-danger px-3 font-semibold text-danger outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2"
                  >
                    {label}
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
