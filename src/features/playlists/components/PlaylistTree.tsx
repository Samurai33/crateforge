import { useQuery } from '@tanstack/react-query';
import {
  AlertTriangle,
  ChevronRight,
  Folder,
  GripVertical,
  ListMusic,
  MoreHorizontal,
  Plus,
  Search,
  Trash2,
  Zap,
} from 'lucide-react';
import { type ReactElement, useMemo, useState } from 'react';
import {
  Button,
  DropIndicator,
  Input,
  type Key,
  Menu,
  MenuItem,
  MenuSection,
  MenuTrigger,
  Popover,
  Header as RacHeader,
  SearchField,
  Separator,
  Tree,
  TreeItem,
  TreeItemContent,
  useDragAndDrop,
} from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../../app/store';
import { commands, type ListKind } from '../../../bindings';
import { formatCount } from '../../../lib/format';
import { sourceOf } from '../../library/useTrackWindow';
import {
  buildTree,
  filterTree,
  listPaths,
  type Names,
  type TreeNode,
  useAddToList,
  useListAction,
  useLists,
  useRuleChips,
} from '../api';
import { useListUi } from '../store';
import { TEMPLATES } from '../templates';

/** Drag type of rows dragged out of the track grid: JSON `{ ranges: [start, end][] }`. */
export const TRACKS_TYPE = 'application/x-crateforge-tracks';
/** Drag type of a list dragged inside the tree. */
const LIST_TYPE = 'application/x-crateforge-list';

const iconBtn =
  'flex min-h-6 min-w-6 shrink-0 items-center justify-center rounded text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus';
const menu = 'min-w-48 rounded-md border border-border-strong bg-surface-raised p-1 shadow-lg outline-none';
const menuItem =
  'flex cursor-default items-center gap-2 rounded px-2 py-1 outline-none data-[focused]:bg-selection data-[focused]:text-selection-fg data-[disabled]:opacity-50';

function KindIcon({ kind }: { kind: ListKind }) {
  const Icon = kind === 'folder' ? Folder : kind === 'smart' ? Zap : ListMusic;
  return <Icon aria-hidden="true" size={16} className="shrink-0" />;
}

/**
 * Playlists, folders and smartlists in the sidebar (PL-01/02/08). Keyboard: arrows move, ←/→
 * collapse/expand, Enter/Space opens; every drag (reorder, move into a folder, drop tracks) has a
 * menu alternative ("Move to…", "Add to playlist…").
 */
