import { useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Bookmark,
  Copy,
  FileWarning,
  HeartPulse,
  History,
  Inbox,
  Library,
  RefreshCw,
  Settings,
  Shapes,
  Tags,
  Users,
  Wand2,
  X,
} from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import { Button, Header, ListBox, ListBoxItem, ListBoxSection, type Selection } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi, type View } from '../../app/store';
import { commands, type SavedView } from '../../bindings';
import { toApiError } from '../../lib/api';
import { formatCount } from '../../lib/format';
import { useEnsureScan } from '../fixes/QuickFixesView';
import { PlaylistTree } from '../playlists/components/PlaylistTree';

const ITEM =
  'flex min-h-7 cursor-default items-center gap-2 rounded-md px-2 text-fg outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[hovered]:bg-surface-raised data-[selected]:bg-selection data-[selected]:text-selection-fg data-[selected]:font-semibold';

function Item({
  id,
  icon,
  label,
  badge,
  badgeLabel,
}: {
  id: View;
  icon: ReactNode;
  label: string;
  badge?: string | undefined;
  /** Screen-reader wording for the badge ("1,234 suggestions"). */
  badgeLabel?: string | undefined;
}) {
  return (
    <ListBoxItem id={id} textValue={label} className={ITEM}>
      {icon}
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {badge && <span className="shrink-0 text-xs tabular-nums">{badge}</span>}
      {badgeLabel && <span className="sr-only">{badgeLabel}</span>}
    </ListBoxItem>
  );
}

/** Left navigation (UX.md §4). Keyboard: arrows move, Enter/Space selects (RAC ListBox). */
export function Sidebar() {
  const { t, i18n } = useTranslation();
  // Quick Fix counts (scanned once per session in the background).
  const fixTotal = (useEnsureScan().data?.counts ?? []).reduce((n, c) => n + c.count, 0);
  const view = useUi((s) => s.view);
  const listId = useUi((s) => s.listId);
  const setView = useUi((s) => s.setView);
  const onSelectionChange = (keys: Selection) => {
    const [key] = keys === 'all' ? [] : [...keys];
    if (typeof key === 'string') {
      setView(key as View);
    }
  };
  const header = 'px-2 pt-4 pb-1 font-semibold text-fg-muted text-xs uppercase tracking-wide';
  return (
    <nav aria-label={t('nav.label')} className="h-full overflow-auto border-border border-r bg-surface p-2">
      <ListBox
        aria-label={t('nav.views')}
        selectionMode="single"
        // A list in view selects nothing here, so pressing Library brings the library back.
        selectedKeys={listId === null ? [view] : []}
        onSelectionChange={onSelectionChange}
        className="flex flex-col gap-0.5 outline-none"
      >
        <ListBoxSection aria-label={t('nav.libraryGroup')}>
          <Item id="home" icon={<HeartPulse aria-hidden="true" size={16} />} label={t('nav.home')} />
          <Item id="library" icon={<Library aria-hidden="true" size={16} />} label={t('nav.library')} />
          <Item id="incoming" icon={<Inbox aria-hidden="true" size={16} />} label={t('nav.incoming')} />
        </ListBoxSection>
        <ListBoxSection>
          <Header className={header}>{t('nav.tools')}</Header>
          <Item
            id="quickFixes"
            icon={<Wand2 aria-hidden="true" size={16} />}
            label={t('nav.quickFixes')}
            badge={fixTotal > 0 ? formatCount(fixTotal, i18n.resolvedLanguage ?? 'en') : undefined}
            badgeLabel={
              fixTotal > 0
                ? t('nav.fixesBadge', {
                    count: fixTotal,
                    formatted: formatCount(fixTotal, i18n.resolvedLanguage ?? 'en'),
                  })
                : undefined
            }
          />
          <Item id="genres" icon={<Shapes aria-hidden="true" size={16} />} label={t('nav.genres')} />
          <Item id="artists" icon={<Users aria-hidden="true" size={16} />} label={t('nav.artists')} />
          <Item id="customTags" icon={<Tags aria-hidden="true" size={16} />} label={t('nav.customTags')} />
          <Item id="duplicates" icon={<Copy aria-hidden="true" size={16} />} label={t('nav.duplicates')} />
          <Item id="broken" icon={<FileWarning aria-hidden="true" size={16} />} label={t('nav.broken')} />
          <Item id="sync" icon={<RefreshCw aria-hidden="true" size={16} />} label={t('nav.sync')} />
          <Item id="backups" icon={<History aria-hidden="true" size={16} />} label={t('nav.backups')} />
        </ListBoxSection>
      </ListBox>
      <SavedViews header={header} />
      <PlaylistTree header={header} />
      <ListBox
        aria-label={t('nav.app')}
        selectionMode="single"
        selectedKeys={listId === null ? [view] : []}
        onSelectionChange={onSelectionChange}
        className="mt-4 flex flex-col gap-0.5 border-border border-t pt-2 outline-none"
      >
        <Item id="settings" icon={<Settings aria-hidden="true" size={16} />} label={t('nav.settings')} />
      </ListBox>
    </nav>
  );
}

