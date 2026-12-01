import { Command, FolderInput, Loader2, Search, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button, Dialog, DialogTrigger, Input, Popover, SearchField } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import type { JobInfo } from '../../bindings';
import { formatCount } from '../../lib/format';
import { ariaShortcut, formatShortcut } from '../../lib/shortcuts';
import { useImportFolder } from '../library/useImport';

const SEARCH_DEBOUNCE_MS = 50; // UX.md §7: never more than 50 ms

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
  const setSearch = useUi((s) => s.setSearch);
  const setPaletteOpen = useUi((s) => s.setPaletteOpen);
  const importFolder = useImportFolder();
  const [text, setText] = useState('');
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useEffect(() => {
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setSearch(text), SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(timer.current);
  }, [text, setSearch]);

  const running = jobs.filter((j) => j.state === 'running' || j.state === 'queued');
  const btn =
    'flex min-h-7 items-center gap-1.5 rounded-md border border-border-strong bg-surface px-2.5 text-fg outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[hovered]:bg-surface-raised';

  return (
    <header className="flex items-center gap-3 border-border border-b bg-surface px-3">
      <span className="font-semibold">{t('app.name')}</span>
      <SearchField
        aria-label={t('search.label')}
        value={text}
        onChange={setText}
        className="group flex min-h-7 max-w-xl flex-1 items-center gap-1.5 rounded-md border border-border-strong bg-bg px-2 focus-within:outline-2 focus-within:outline-focus"
      >
        <Search aria-hidden="true" size={14} className="text-fg-muted" />
        <Input
          ref={searchRef}
          placeholder={t('search.placeholder')}
          className="min-w-0 flex-1 bg-transparent outline-none [&::-webkit-search-cancel-button]:hidden"
        />
        <Button
          aria-label={t('search.clear')}
          className="rounded p-0.5 text-fg-muted group-data-[empty]:invisible"
        >
          <X aria-hidden="true" size={14} />
        </Button>
      </SearchField>
      <span className="flex-1" />
      <Button className={btn} onPress={() => void importFolder()}>
        <FolderInput aria-hidden="true" size={14} />
        {t('import.button')}
      </Button>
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