export function PlaylistTree({ header }: { header: string }) {
  const { t, i18n } = useTranslation();
  const lists = useLists();
  const tags = useQuery({ queryKey: ['tags'], queryFn: () => commands.tagsList() });
  const listId = useUi((s) => s.listId);
  const setList = useUi((s) => s.setList);
  const openDialog = useListUi((s) => s.open);
  const action = useListAction();
  const addToList = useAddToList();
  const [query, setQuery] = useState('');
  const [expanded, setExpanded] = useState<Set<Key>>(new Set());

  const flat = lists.data ?? [];
  const byId = useMemo(
    () => new Map(flat.flatMap((n) => (n.id === null ? [] : [[n.id, n] as const]))),
    [flat],
  );
  const tree = useMemo(() => filterTree(buildTree(flat), query), [flat, query]);
  const names: Names = useMemo(
    () => ({
      lists: listPaths(flat),
      tags: new Map(
        (tags.data ?? []).flatMap((c) =>
          c.tags.flatMap((g) => (g.id === null ? [] : [[g.id, g.name] as const])),
        ),
      ),
    }),
    [flat, tags.data],
  );
  // While searching, show every match: expand all folders.
  const expandedKeys = query.trim() === '' ? expanded : new Set<Key>(flat.map((n) => n.id ?? -1));

  const siblingsOf = (parent: number | null) => flat.filter((n) => n.parent === parent && n.id !== null);

  /** Accessible name of a row: name, kind, size, repeats (the icons are hidden). */
  const rowLabel = (node: TreeNode) =>
    [
      node.name,
      t(`lists.kind.${node.kind}`),
      node.tracks === null
        ? null
        : t('lists.trackCount', {
            count: node.tracks,
            formatted: formatCount(node.tracks, i18n.resolvedLanguage ?? 'en'),
          }),
      node.duplicates ? t('lists.hasDuplicates') : null,
    ]
      .filter(Boolean)
      .join(', ');

  const { dragAndDropHooks } = useDragAndDrop({
    // Visible line between rows for "before/after" drops (drops "on" a row outline it).
    renderDropIndicator: (target) => (
      <DropIndicator target={target} className="h-0.5 rounded data-[drop-target]:bg-accent" />
    ),
    getItems: (keys) =>
      [...keys].map((key) => ({ [LIST_TYPE]: String(key), 'text/plain': byId.get(Number(key))?.name ?? '' })),
    acceptedDragTypes: [LIST_TYPE, TRACKS_TYPE],
    getDropOperation: (target, types) => {
      if (target.type !== 'item') {
        return 'cancel';
      }
      const node = byId.get(Number(target.key));
      if (types.has(TRACKS_TYPE)) {
        return target.dropPosition === 'on' && node?.kind === 'playlist' ? 'copy' : 'cancel';
      }
      return target.dropPosition === 'on' && node?.kind !== 'folder' ? 'cancel' : 'move';
    },
    onMove: (e) => {
      const id = Number([...e.keys][0]);
      const target = byId.get(Number(e.target.key));
      if (!target || target.id === null || Number.isNaN(id)) {
        return;
      }
      let parent: number | null;
      let index: number;
      if (e.target.dropPosition === 'on') {
        parent = target.id;
        index = siblingsOf(target.id).length;
      } else {
        parent = target.parent;
        const siblings = siblingsOf(parent).filter((n) => n.id !== id);
        const at = siblings.findIndex((n) => n.id === target.id);
        index = e.target.dropPosition === 'before' ? at : at + 1;
      }
      void action(
        () => commands.listMove(id, parent, Math.max(0, index)),
        t('lists.moved', { name: byId.get(id)?.name ?? '' }),
      );
    },
    onItemDrop: async (e) => {
      const target = byId.get(Number(e.target.key));
      if (e.target.dropPosition !== 'on' || target?.kind !== 'playlist' || target.id === null) {
        return;
      }
      const item = e.items.find((i) => i.kind === 'text' && i.types.has(TRACKS_TYPE));
      if (item?.kind !== 'text') {
        return;
      }
      const ranges = parseRanges(await item.getText(TRACKS_TYPE));
      if (ranges.length === 0) {
        return;
      }
      const { search, sort, listId: from } = useUi.getState();
      const ids = await action(async () =>
        (
          await commands.libraryTrackIds(
            {
              offset: 0,
              limit: 1,
              sort,
              search: search.trim() === '' ? null : search,
              source: sourceOf(from),
            },
            ranges,
          )
        ).filter((v): v is number => v !== null),
      );
      if (ids) {
        await addToList(target.id, target.name, ids);
      }
    },
  });

  const renderNode = (node: TreeNode): ReactElement => (
    <TreeItem
      key={node.id}
      id={node.id}
      textValue={node.name}
      aria-label={rowLabel(node)}
      className="group cursor-default rounded-md outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[hovered]:bg-surface-raised data-[selected]:bg-selection data-[selected]:text-selection-fg data-[drop-target]:outline-2 data-[drop-target]:outline-accent"
    >
      <TreeItemContent>
        {({ isExpanded, hasChildItems, level }) => (
          <ListRow
            node={node}
            names={names}
            level={level}
            expanded={isExpanded}
            hasChildren={hasChildItems}
          />
        )}
      </TreeItemContent>
      {node.children.map(renderNode)}
    </TreeItem>
  );

  return (
    <section aria-labelledby="playlists-heading" className="flex flex-col gap-1">
      <div className="flex items-center pr-1">
        <h2 id="playlists-heading" className={`${header} flex-1`}>
          {t('nav.playlists')}
        </h2>
        <NewListMenu parent={null} />
      </div>
      {flat.length > 0 && (
        <SearchField
          aria-label={t('lists.search')}
          value={query}
          onChange={setQuery}
          className="mx-1 flex min-h-7 items-center gap-1.5 rounded-md border border-border-strong bg-bg px-2 focus-within:outline-2 focus-within:outline-focus"
        >
          <Search aria-hidden="true" size={14} className="shrink-0 text-fg-muted" />
          <Input placeholder={t('lists.search')} className="w-full min-w-0 bg-transparent outline-none" />
        </SearchField>
      )}
      {flat.length === 0 ? (
        <p className="flex items-center gap-2 px-2 text-fg-muted">
          <ListMusic aria-hidden="true" size={16} />
          {t('nav.noPlaylists')}
        </p>
      ) : (
        <Tree
          id="playlist-tree"
          aria-label={t('nav.playlists')}
          selectionMode="single"
          selectedKeys={listId === null ? [] : [listId]}
          onSelectionChange={(keys) => {
            const [key] = keys === 'all' ? [] : [...keys];
            if (key !== undefined) {
              setList(Number(key));
            }
          }}
          expandedKeys={expandedKeys}
          onExpandedChange={setExpanded}
          dragAndDropHooks={dragAndDropHooks}
          renderEmptyState={() => <p className="px-2 text-fg-muted">{t('lists.noMatch')}</p>}
          className="flex flex-col gap-0.5 outline-none"
        >
          {tree.map(renderNode)}
        </Tree>
      )}
      <Button
        onPress={() => openDialog({ kind: 'deleted' })}
        className="flex min-h-7 items-center gap-2 rounded-md px-2 text-fg-muted outline-none data-[hovered]:bg-surface-raised data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
      >
        <Trash2 aria-hidden="true" size={16} />
        {t('lists.recentlyDeleted')}
      </Button>
    </section>
  );
}