/**
 * Saved views (LIB-03): apply with one press; remove with the × next to it. A removed view leaves
 * an Undo button in its place, which takes the focus (the × it came from is gone).
 */
function SavedViews({ header }: { header: string }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const applyView = useUi((s) => s.applyView);
  const setStatus = useUi((s) => s.setStatus);
  const setError = useUi((s) => s.setError);
  const views = useQuery({ queryKey: ['views'], queryFn: () => commands.viewsList() });
  const [removed, setRemoved] = useState<{ view: SavedView; index: number } | null>(null);
  const [focusView, setFocusView] = useState<string | null>(null);
  const list = views.data ?? [];
  // After Undo the focused button is gone: focus the restored view once it's listed again.
  useEffect(() => {
    if (focusView !== null && list.some((v) => v.name === focusView)) {
      document.querySelector<HTMLElement>(`[data-view="${CSS.escape(focusView)}"]`)?.focus();
      setFocusView(null);
    }
  }, [focusView, list]);
  if (list.length === 0 && removed === null) {
    return null;
  }
  const restore = (view: SavedView) =>
    commands.viewsSave(view).then(
      (next) => {
        queryClient.setQueryData(['views'], next);
        setRemoved(null);
        setFocusView(view.name);
        setStatus(t('views.restored', { name: view.name }));
      },
      (e) => setError(t(`errors.${toApiError(e).code}`)),
    );
  const rows: ({ kind: 'view'; view: SavedView } | { kind: 'removed'; view: SavedView })[] = list.map(
    (view) => ({ kind: 'view', view }),
  );
  if (removed) {
    rows.splice(Math.min(removed.index, rows.length), 0, { kind: 'removed', view: removed.view });
  }
  return (
    <section aria-labelledby="saved-views">
      <h2 id="saved-views" className={header}>
        {t('views.title')}
      </h2>
      <ul className="flex flex-col gap-0.5">
        {rows.map(({ kind, view: v }, index) =>
          kind === 'removed' ? (
            <li key={`removed-${v.name}`} className="flex items-center gap-1 px-2">
              <span className="min-w-0 flex-1 truncate text-fg-muted">
                {t('views.deleted', { name: v.name })}
              </span>
              <Button
                autoFocus
                aria-label={t('views.undoDeleteLabel', { name: v.name })}
                onPress={() => void restore(v)}
                className="min-h-6 shrink-0 rounded px-1.5 font-semibold outline-none data-[hovered]:bg-surface-raised data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
              >
                {t('views.undoDelete')}
              </Button>
            </li>
          ) : (
            <li key={v.name} className="group flex items-center">
              <Button
                data-view={v.name}
                onPress={() => {
                  applyView(v);
                  setStatus(t('views.applied', { name: v.name }));
                }}
                className="flex min-h-7 min-w-0 flex-1 items-center gap-2 rounded-md px-2 text-left outline-none data-[hovered]:bg-surface-raised data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
              >
                <Bookmark aria-hidden="true" size={16} className="shrink-0" />
                <span className="truncate">{v.name}</span>
              </Button>
              <Button
                aria-label={t('views.delete', { name: v.name })}
                onPress={() =>
                  commands.viewsDelete(v.name).then(
                    (next) => {
                      queryClient.setQueryData(['views'], next);
                      setRemoved({ view: v, index });
                      setStatus(t('views.deleted', { name: v.name }));
                    },
                    (e) => setError(t(`errors.${toApiError(e).code}`)),
                  )
                }
                className="flex min-h-6 min-w-6 items-center justify-center rounded text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
              >
                <X aria-hidden="true" size={14} />
              </Button>
            </li>
          ),
        )}
      </ul>
    </section>
  );
}
