import { useQueryClient } from '@tanstack/react-query';
import { AlertTriangle, Construction, Info, X } from 'lucide-react';
import {
  type FocusEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { Button } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import {
  commands,
  events,
  type JobInfo,
  type TrackColumn,
  type TrackRow_Serialize as TrackRow,
} from '../bindings';
import { BACKUPS_KEY, useBackupNow, useSaveDiagnostics } from '../features/backups/api';
import { BackupsView } from '../features/backups/BackupsView';
import { BrokenView } from '../features/broken/BrokenView';
import { DuplicatesView } from '../features/duplicates/DuplicatesView';
import { BulkEditDialog } from '../features/edit/BulkEditDialog';
import { FindReplaceDialog } from '../features/edit/FindReplaceDialog';
import { useQuickTags } from '../features/edit/quickTags';
import { RecipeDialog } from '../features/edit/RecipeDialog';
import { targetIds } from '../features/edit/shared';
import { useFileActions, useRelocateEvents } from '../features/files/api';
import { RelocateDialog } from '../features/files/components/RelocateDialog';
import { RemapDialog } from '../features/files/components/RemapDialog';
import { CleanupView } from '../features/fixes/CleanupView';
import { QuickFixesView } from '../features/fixes/QuickFixesView';
import { HealthView } from '../features/health/HealthView';
import { SaveViewDialog } from '../features/library/components/SaveViewDialog';
import { LibraryView } from '../features/library/LibraryView';
import { useImportFolder } from '../features/library/useImport';
import { LockFieldsDialog } from '../features/locks/LockFieldsDialog';
import { useLocksUi } from '../features/locks/store';
import { announceBatch, HISTORY_KEY } from '../features/notifications/api';
import { DetailsDialog } from '../features/notifications/DetailsDialog';
import { batchLabel } from '../features/notifications/labels';
import { InlineNotice } from '../features/notifications/NotificationCenter';
import { useNotifications } from '../features/notifications/store';
import { usePlayerActions, usePlayerEvents } from '../features/player/api';
import { PlayerBar } from '../features/player/components/PlayerBar';
import { searchRules } from '../features/playlists/api';
import { ListDialogs } from '../features/playlists/components/ListDialogs';
import { useListUi } from '../features/playlists/store';
import { ReloadTagsDialog } from '../features/reload/ReloadTagsDialog';
import { reloadDoneText } from '../features/reload/report';
import { SettingsView } from '../features/settings/SettingsView';
import { CommandPalette, type PaletteAction } from '../features/shell/CommandPalette';
import { Inspector } from '../features/shell/Inspector';
import { Sidebar } from '../features/shell/Sidebar';
import { Toolbar } from '../features/shell/Toolbar';
import { useFocusRescue } from '../features/shell/useFocusRescue';
import { useNativeMenu } from '../features/shell/useNativeMenu';
import { INSPECTOR_REM, SIDEBAR_REM, useShellLayout } from '../features/shell/useShellLayout';
import { useSyncActions } from '../features/sync/api';
import { SyncDialogs } from '../features/sync/SyncDialogs';
import { SyncView } from '../features/sync/SyncView';
import { CustomTagsView } from '../features/tags/CustomTagsView';
import { ManageTagsDialog } from '../features/tags/ManageTagsDialog';
import { TagPicker } from '../features/tags/TagPicker';
import { toApiError } from '../lib/api';
import { TRACK_COLORS } from '../lib/colors';
import { formatCount, formatDateTime, setDateStyle } from '../lib/format';
import { LANGUAGES } from '../lib/i18n';
import { setKeyNotation } from '../lib/keys';
import { effectiveKeys, loadLastView, saveLastView, useSettings } from '../lib/settings';
import { type ShortcutBinding, type ShortcutId, useShortcuts } from '../lib/shortcuts';
import { stepZoom, useUi, VIEWS, type View, ZOOM_MAX, ZOOM_MIN } from './store';

/** Columns offered as "Sort by …" in the palette (keyboard path to sorting, WCAG 2.1.1). */
const SORTABLE = [
  'title',
  'artist',
  'bpm',
  'key',
  'genre',
  'date_added',
] as const satisfies readonly TrackColumn[];
const COLUMN_LABEL: Record<(typeof SORTABLE)[number], string> = {
  title: 'title',
  artist: 'artist',
  bpm: 'bpm',
  key: 'key',
  genre: 'genre',
  date_added: 'added',
};

/** Live-region message when a job the user started finishes (job label → i18n key). */
const DONE_MESSAGE: Record<string, string> = {
  'jobs.import': 'import.done',
  'jobs.relocate': 'relocate.done',
  'jobs.checkMissing': 'missing.checkDone',
  'jobs.bulkEdit': 'edit.bulkDone',
  'jobs.fixApply': 'fixes.applied',
  'jobs.recipe': 'recipe.done',
  'jobs.dupeScan': 'dupes.scanDone',
  'jobs.mergeDuplicates': 'dupes.mergeDone',
  'jobs.syncImport': 'sync.import.done',
  'jobs.brokenScan': 'broken.scanDone',
};
/** Finished jobs that wrote an undo batch: their message carries Undo · Details (LIB-25). */
const BATCH_JOBS = new Set([
  'jobs.relocate',
  'jobs.bulkEdit',
  'jobs.fixApply',
  'jobs.recipe',
  'jobs.mergeDuplicates',
  'jobs.syncImport',
]);
/** Background jobs the user didn't ask for: their failures show in the tray only. */
const QUIET_JOBS = new Set(['jobs.waveform', 'jobs.syncRead']);

/** Application shell (UX.md §4): toolbar · sidebar | main | inspector · player bar. */
/** Portalled popups opened from inside a peeking panel (menus, listboxes, dialogs). */
const POPUP = '[role="menu"], [role="listbox"], [role="dialog"], [data-trigger]';

export function App() {
  const { t, i18n } = useTranslation();
  const view = useUi((s) => s.view);
  const inspectorOpen = useUi((s) => s.inspectorOpen);
  const sidebarOpen = useUi((s) => s.sidebarOpen);
  const narrow = useUi((s) => s.narrow);
  const peek = useUi((s) => s.peek);
  const listKey = useUi((s) => s.listId);
  const rootRef = useRef<HTMLDivElement>(null);
  const toggleInspector = useUi((s) => s.toggleInspector);
  const setPaletteOpen = useUi((s) => s.setPaletteOpen);
  const setTheme = useUi((s) => s.setTheme);
  const sort = useUi((s) => s.sort);
  const setSort = useUi((s) => s.setSort);
  const status = useUi((s) => s.status);
  const relocateReady = useUi((s) => s.relocateReady);
  const setDialog = useUi((s) => s.setDialog);
  const setStatus = useUi((s) => s.setStatus);
  const setError = useUi((s) => s.setError);
  const entryActions = useListUi((s) => s.entryActions);
  const searchRef = useRef<HTMLInputElement>(null);
  const [selected, setSelected] = useState<{ track: TrackRow | undefined; count: number }>({
    track: undefined,
    count: 0,
  });
  const [jobs, setJobs] = useState<JobInfo[]>([]);
  const [refreshToken, setRefreshToken] = useState(0);
  const queryClient = useQueryClient();
  const importFolder = useImportFolder();
  const player = usePlayerActions();
  const files = useFileActions();
  const sync = useSyncActions();
  const backupNow = useBackupNow();
  const saveDiagnostics = useSaveDiagnostics();
  const settings = useSettings();
  const locale = i18n.resolvedLanguage ?? 'en';
  usePlayerEvents();
  useRelocateEvents();
  useShellLayout(rootRef);
  useFocusRescue();

  // A panel peeking over the main view closes on Escape (handled on the panel in the capture phase:
  // the list/grid inside swallows Escape), on a press outside it and when focus leaves it, so it
  // never covers the focused element (WCAG 2.4.11). Focus returns to the toggle that opened it.
  const closePeekTo = useCallback((toggle: 'toggle-sidebar' | 'toggle-inspector' | null) => {
    useUi.getState().closePeek();
    if (toggle) {
      document.getElementById(toggle)?.focus();
    }
  }, []);
  useEffect(() => {
    if (peek === null) {
      return;
    }
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target instanceof Element ? e.target : null;
      if (target?.closest(`[data-peek="${peek}"], #toggle-sidebar, #toggle-inspector, ${POPUP}`)) {
        return;
      }
      useUi.getState().closePeek();
    };
    document.addEventListener('pointerdown', onPointerDown, true);
    return () => document.removeEventListener('pointerdown', onPointerDown, true);
  }, [peek]);
  const peekHandlers = (id: 'sidebar' | 'inspector') => ({
    onKeyDownCapture: (e: ReactKeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        closePeekTo(id === 'sidebar' ? 'toggle-sidebar' : 'toggle-inspector');
      }
    },
    onBlur: (e: FocusEvent) => {
      const next = e.relatedTarget instanceof Element ? e.relatedTarget : null;
      if (next && !e.currentTarget.contains(next) && !next.closest(`#toggle-${id}, ${POPUP}`)) {
        useUi.getState().closePeek();
      }
    },
  });
  // Picking a view or list in the peeking sidebar closes it; focus goes to the content (2.4.3).
  // biome-ignore lint/correctness/useExhaustiveDependencies: navigating is the trigger
  useEffect(() => {
    if (useUi.getState().peek === 'sidebar') {
      useUi.getState().closePeek();
      requestAnimationFrame(() => {
        const main = document.querySelector<HTMLElement>('main');
        (main?.querySelector<HTMLElement>('[role="grid"]') ?? main)?.focus();
      });
    }
  }, [view, listKey]);
  // Focus moves into a panel that just opened over the main view.
  useEffect(() => {
    if (peek !== null) {
      requestAnimationFrame(() =>
        document
          .querySelector<HTMLElement>(
            `[data-peek="${peek}"] :is([role="option"], [role="tab"], button, input)`,
          )
          ?.focus(),
      );
    }
  }, [peek]);

  // Job tray: initial list + live updates. Outcomes of jobs the user started are announced too.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void commands.jobsList().then(setJobs, () => setJobs([]));
    void events.jobUpdated
      .listen((e) => {
        const job = e.payload;
        setJobs((prev) => [job, ...prev.filter((j) => j.id !== job.id)].slice(0, 50));
        if (job.state === 'done') {
          setRefreshToken((n) => n + 1);
          void queryClient.invalidateQueries({ queryKey: ['track'] });
          void queryClient.invalidateQueries({ queryKey: ['health'] });
          if (job.label === 'jobs.fixScan' || job.label === 'jobs.fixApply') {
            void queryClient.invalidateQueries({ queryKey: ['fixes'] });
          }
          if (job.label === 'jobs.dupeScan' || job.label === 'jobs.mergeDuplicates') {
            void queryClient.invalidateQueries({ queryKey: ['dupes'] });
          }
          if (job.label === 'jobs.syncImport' || job.label === 'jobs.syncExport') {
            void queryClient.invalidateQueries({ queryKey: ['lists'] });
            void queryClient.invalidateQueries({ queryKey: ['sync'] });
          }
          if (job.label === 'jobs.restoreBackup') {
            // The whole library was replaced: nothing cached is trustworthy.
            useUi.getState().bumpLibrary();
            void queryClient.invalidateQueries();
            // The restore backed up the old library first: name that backup so the user can undo.
            void queryClient
              .fetchQuery({ queryKey: BACKUPS_KEY, queryFn: () => commands.backupsList(), staleTime: 0 })
              .then(
                (list) => list.find((b) => b.kind === 'beforeChange' && b.at !== null)?.at ?? null,
                () => null,
              )
              .then((at) =>
                setStatus(
                  at === null
                    ? t('backups.restoreDone')
                    : t('backups.restoreDoneUndo', { date: formatDateTime(at, locale) }),
                ),
              );
          }
          if (job.label === 'jobs.fixApply') {
            // Counts are stale after a fix: rescan in the background.
            void commands.fixesScan();
          }
          void queryClient.invalidateQueries({ queryKey: HISTORY_KEY });
          if (job.label === 'jobs.reloadTags') {
            void queryClient.invalidateQueries({ queryKey: ['broken'] });
            void reloadDoneText(t, locale).then((text) => announceBatch(text));
          }
          const done = DONE_MESSAGE[job.label];
          if (done) {
            if (BATCH_JOBS.has(job.label)) {
              void announceBatch(t(done));
            } else {
              setStatus(t(done));
            }
          }
        } else if (
          job.state === 'failed' &&
          !QUIET_JOBS.has(job.label) &&
          // The Backups view shows a restore failure next to the list.
          !(job.label === 'jobs.restoreBackup' && useUi.getState().view === 'backups')
        ) {
          setError(t(job.error ?? 'errors.internal'));
        }
      })
      .then((fn) => {
        unlisten = fn;
      });
    return () => unlisten?.();
  }, [queryClient, setError, setStatus, t, locale]);

  // F2 / "Edit track": open the inspector if needed and put the cursor in the first tag field.
  const focusedTrackId = selected.track?.id ?? null;
  const editTrack = useCallback(() => {
    if (focusedTrackId === null) {
      setError(t('edit.noSelection'));
      return;
    }
    const ui = useUi.getState();
    if (ui.narrow.inspector ? ui.peek !== 'inspector' : !ui.inspectorOpen) {
      toggleInspector();
    }
    useUi.getState().setInspectorTab('tags');
    // This track's title field focuses itself once it exists (the inspector may still be loading).
    useUi.getState().requestTitleFocus(focusedTrackId);
  }, [focusedTrackId, setError, t, toggleInspector]);
  // Moving to another track drops a pending request for the previous one.
  useEffect(() => {
    if (useUi.getState().titleFocusFor !== focusedTrackId) {
      useUi.getState().requestTitleFocus(null);
    }
  }, [focusedTrackId]);
  const onEdited = useCallback(() => {
    setRefreshToken((n) => n + 1);
    // An edit wrote an undo batch: the notification center lists it.
    void queryClient.invalidateQueries({ queryKey: HISTORY_KEY });
  }, [queryClient]);
  const quick = useQuickTags(onEdited);

  const runHistory = useCallback(
    async (kind: 'undo' | 'redo') => {
      try {
        const batch = kind === 'undo' ? await commands.historyUndo() : await commands.historyRedo();
        setStatus(
          batch
            ? t(`history.${kind}Done`, { action: batchLabel(t, batch.label) })
            : t(`history.nothingTo${kind === 'undo' ? 'Undo' : 'Redo'}`),
        );
        if (batch) {
          setRefreshToken((n) => n + 1);
          void queryClient.invalidateQueries();
          useNotifications.getState().clearInline();
        }
      } catch (e) {
        setError(t(`errors.${toApiError(e).code}`));
      }
    },
    [queryClient, setError, setStatus, t],
  );
  // The notification center's Undo buttons run this same flow.
  useEffect(() => {
    useNotifications.getState().setUndo(() => runHistory('undo'));
    return () => useNotifications.getState().setUndo(null);
  }, [runHistory]);

  /** LIB-19: ask which fields to reload for the library selection. */
  const openReloadTags = useCallback(() => {
    if (useUi.getState().selection.length === 0) {
      setStatus(t('edit.noSelection'));
      return;
    }
    setDialog('reloadTags');
  }, [setDialog, setStatus, t]);

  /** Archive (LIB-16) or bring back the library selection. */
  const archiveSelected = useCallback(
    async (archived: boolean) => {
      try {
        const ids = await targetIds(false);
        if (ids.length === 0) {
          setStatus(t('dupes.noSelection'));
          return;
        }
        const n = await commands.tracksArchive(ids, archived);
        setStatus(
          t(archived ? 'dupes.archived' : 'dupes.unarchived', {
            count: n,
            formatted: formatCount(n, i18n.resolvedLanguage ?? 'en'),
          }),
        );
        setRefreshToken((k) => k + 1);
        void queryClient.invalidateQueries();
      } catch (e) {
        setError(t(`errors.${toApiError(e).code}`));
      }
    },
    [i18n.resolvedLanguage, queryClient, setError, setStatus, t],
  );

  /** TAG-12: the type-to-filter tag popup, for the library selection. */
  const openTagPicker = useCallback(() => {
    if (useUi.getState().selection.length === 0) {
      setStatus(t('edit.noSelection'));
      return;
    }
    setDialog('tagPicker');
  }, [setDialog, setStatus, t]);

  /** App zoom (WCAG 1.4.4): ±1 = next step, 0 = back to 100 %. Shown, not only announced. */
  const zoomBy = useCallback(
    (direction: 1 | -1 | 0) => {
      const ui = useUi.getState();
      const next = direction === 0 ? 100 : stepZoom(ui.zoom, direction);
      ui.setZoom(next);
      const limit = (direction === 1 && next === ZOOM_MAX) || (direction === -1 && next === ZOOM_MIN);
      const percent = new Intl.NumberFormat(locale, { style: 'percent' }).format(next / 100);
      setStatus(t(limit ? 'zoom.limit' : 'zoom.level', { percent }));
    },
    [setStatus, t, locale],
  );

  const baseActions = useMemo<PaletteAction[]>(
    () => [
      { id: 'home', label: t('palette.actions.home'), run: () => useUi.getState().setView('home') },
      { id: 'library', label: t('palette.actions.library'), run: () => useUi.getState().setView('library') },
      { id: 'sync', label: t('palette.actions.sync'), run: () => useUi.getState().setView('sync') },
      {
        id: 'sync-import',
        label: t('palette.actions.syncImportAny'),
        run: () => useUi.getState().setView('sync'),
      },
      {
        id: 'sync-export',
        label: t('palette.actions.syncExportAny'),
        run: () => useUi.getState().setView('sync'),
      },
      { id: 'backups', label: t('palette.actions.backups'), run: () => useUi.getState().setView('backups') },
      { id: 'backup-now', label: t('palette.actions.backupNow'), run: () => void backupNow() },
      { id: 'settings', label: t('palette.actions.settings'), run: () => useUi.getState().openSettings() },
      {
        id: 'shortcuts-help',
        label: t('palette.actions.shortcutsHelp'),
        run: () => useUi.getState().openSettings('shortcuts'),
      },
      { id: 'diagnostics', label: t('palette.actions.diagnostics'), run: () => void saveDiagnostics() },
      {
        id: 'quick-fixes',
        label: t('palette.actions.quickFixes'),
        run: () => useUi.getState().setView('quickFixes'),
      },
      { id: 'fixes-rescan', label: t('palette.actions.fixesRescan'), run: () => void commands.fixesScan() },
      {
        id: 'duplicates',
        label: t('palette.actions.duplicates'),
        run: () => useUi.getState().setView('duplicates'),
      },
      { id: 'archive', label: t('palette.actions.archive'), run: () => void archiveSelected(true) },
      { id: 'unarchive', label: t('palette.actions.unarchive'), run: () => void archiveSelected(false) },
      { id: 'genres', label: t('palette.actions.genres'), run: () => useUi.getState().setView('genres') },
      { id: 'artists', label: t('palette.actions.artists'), run: () => useUi.getState().setView('artists') },
      {
        id: 'custom-tags',
        label: t('palette.actions.customTags'),
        run: () => useUi.getState().setView('customTags'),
      },
      { id: 'tag-picker', label: t('palette.actions.tagPicker'), shortcut: 't', run: openTagPicker },
      { id: 'reload-tags', label: t('palette.actions.reloadTags'), run: openReloadTags },
      { id: 'broken', label: t('palette.actions.broken'), run: () => useUi.getState().setView('broken') },
      { id: 'import', label: t('palette.actions.import'), run: () => void importFolder() },
      {
        id: 'import-folder-as-playlists',
        label: t('palette.actions.importFolderAsPlaylists'),
        run: () => void importFolder(true),
      },
      ...(['rekordbox', 'traktor', 'serato', 'apple_music', 'm3u'] as const).map((app) => ({
        id: `sync-import-${app}`,
        label: t(`palette.actions.syncImport.${app}`),
        run: () => void sync.startImport(app),
      })),
      ...(['rekordbox', 'traktor', 'serato'] as const).map((app) => ({
        id: `sync-export-${app}`,
        label: t(`palette.actions.syncExport.${app}`),
        run: () => sync.startExport(app),
      })),
      { id: 'welcome', label: t('palette.actions.welcome'), run: sync.openGuide },
      { id: 'check-missing', label: t('palette.actions.checkMissing'), run: files.checkMissing },
      { id: 'relocate', label: t('palette.actions.relocate'), run: files.relocate },
      { id: 'remap', label: t('palette.actions.remap'), run: files.openRemap },
      ...(relocateReady > 0
        ? [{ id: 'relocate-review', label: t('palette.actions.relocateReview'), run: files.reviewRelocate }]
        : []),
      {
        id: 'search',
        label: t('palette.actions.search'),
        shortcut: 'mod+f',
        run: () => searchRef.current?.focus(),
      },
      { id: 'edit', label: t('palette.actions.edit'), shortcut: 'f2', run: editTrack },
      {
        id: 'bulk-edit',
        label: t('palette.actions.bulkEdit'),
        shortcut: 'mod+e',
        run: () => setDialog('bulkEdit'),
      },
      { id: 'find-replace', label: t('palette.actions.findReplace'), run: () => setDialog('findReplace') },
      { id: 'recipe', label: t('palette.actions.recipe'), run: () => setDialog('recipe') },
      {
        id: 'lock-fields',
        label: t('palette.actions.lockFields'),
        run: () => useLocksUi.getState().open('lock'),
      },
      {
        id: 'unlock-fields',
        label: t('palette.actions.unlockFields'),
        run: () => useLocksUi.getState().open('unlock'),
      },
      {
        id: 'list-new-playlist',
        label: t('palette.actions.newPlaylist'),
        run: () => useListUi.getState().open({ kind: 'create', list: 'playlist', parent: null }),
      },
      {
        id: 'list-new-smart',
        label: t('palette.actions.newSmartlist'),
        run: () =>
          useListUi.getState().open({
            kind: 'rules',
            id: null,
            name: '',
            parent: null,
            rules: { match: 'all', rules: [], limit: null },
          }),
      },
      {
        id: 'list-new-folder',
        label: t('palette.actions.newFolder'),
        run: () => useListUi.getState().open({ kind: 'create', list: 'folder', parent: null }),
      },
      {
        id: 'list-add-to',
        label: t('palette.actions.addToPlaylist'),
        run: () => useListUi.getState().open({ kind: 'addTo' }),
      },
      {
        id: 'list-save-search',
        label: t('palette.actions.saveSearch'),
        run: () => {
          const { search, listId } = useUi.getState();
          if (search.trim() === '') {
            setError(t('lists.noSearch'));
            return;
          }
          useListUi.getState().open({
            kind: 'rules',
            id: null,
            name: search.trim().slice(0, 128),
            parent: null,
            rules: searchRules(search, listId),
          });
        },
      },
      ...(entryActions
        ? [
            {
              id: 'list-remove-entries',
              label: t('palette.actions.removeFromPlaylist'),
              run: entryActions.remove,
            },
            { id: 'list-move-up', label: t('palette.actions.moveEntriesUp'), run: entryActions.moveUp },
            { id: 'list-move-down', label: t('palette.actions.moveEntriesDown'), run: entryActions.moveDown },
          ]
        : []),
      {
        id: 'list-deleted',
        label: t('palette.actions.recentlyDeleted'),
        run: () => useListUi.getState().open({ kind: 'deleted' }),
      },
      { id: 'manage-tags', label: t('palette.actions.manageTags'), run: () => setDialog('manageTags') },
      { id: 'save-view', label: t('palette.actions.saveView'), run: () => setDialog('saveView') },
      ...[0, 1, 2, 3, 4, 5].map((n) => ({
        id: `rate-${n}`,
        label: n === 0 ? t('palette.actions.unrate') : t('palette.actions.rate', { count: n }),
        shortcut: `alt+${n}` as ShortcutId,
        run: () => quick.rate(n),
      })),
      ...TRACK_COLORS.map((c, i) => ({
        id: `color-${c}`,
        label: t('palette.actions.color', { color: t(`colors.${c}`) }),
        shortcut: `alt+shift+${i + 1}` as ShortcutId,
        run: () => quick.color(c),
      })),
      {
        id: 'color-none',
        label: t('palette.actions.uncolor'),
        shortcut: 'alt+shift+0',
        run: () => quick.color(null),
      },
      { id: 'inspector', label: t('palette.actions.inspector'), shortcut: 'mod+i', run: toggleInspector },
      { id: 'sidebar', label: t('palette.actions.sidebar'), run: () => useUi.getState().toggleSidebar() },
      { id: 'zoom-in', label: t('palette.actions.zoomIn'), shortcut: 'mod+=', run: () => zoomBy(1) },
      { id: 'zoom-out', label: t('palette.actions.zoomOut'), shortcut: 'mod+-', run: () => zoomBy(-1) },
      { id: 'zoom-reset', label: t('palette.actions.zoomReset'), shortcut: 'mod+0', run: () => zoomBy(0) },
      { id: 'undo', label: t('palette.actions.undo'), shortcut: 'mod+z', run: () => void runHistory('undo') },
      {
        id: 'redo',
        label: t('palette.actions.redo'),
        shortcut: 'mod+shift+z',
        run: () => void runHistory('redo'),
      },
      { id: 'play-pause', label: t('palette.actions.playPause'), shortcut: 'space', run: player.toggle },
      {
        id: 'seek-back',
        label: t('palette.actions.seekBack'),
        shortcut: 'shift+arrowleft',
        run: () => player.seekBig(-1),
      },
      { id: 'mute', label: t('palette.actions.mute'), run: player.toggleMute },
      {
        id: 'seek-forward',
        label: t('palette.actions.seekForward'),
        shortcut: 'shift+arrowright',
        run: () => player.seekBig(1),
      },
      { id: 'theme-system', label: t('palette.actions.themeSystem'), run: () => setTheme('system') },
      { id: 'theme-dark', label: t('palette.actions.themeDark'), run: () => setTheme('dark') },
      { id: 'theme-light', label: t('palette.actions.themeLight'), run: () => setTheme('light') },
      ...SORTABLE.map((column) => ({
        id: `sort-${column}`,
        label: t('palette.actions.sortBy', { column: t(`columns.${COLUMN_LABEL[column]}`) }),
        run: () => setSort([{ column, descending: false }]),
      })),
      ...(sort[0]
        ? [
            {
              id: 'sort-reverse',
              label: t('palette.actions.reverseSort'),
              run: () => {
                const [first, ...rest] = sort;
                if (first) {
                  setSort([{ ...first, descending: !first.descending }, ...rest]);
                }
              },
            },
          ]
        : []),
      ...LANGUAGES.map((l) => ({
        id: `lang-${l.code}`,
        label: t('palette.actions.language', { language: l.label }),
        run: () => void i18n.changeLanguage(l.code),
      })),
    ],
    [
      archiveSelected,
      openTagPicker,
      openReloadTags,
      backupNow,
      saveDiagnostics,
      editTrack,
      files,
      quick,
      setDialog,
      i18n,
      importFolder,
      sync,
      player,
      relocateReady,
      runHistory,
      setSort,
      setTheme,
      sort,
      t,
      toggleInspector,
      setError,
      entryActions,
      zoomBy,
    ],
  );

  // Shortcut overrides from Settings (SYS-05) replace an action's built-in key.
  const overrides = settings.data?.shortcuts;
  const actions = useMemo<PaletteAction[]>(
    () => baseActions.map((a) => ({ ...a, shortcut: effectiveKeys(a.id, a.shortcut, overrides ?? [])[0] })),
    [baseActions, overrides],
  );
  // Stable catalog for the shortcut editor: every bindable action, without the ones that exist
  // only while some context is active (sort, relocate review, playlist entries), unless the user
  // already gave them a shortcut: those stay listed (and removable) even when absent right now.
  const catalogActions = useMemo<PaletteAction[]>(() => {
    const contextOnly = (id: string) =>
      id.startsWith('sort-') ||
      id === 'relocate-review' ||
      id.startsWith('list-move-') ||
      id === 'list-remove-entries';
    const contextLabel: Record<string, string> = {
      'sort-reverse': t('palette.actions.reverseSort'),
      'relocate-review': t('palette.actions.relocateReview'),
      'list-remove-entries': t('palette.actions.removeFromPlaylist'),
      'list-move-up': t('palette.actions.moveEntriesUp'),
      'list-move-down': t('palette.actions.moveEntriesDown'),
      ...Object.fromEntries(
        SORTABLE.map((column) => [
          `sort-${column}`,
          t('palette.actions.sortBy', { column: t(`columns.${COLUMN_LABEL[column]}`) }),
        ]),
      ),
    };
    const hasOverride = (id: string) => (overrides ?? []).some((o) => o.action === id);
    const list = baseActions.filter((a) => !contextOnly(a.id) || hasOverride(a.id));
    const missing = (overrides ?? [])
      .filter((o) => !list.some((a) => a.id === o.action))
      .map(
        (o): PaletteAction => ({
          id: o.action,
          label: contextLabel[o.action] ?? o.action,
          run: () => undefined,
        }),
      );
    return [...list, ...missing];
  }, [baseActions, overrides, t]);
  const bindings = useMemo<ShortcutBinding[]>(
    () => [
      { keys: 'mod+k', run: () => setPaletteOpen(true) },
      // Mod+Shift+= is Mod++ on a US layout: the same "zoom in".
      { keys: 'mod+shift+=', run: () => zoomBy(1) },
      { keys: 'arrowleft', run: () => player.seekBars(-1) },
      { keys: 'arrowright', run: () => player.seekBars(1) },
      ...baseActions.flatMap((a) => {
        // Rating, coloring and undo act on the library: not while typing, not from a dialog.
        const onLibrary =
          a.id === 'undo' || a.id === 'redo' || a.id === 'tag-picker' || /^(rate|color)-/.test(a.id);
        return effectiveKeys(a.id, a.shortcut, overrides ?? []).map(
          (keys): ShortcutBinding => ({
            keys,
            run: a.run,
            // Alt combos type characters (Option / AltGr): never steal them from a text field.
            skipTyping: onLibrary || keys.split('+').includes('alt'),
            skipDialog: onLibrary || a.id === 'edit',
          }),
        );
      }),
    ],
    [baseActions, overrides, player, setPaletteOpen, zoomBy],
  );
  useShortcuts(bindings);
  useNativeMenu(actions);

  // Start screen (SYS-11): applied once, when the settings arrive. "Last used" comes from here.
  const startApplied = useRef(false);
  useEffect(() => {
    if (startApplied.current) {
      saveLastView(view);
    }
  }, [view]);
  const startScreen = settings.data?.startScreen;
  useEffect(() => {
    if (startApplied.current || startScreen === undefined) {
      return;
    }
    startApplied.current = true;
    const target = startScreen === 'lastUsed' ? loadLastView() : startScreen;
    if ((VIEWS as readonly (string | null)[]).includes(target)) {
      useUi.getState().setView(target as View);
    }
  }, [startScreen]);

  const dateFormat = settings.data?.dateFormat;
  useEffect(() => {
    if (dateFormat !== undefined && setDateStyle(dateFormat)) {
      useUi.getState().bumpLibrary();
    }
  }, [dateFormat]);

  const keyNotation = settings.data?.keyNotation;
  useEffect(() => {
    if (keyNotation !== undefined && setKeyNotation(keyNotation)) {
      useUi.getState().bumpLibrary();
    }
  }, [keyNotation]);

  const onSelectTrack = useCallback(
    (track: TrackRow | undefined, count: number) => setSelected({ track, count }),
    [],
  );

  const sidebarDocked = sidebarOpen && !narrow.sidebar;
  const inspectorDocked = inspectorOpen && !narrow.inspector;
  const sidebarPeek = narrow.sidebar && peek === 'sidebar';
  const inspectorPeek = narrow.inspector && peek === 'inspector';
  const overlay = 'absolute inset-y-0 z-30 max-w-[calc(100%-2rem)] shadow-xl';

  return (
    <div ref={rootRef} className="flex h-full flex-col bg-bg text-fg">
      <Toolbar jobs={jobs} searchRef={searchRef} />
      <div className="relative flex min-h-0 flex-1">
        {sidebarDocked && (
          <div id="shell-sidebar" className="shrink-0" style={{ width: `${SIDEBAR_REM}rem` }}>
            <Sidebar />
          </div>
        )}
        <main
          tabIndex={-1}
          className="flex min-h-0 min-w-0 flex-1 flex-col outline-none focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-focus"
        >
          {status.error && <ErrorBar text={status.text} />}
          <div className="h-11 shrink-0">
            <StatusNotice />
          </div>
          <InlineNotice />
          <div className={`min-h-0 flex-1 ${view === 'library' ? '' : 'overflow-auto'}`}>
            {view === 'library' ? (
              <LibraryView onSelectTrack={onSelectTrack} refreshToken={refreshToken} />
            ) : view === 'quickFixes' ? (
              <QuickFixesView />
            ) : view === 'home' ? (
              <HealthView />
            ) : view === 'genres' || view === 'artists' ? (
              <CleanupView key={view} kind={view} />
            ) : view === 'customTags' ? (
              <CustomTagsView />
            ) : view === 'duplicates' ? (
              <DuplicatesView />
            ) : view === 'broken' ? (
              <BrokenView />
            ) : view === 'sync' ? (
              <SyncView />
            ) : view === 'backups' ? (
              <BackupsView />
            ) : view === 'settings' ? (
              <SettingsView actions={catalogActions} />
            ) : (
              <ComingSoon />
            )}
          </div>
        </main>
        {inspectorDocked && (
          <div id="shell-inspector" className="shrink-0" style={{ width: `${INSPECTOR_REM}rem` }}>
            <Inspector track={selected.track} count={selected.count} onEdited={onEdited} />
          </div>
        )}
        {sidebarPeek && (
          <div
            id="shell-sidebar"
            data-peek="sidebar"
            {...peekHandlers('sidebar')}
            className={`${overlay} left-0`}
            style={{ width: `${SIDEBAR_REM}rem` }}
          >
            <Sidebar />
          </div>
        )}
        {inspectorPeek && (
          <div
            id="shell-inspector"
            data-peek="inspector"
            {...peekHandlers('inspector')}
            className={`${overlay} right-0`}
            style={{ width: `${INSPECTOR_REM}rem` }}
          >
            <Inspector track={selected.track} count={selected.count} onEdited={onEdited} />
          </div>
        )}
      </div>
      <PlayerBar />
      <CommandPalette actions={actions} />
      <RelocateDialog />
      <BulkEditDialog />
      <FindReplaceDialog />
      <RecipeDialog />
      <ManageTagsDialog onEdited={onEdited} />
      <TagPicker />
      <ReloadTagsDialog />
      <DetailsDialog />
      <LockFieldsDialog />
      <SaveViewDialog />
      <ListDialogs />
      <RemapDialog />
      <SyncDialogs />
      {/* data-live-announcer: React Aria keeps this region visible to assistive tech while a modal
          dialog hides the rest of the app, so messages still get announced. */}
      <p aria-live="polite" data-live-announcer="true" className="sr-only">
        {/* alternating zero-width space: repeating the same message still changes the region */}
        {status.text}
        {status.nonce % 2 ? '\u200b' : ''}
      </p>
    </div>
  );
}

