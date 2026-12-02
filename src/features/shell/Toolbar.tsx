import { Command, FolderInput, Loader2, PanelLeft, PanelRight } from 'lucide-react';
import { Button, Dialog, DialogTrigger, Popover } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import type { JobInfo } from '../../bindings';
import { formatCount } from '../../lib/format';
import { ariaShortcut, formatShortcut } from '../../lib/shortcuts';
import { SearchBox } from '../library/components/SearchBox';
import { useImportFolder } from '../library/useImport';
import { NotificationCenter } from '../notifications/NotificationCenter';

/** Top bar: search, job tray, command palette (UX.md §4). */
export function Toolbar({
  jobs,
  searchRef,
}: {
  jobs: JobInfo[];
  searchRef: React.RefObject<HTMLInputElement | null>;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const setPaletteOpen = useUi((s) => s.setPaletteOpen);
  const importFolder = useImportFolder();
  const running = jobs.filter((j) => j.state === 'running' || j.state === 'queued');
  const sidebarOpen = useUi((s) => s.sidebarOpen);
  const inspectorOpen = useUi((s) => s.inspectorOpen);
  const narrow = useUi((s) => s.narrow);
  const peek = useUi((s) => s.peek);
  const toggleSidebar = useUi((s) => s.toggleSidebar);
  const toggleInspector = useUi((s) => s.toggleInspector);
  // Visible = docked as the user left it, or peeking over the main view while there is no room.
  const sidebarShown = narrow.sidebar ? peek === 'sidebar' : sidebarOpen;
  const inspectorShown = narrow.inspector ? peek === 'inspector' : inspectorOpen;
  const btn =
    'flex min-h-7 items-center gap-1.5 rounded-md border border-border-strong bg-surface px-2.5 text-fg outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[hovered]:bg-surface-raised';

  return (
    // Wraps instead of overflowing when text is enlarged (WCAG 1.4.4 / 1.4.10).
    <header className="flex min-h-11 flex-wrap items-center gap-x-3 gap-y-1 border-border border-b bg-surface px-3 py-1">
      <Button
        id="toggle-sidebar"
        className={`${btn} min-w-7 justify-center px-1.5`}
        aria-label={t('shell.sidebar')}
        aria-expanded={sidebarShown}
        aria-controls="shell-sidebar"
        onPress={toggleSidebar}
      >
        <PanelLeft aria-hidden="true" size={14} />
      </Button>
      <span className="font-semibold">{t('app.name')}</span>
      <SearchBox inputRef={searchRef} />
      <span className="flex-1" />
      <Button className={btn} onPress={() => void importFolder()}>
        <FolderInput aria-hidden="true" size={14} />
        {t('import.button')}
      </Button>
      <NotificationCenter buttonClass={btn} />
      <Button
        id="toggle-inspector"
        className={`${btn} min-w-7 justify-center px-1.5`}
        aria-label={t('shell.inspector')}
        aria-expanded={inspectorShown}
        aria-controls="shell-inspector"
        aria-keyshortcuts={ariaShortcut('mod+i')}
        onPress={toggleInspector}
      >
        <PanelRight aria-hidden="true" size={14} />
      </Button>
      <DialogTrigger>
        <Button className={btn}>
          {running.length > 0 ? <Loader2 aria-hidden="true" size={14} className="animate-spin" /> : null}
          {t('jobs.button', { count: running.length, formatted: formatCount(running.length, locale) })}
        </Button>
        <Popover className="max-w-[calc(100vw-1rem)] w-80 rounded-md border border-border-strong bg-surface-raised p-3 shadow-lg">
          <Dialog aria-label={t('jobs.title')} className="outline-none">
            <h2 className="mb-2 font-semibold">{t('jobs.title')}</h2>
            {jobs.length === 0 ? (
              <p className="text-fg-muted">{t('jobs.none')}</p>
            ) : (
              <ul className="flex flex-col gap-1">
                {jobs.slice(0, 8).map((j) => (
                  <li key={j.id} className="flex justify-between gap-2">
                    <span>
                      {t(j.label)}
                      {j.state === 'running' && j.message && (
                        <span className="block text-fg-muted text-xs">
                          {t(j.message)}
                          {j.total > 0 && ` ${formatCount(j.done, locale)} / ${formatCount(j.total, locale)}`}
                        </span>
                      )}
                    </span>
                    <span className="text-fg-muted">{t(`jobs.state.${j.state}`)}</span>
                  </li>
                ))}
              </ul>
            )}
          </Dialog>
        </Popover>
      </DialogTrigger>
      <Button className={btn} onPress={() => setPaletteOpen(true)} aria-keyshortcuts={ariaShortcut('mod+k')}>
        <Command aria-hidden="true" size={14} />
        {t('palette.open')}
        <kbd className="text-fg-muted text-xs">{formatShortcut('mod+k')}</kbd>
      </Button>
    </header>
  );
}