function parseRanges(text: string): [number, number][] {
  try {
    const value: unknown = JSON.parse(text);
    const ranges = (value as { ranges?: unknown }).ranges;
    if (!Array.isArray(ranges) || ranges.length > 100_000) {
      return [];
    }
    return ranges.filter(
      (r): r is [number, number] =>
        Array.isArray(r) && r.length === 2 && Number.isInteger(r[0]) && Number.isInteger(r[1]),
    );
  } catch {
    return [];
  }
}

/** One row: icon, name, count, duplicate warning, actions; a smartlist's rule chips underneath. */
function ListRow({
  node,
  names,
  level,
  expanded,
  hasChildren,
}: {
  node: TreeNode;
  names: Names;
  level: number;
  expanded: boolean;
  hasChildren: boolean;
}) {
  const { t, i18n } = useTranslation();
  const chips = useRuleChips(node.rules, names);
  return (
    <div className="flex flex-col py-0.5" style={{ paddingInlineStart: `${(level - 1) * 0.75}rem` }}>
      <div className="flex min-h-6 items-center gap-1.5 px-1">
        {hasChildren ? (
          <Button
            slot="chevron"
            aria-label={t(expanded ? 'lists.collapse' : 'lists.expand')}
            className={iconBtn}
          >
            <ChevronRight
              aria-hidden="true"
              size={14}
              className={`transition-transform motion-reduce:transition-none ${expanded ? 'rotate-90' : ''}`}
            />
          </Button>
        ) : (
          <span className="w-6 shrink-0" />
        )}
        <Button slot="drag" aria-label={t('lists.dragHandle', { name: node.name })} className={iconBtn}>
          <GripVertical aria-hidden="true" size={12} />
        </Button>
        <KindIcon kind={node.kind} />
        <span className="min-w-0 flex-1 truncate">{node.name}</span>
        {node.duplicates && (
          <span className="flex shrink-0 items-center text-fg-muted group-data-[selected]:text-selection-fg">
            <AlertTriangle aria-hidden="true" size={13} />
            <span className="sr-only">{t('lists.hasDuplicates')}</span>
          </span>
        )}
        {node.tracks !== null && (
          <span className="shrink-0 text-fg-muted text-xs tabular-nums group-data-[selected]:text-selection-fg">
            {formatCount(node.tracks, i18n.resolvedLanguage ?? 'en')}
          </span>
        )}
        <ListMenu node={node} />
      </div>
      {chips.length > 0 && (
        <span className="truncate pl-20 text-fg-muted text-xs group-data-[selected]:text-selection-fg">
          {chips.join(' · ')}
        </span>
      )}
    </div>
  );
}

