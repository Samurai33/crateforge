import { Command, FolderInput, Loader2 } from 'lucide-react';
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
  const btn =
    'flex min-h-7 items-center gap-1.5 rounded-md border border-border-strong bg-surface px-2.5 text-fg outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[hovered]:bg-surface-raised';

  return (
    <header className="flex items-center gap-3 border-border border-b bg-surface px-3">
      <span className="font-semibold">{t('app.name')}</span>
      <SearchBox inputRef={searchRef} />
      <span className="flex-1" />
      <Button className={btn} onPress={() => void importFolder()}>
        <FolderInput aria-hidden="true" size={14} />
        {t('import.button')}
      </Button>
      <NotificationCenter buttonClass={btn} />
      <DialogTrigger>
        <Button className={btn}>
          {running.length > 0 ? <Loader2 aria-hidden="true" size={14} className="animate-spin" /> : null}
          {t('jobs.button', { count: running.length, formatted: formatCount(running.length, locale) })}
        </Button>
        <Popover className="w-80 rounded-md border border-border-strong bg-surface-raised p-3 shadow-lg">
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