/** Errors that have no field to sit next to (shortcuts, jobs, undo). Announced by the live region;
 *  this is the visible copy, kept until dismissed or replaced. */
function ErrorBar({ text }: { text: string }) {
  const { t } = useTranslation();
  const clearError = useUi((s) => s.clearError);
  return (
    <div className="mx-3 mt-2 flex items-center gap-2 rounded-md border border-danger px-3 py-1.5">
      <AlertTriangle aria-hidden="true" size={14} className="shrink-0 text-danger" />
      <p className="flex-1">{text}</p>
      <Button
        aria-label={t('common.dismiss')}
        onPress={() => {
          clearError();
          // The button goes away with the bar: give focus to the main view, not <body>.
          const target =
            document.querySelector<HTMLElement>('main [role="grid"]') ?? document.querySelector('main');
          target?.focus();
        }}
        className="flex min-h-6 min-w-6 items-center justify-center rounded text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
      >
        <X aria-hidden="true" size={14} />
      </Button>
    </div>
  );
}

/** Visible copy of the polite status messages (undo / redo / busy / conflict / zoom …): shown
 *  for ~6 s, paused while hovered or focused (WCAG 2.2.1), then gone. Errors have their own bar. */
const NOTICE_MS = 6000;
function StatusNotice() {
  const { t } = useTranslation();
  const text = useUi((s) => s.status.text);
  const nonce = useUi((s) => s.status.nonce);
  const error = useUi((s) => s.status.error);
  // A finished bulk action already shows this text in the inline notice (with Undo · Details).
  const inlineText = useNotifications((s) => s.inline?.text ?? null);
  const [shown, setShown] = useState<{ text: string; nonce: number } | null>(null);
  const [paused, setPaused] = useState(false);
  // A new message replaces the old one and restarts the timer; the nonce makes repeats count.
  useEffect(() => {
    setShown(text === '' || error ? null : { text, nonce });
    setPaused(false);
  }, [text, nonce, error]);
  useEffect(() => {
    if (shown === null || paused) {
      return;
    }
    const id = window.setTimeout(() => setShown(null), NOTICE_MS);
    return () => window.clearTimeout(id);
  }, [shown, paused]);
  if (shown === null || shown.text === inlineText) {
    return null;
  }
  return (
    // biome-ignore lint/a11y/noNoninteractiveElementInteractions: hover/focus only pause the auto-dismiss timer (WCAG 2.2.1)
    // biome-ignore lint/a11y/useSemanticElements: a plain labelled group; <fieldset> would imply a form
    <div
      role="group"
      aria-label={t('common.notice')}
      onMouseEnter={() => setPaused(true)}
      onMouseLeave={() => setPaused(false)}
      onFocus={() => setPaused(true)}
      onBlur={() => setPaused(false)}
      className="mx-3 mt-2 flex items-center gap-2 rounded-md border border-border-strong bg-surface px-3 py-1.5"
    >
      <Info aria-hidden="true" size={14} className="shrink-0 text-fg-muted" />
      <p className="min-w-0 flex-1">{shown.text}</p>
      <Button
        aria-label={t('common.dismiss')}
        onPress={() => {
          setShown(null);
          const target =
            document.querySelector<HTMLElement>('main [role="grid"]') ?? document.querySelector('main');
          target?.focus();
        }}
        className="flex min-h-6 min-w-6 items-center justify-center rounded text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
      >
        <X aria-hidden="true" size={14} />
      </Button>
    </div>
  );
}

function ComingSoon() {
  const { t } = useTranslation();
  return (
    <div className="flex h-full flex-col items-center justify-center gap-2 text-center">
      <Construction aria-hidden="true" size={32} className="text-fg-muted" />
      <p className="font-semibold">{t('comingSoon.title')}</p>
      <p className="text-fg-muted">{t('comingSoon.hint')}</p>
    </div>
  );
}