/** "New" menu: playlist, smartlist (empty or from a template) or folder, inside `parent`. */
export function NewListMenu({ parent }: { parent: number | null }) {
  const { t } = useTranslation();
  const open = useListUi((s) => s.open);
  return (
    <MenuTrigger>
      <Button aria-label={t('lists.new')} className={iconBtn}>
        <Plus aria-hidden="true" size={16} />
      </Button>
      {/* Beside the button, never over it: in a short window a menu clamped onto the trigger would
          take the release of the opening press as a pick (react-aria selects on press up). */}
      <Popover placement="end top">
        <Menu
          className={menu}
          onAction={(key) => {
            const k = String(key);
            if (k === 'playlist' || k === 'folder') {
              open({ kind: 'create', list: k, parent });
            } else if (k === 'smart') {
              open({
                kind: 'rules',
                id: null,
                name: '',
                parent,
                rules: { match: 'all', rules: [], limit: null },
              });
            } else {
              const tpl = TEMPLATES.find((x) => x.id === k);
              if (tpl) {
                open({
                  kind: 'rules',
                  id: null,
                  name: t(`smart.templates.${tpl.id}`),
                  parent,
                  rules: tpl.rules,
                });
              }
            }
          }}
        >
          <MenuItem id="playlist" className={menuItem}>
            <ListMusic aria-hidden="true" size={14} />
            {t('lists.newPlaylist')}
          </MenuItem>
          <MenuItem id="smart" className={menuItem}>
            <Zap aria-hidden="true" size={14} />
            {t('lists.newSmartlist')}
          </MenuItem>
          <MenuItem id="folder" className={menuItem}>
            <Folder aria-hidden="true" size={14} />
            {t('lists.newFolder')}
          </MenuItem>
          <Separator className="my-1 border-border border-t" />
          <MenuSection>
            <RacHeader className="px-2 py-1 font-semibold text-fg-muted text-xs">
              {t('smart.starters')}
            </RacHeader>
            {TEMPLATES.map((tpl) => (
              <MenuItem key={tpl.id} id={tpl.id} className={menuItem}>
                <Zap aria-hidden="true" size={14} />
                {t(`smart.templates.${tpl.id}`)}
              </MenuItem>
            ))}
          </MenuSection>
        </Menu>
      </Popover>
    </MenuTrigger>
  );
}

