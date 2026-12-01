import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Plus, Trash2 } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Button, Dialog, Heading, Input, Label, Modal, ModalOverlay, TextField } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands, type TagCategory_Serialize as TagCategory } from '../../bindings';
import { toApiError } from '../../lib/api';
import { formatCount } from '../../lib/format';
import { ColorPicker } from '../edit/quickTags';

const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const input =
  'min-h-8 w-full min-w-0 rounded-md border border-border-strong bg-bg px-2 outline-none focus:outline-2 focus:outline-focus';

/** Create, rename, color and delete tag categories and tags (TAG-03). Deleting asks twice. */
export function ManageTagsDialog({ onEdited }: { onEdited: () => void }) {
  const { t } = useTranslation();
  const open = useUi((s) => s.dialog === 'manageTags');
  const setDialog = useUi((s) => s.setDialog);
  const setStatus = useUi((s) => s.setStatus);
  const queryClient = useQueryClient();
  const tags = useQuery({ queryKey: ['tags'], queryFn: () => commands.tagsList(), enabled: open });
  const [newCategory, setNewCategory] = useState('');

  /** Runs a change, then refreshes tags, the grid and the inspector; errors go to the live region. */
  const change = (p: Promise<unknown>, done?: string) =>
    p.then(
      () => {
        void queryClient.invalidateQueries({ queryKey: ['tags'] });
        void queryClient.invalidateQueries({ queryKey: ['track'] });
        onEdited();
        if (done) {
          setStatus(done);
        }
      },
      (e) => {
        const code = toApiError(e).code;
        setStatus(
          t(
            code === 'conflict'
              ? 'tags.duplicate'
              : code === 'invalid_input'
                ? 'tags.badName'
                : `errors.${code}`,
          ),
        );
      },
    );

  return (
    <ModalOverlay
      isOpen={open}
      onOpenChange={(o) => !o && setDialog(null)}
      isDismissable
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
    >
      <Modal className="max-h-full w-full max-w-2xl overflow-y-auto rounded-lg border border-border-strong bg-surface-raised shadow-xl">
        <Dialog className="flex flex-col gap-4 p-4 outline-none">
          <Heading slot="title" className="font-semibold text-base">
            {t('tags.manageTitle')}
          </Heading>
          <p className="text-fg-muted">{t('tags.manageIntro')}</p>
          {(tags.data ?? []).map((c) => (
            <CategoryEditor key={c.id} category={c} change={change} />
          ))}
          <form
            className="flex items-end gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              if (newCategory.trim() !== '') {
                void change(commands.tagCategoryCreate(newCategory, null), t('tags.categoryAdded')).then(() =>
                  setNewCategory(''),
                );
              }
            }}
          >
            <TextField
              value={newCategory}
              onChange={setNewCategory}
              className="flex min-w-0 flex-1 flex-col gap-1"
            >
              <Label className="font-semibold">{t('tags.newCategory')}</Label>
              <Input placeholder={t('tags.newCategoryHint')} className={input} />
            </TextField>
            <Button type="submit" className={btn}>
              <Plus aria-hidden="true" size={14} />
              {t('tags.addCategory')}
            </Button>
          </form>
          <div className="flex justify-end">
            <Button slot="close" className={btn}>
              {t('remap.close')}
            </Button>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

function CategoryEditor({
  category,
  change,
}: {
  category: TagCategory;
  change: (p: Promise<unknown>, done?: string) => Promise<void>;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const [name, setName] = useState(category.name);
  const [newTag, setNewTag] = useState('');
  useEffect(() => setName(category.name), [category.name]);
  const id = category.id ?? 0;
  const tracks = category.tags.reduce((n, g) => n + g.count, 0);

  return (
    <section aria-label={category.name} className="flex flex-col gap-2 rounded-md border border-border p-3">
      <div className="flex flex-wrap items-end gap-2">
        <TextField
          value={name}
          onChange={setName}
          onBlur={() =>
            name !== category.name && void change(commands.tagCategoryUpdate(id, name, category.color))
          }
          onKeyDown={(e) =>
            e.key === 'Enter' &&
            name !== category.name &&
            void change(commands.tagCategoryUpdate(id, name, category.color))
          }
          className="flex min-w-0 flex-1 flex-col gap-1"
        >
          <Label className="text-fg-muted text-xs">{t('tags.categoryName')}</Label>
          <Input className={input} />
        </TextField>
        <div className="w-40">
          <ColorPicker
            value={category.color}
            onChange={(c) => void change(commands.tagCategoryUpdate(id, category.name, c))}
          />
        </div>
        <ConfirmDelete
          label={t('tags.deleteCategory', { name: category.name })}
          confirm={t('tags.confirmDeleteCategory', { formatted: formatCount(tracks, locale) })}
          onConfirm={() =>
            void change(commands.tagCategoryDelete(id), t('tags.deleted', { name: category.name }))
          }
        />
      </div>
      <ul className="flex flex-col gap-1">
        {category.tags.map((tag) => (
          <TagRow key={tag.id} tag={tag} change={change} />
        ))}
      </ul>
      <form
        className="flex items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (newTag.trim() !== '') {
            void change(commands.tagCreate(id, newTag), t('tags.tagAdded', { name: newTag.trim() })).then(
              () => setNewTag(''),
            );
          }
        }}
      >
        <TextField value={newTag} onChange={setNewTag} className="flex min-w-0 flex-1 flex-col gap-1">
          <Label className="text-fg-muted text-xs">{t('tags.newTagIn', { category: category.name })}</Label>
          <Input className={input} />
        </TextField>
        <Button type="submit" className={btn}>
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
}: {
  tag: TagCategory['tags'][number];
  change: (p: Promise<unknown>, done?: string) => Promise<void>;
}) {
  const { t, i18n } = useTranslation();
  const [name, setName] = useState(tag.name);
  useEffect(() => setName(tag.name), [tag.name]);
  const id = tag.id ?? 0;
  const save = () => name !== tag.name && void change(commands.tagRename(id, name));
  return (
    <li className="flex items-center gap-2">
      <TextField
        aria-label={t('tags.tagName')}
        value={name}
        onChange={setName}
        onBlur={save}
        onKeyDown={(e) => e.key === 'Enter' && save()}
        className="min-w-0 flex-1"
      >
        <Input className={input} />
      </TextField>
      <span className="shrink-0 text-fg-muted text-xs tabular-nums">
        {t('tags.count', {
          count: tag.count,
          formatted: formatCount(tag.count, i18n.resolvedLanguage ?? 'en'),
        })}
      </span>
      <ConfirmDelete
        label={t('tags.deleteTag', { name: tag.name })}
        confirm={t('tags.confirmDeleteTag', {
          formatted: formatCount(tag.count, i18n.resolvedLanguage ?? 'en'),
        })}
        onConfirm={() => void change(commands.tagDelete(id), t('tags.deleted', { name: tag.name }))}
      />
    </li>
  );
}

/** Delete in two presses: the first turns the button into an explicit confirmation. */
function ConfirmDelete({
  label,
  confirm,
  onConfirm,
}: {
  label: string;
  confirm: string;
  onConfirm: () => void;
}) {
  const [armed, setArmed] = useState(false);
  return armed ? (
    <Button
      autoFocus
      onPress={onConfirm}
      onBlur={() => setArmed(false)}
      className="min-h-8 shrink-0 rounded-md border border-danger px-2 text-danger outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
    >
      {confirm}
    </Button>
  ) : (
    <Button
      onPress={() => setArmed(true)}
      aria-label={label}
      className="flex min-h-8 min-w-8 shrink-0 items-center justify-center rounded text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
    >
      <Trash2 aria-hidden="true" size={14} />
    </Button>
  );
}