/** Per-list actions (also the keyboard path for drag and drop). */
function ListMenu({ node }: { node: TreeNode }) {
  const { t } = useTranslation();
  const open = useListUi((s) => s.open);
  const action = useListAction();
  const { i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const setStatus = useUi((s) => s.setStatus);
  // Place among its siblings: the keyboard path for reordering (2.5.7).
  const all = useLists().data ?? [];
  const sibs = all.filter((n) => n.parent === node.parent);
  const index = sibs.findIndex((n) => n.id === node.id);
  const siblings = sibs.length;
  const run = async (key: Key) => {
    switch (String(key)) {
      case 'newPlaylist':
        open({ kind: 'create', list: 'playlist', parent: node.id });
        break;
      case 'newSmart':
        open({
          kind: 'rules',
          id: null,
          name: '',
          parent: node.id,
          rules: { match: 'all', rules: [], limit: null },
        });
        break;
      case 'newFolder':
        open({ kind: 'create', list: 'folder', parent: node.id });
        break;
      case 'rules': {
        const rules = await action(() => commands.listRules(node.id));
        if (rules) {
          open({ kind: 'rules', id: node.id, name: node.name, parent: node.parent, rules });
        }
        break;
      }
      case 'rename':
        open({ kind: 'rename', id: node.id, name: node.name });
        break;
      case 'duplicate':
        open({
          kind: 'duplicate',
          id: node.id,
          name: t('lists.copyName', { name: node.name }),
          asPlaylist: false,
        });
        break;
      case 'freeze':
        open({
          kind: 'duplicate',
          id: node.id,
          name: t('lists.copyName', { name: node.name }),
          asPlaylist: true,
        });
        break;
      case 'dedupe': {
        const removed = await action(() => commands.listDedupe(node.id));
        if (removed !== undefined) {
          setStatus(
            t('lists.deduped', { name: node.name, count: removed, formatted: formatCount(removed, locale) }),
          );
        }
        break;
      }
      case 'moveUp':
      case 'moveDown': {
        const to = index + (String(key) === 'moveUp' ? -1 : 1);
        void action(() => commands.listMove(node.id, node.parent, to), t('lists.moved', { name: node.name }));
        break;
      }
      case 'move':
        open({ kind: 'move', id: node.id, name: node.name });
        break;
      case 'delete': {
        const done = await action(
          () => commands.listDelete(node.id),
          t('lists.deleted', { name: node.name }),
        );
        if (done !== undefined) {
          // The row (and the button that had focus) is gone: focus the tree instead of <body>.
          setTimeout(() => document.querySelector<HTMLElement>('#playlist-tree [role="row"]')?.focus(), 50);
        }
        break;
      }
      default:
    }
  };
  return (
    <MenuTrigger>
      <Button aria-label={t('lists.actions', { name: node.name })} className={iconBtn}>
        <MoreHorizontal aria-hidden="true" size={14} />
      </Button>
      {/* Beside the button, never over it: in a short window a menu clamped onto the trigger would
          take the release of the opening press as a pick (react-aria selects on press up). */}
      <Popover placement="end top">
        <Menu className={menu} onAction={(key) => void run(key)}>
          {node.kind === 'folder' && (
            <MenuSection>
              <MenuItem id="newPlaylist" className={menuItem}>
                {t('lists.newPlaylistHere')}
              </MenuItem>
              <MenuItem id="newSmart" className={menuItem}>
                {t('lists.newSmartlistHere')}
              </MenuItem>
              <MenuItem id="newFolder" className={menuItem}>
                {t('lists.newFolderHere')}
              </MenuItem>
            </MenuSection>
          )}
          {node.kind === 'smart' && (
            <MenuItem id="rules" className={menuItem}>
              {t('smart.edit')}
            </MenuItem>
          )}
          <MenuItem id="rename" className={menuItem}>
            {t('lists.rename')}
          </MenuItem>
          {node.kind !== 'folder' && (
            <MenuItem id="duplicate" className={menuItem}>
              {t('lists.duplicate')}
            </MenuItem>
          )}
          {node.kind === 'smart' && (
            <MenuItem id="freeze" className={menuItem}>
              {t('lists.duplicateAsPlaylist')}
            </MenuItem>
          )}
          {node.duplicates && (
            <MenuItem id="dedupe" className={menuItem}>
              {t('lists.removeDuplicates')}
            </MenuItem>
          )}
          <MenuItem id="moveUp" isDisabled={index <= 0} className={menuItem}>
            {t('lists.moveUp')}
          </MenuItem>
          <MenuItem id="moveDown" isDisabled={index >= siblings - 1} className={menuItem}>
            {t('lists.moveDown')}
          </MenuItem>
          <MenuItem id="move" className={menuItem}>
            {t('lists.moveTo')}
          </MenuItem>
          <MenuItem id="delete" className={menuItem}>
            {t('lists.delete')}
          </MenuItem>
        </Menu>
      </Popover>
    </MenuTrigger>
  );
}
