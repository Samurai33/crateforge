import { Download, FileText, FolderInput, FolderTree, Settings2, Upload, X } from 'lucide-react';
import { useState } from 'react';
import { Button } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useSyncActions } from './api';
import { loadDismissedHints, saveDismissedHints } from './store';
import type { ExportApp, ImportApp } from './types';
import { btn } from './ui';

const CARDS: { app: ImportApp; exports: boolean }[] = [
  { app: 'rekordbox', exports: true },
  { app: 'traktor', exports: true },
  { app: 'serato', exports: true },
  { app: 'apple_music', exports: false },
  { app: 'm3u', exports: false },
];

const icon =
  'flex min-h-8 min-w-8 items-center justify-center rounded-md text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus';

/** Sync page (docs/features/sync.md §9): one card per target with Import, Export and options. */
export function SyncView() {
  const { t } = useTranslation();
  const actions = useSyncActions();
  const [dismissed, setDismissed] = useState<string[]>(loadDismissedHints);

  const dismiss = (app: ImportApp) => {
    const next = [...dismissed, app];
    setDismissed(next);
    saveDismissedHints(next);
    // The hint (and its button) is gone: keep focus inside the card.
    requestAnimationFrame(() => document.getElementById(`sync-import-${app}`)?.focus());
  };
  const resetHints = () => {
    setDismissed([]);
    saveDismissedHints([]);
    // The "Show hints again" button disappears: move focus to the first card heading.
    requestAnimationFrame(() => document.getElementById(`sync-card-${CARDS[0]?.app}`)?.focus());
  };

  return (
    <div className="h-full overflow-auto p-4">
      <header className="mb-3 flex flex-wrap items-start gap-3">
        <div className="min-w-0 flex-1">
          <h1 className="font-semibold text-lg">{t('sync.title')}</h1>
          <p className="text-fg-muted">{t('sync.intro')}</p>
        </div>
        {dismissed.length > 0 && (
          <Button className={btn} onPress={resetHints}>
            {t('sync.hintsReset')}
          </Button>
        )}
      </header>
      <ul className="grid grid-cols-[repeat(auto-fill,minmax(min(20rem,100%),1fr))] gap-3">
        {CARDS.map(({ app, exports }) => {
          const name = t(`sync.apps.${app}`);
          return (
            <li key={app}>
              <section
                aria-labelledby={`sync-card-${app}`}
                className="flex h-full flex-col gap-2 rounded-lg border border-border bg-surface p-3"
              >
                <div className="flex items-center gap-2">
                  <FileText aria-hidden="true" size={16} className="shrink-0 text-fg-muted" />
                  <h2
                    id={`sync-card-${app}`}
                    tabIndex={-1}
                    className="min-w-0 flex-1 truncate font-semibold outline-none focus-visible:outline-2 focus-visible:outline-focus"
                  >
                    {name}
                  </h2>
                  {!exports && <span className="text-fg-muted text-xs">{t('sync.importOnly')}</span>}
                  {exports && (
                    <Button
                      className={icon}
                      aria-label={t('sync.optionsFor', { app: name })}
                      onPress={() => actions.openOptions(app as ExportApp)}
                    >
                      <Settings2 aria-hidden="true" size={16} />
                    </Button>
                  )}
                </div>
                <p className="text-fg-muted text-xs">{t(`sync.kind.${app}`)}</p>
                {!dismissed.includes(app) && (
                  <div className="flex items-start gap-2 rounded-md bg-bg p-2">
                    <p className="min-w-0 flex-1">{t(`sync.hint.${app}`)}</p>
                    <Button
                      className={icon}
                      aria-label={t('sync.hintDismiss', { app: name })}
                      onPress={() => dismiss(app)}
                    >
                      <X aria-hidden="true" size={14} />
                    </Button>
                  </div>
                )}
                <div className="mt-auto flex flex-wrap gap-2 pt-1">
                  <Button
                    id={`sync-import-${app}`}
                    className={btn}
                    onPress={() => void actions.startImport(app)}
                  >
                    <Download aria-hidden="true" size={14} />
                    {t('sync.import.button')}
                  </Button>
                  {exports && (
                    <Button className={btn} onPress={() => actions.startExport(app as ExportApp)}>
                      <Upload aria-hidden="true" size={14} />
                      {t('sync.export.button')}
                    </Button>
                  )}
                </div>
              </section>
            </li>
          );
        })}
        <li>
          <section
            aria-labelledby="sync-card-folder"
            className="flex h-full flex-col gap-2 rounded-lg border border-border bg-surface p-3"
          >
            <div className="flex items-center gap-2">
              <FolderTree aria-hidden="true" size={16} className="shrink-0 text-fg-muted" />
              <h2
                id="sync-card-folder"
                tabIndex={-1}
                className="min-w-0 flex-1 truncate font-semibold outline-none focus-visible:outline-2 focus-visible:outline-focus"
              >
                {t('sync.folder.title')}
              </h2>
              <span className="text-fg-muted text-xs">{t('sync.importOnly')}</span>
            </div>
            <p className="text-fg-muted text-xs">{t('sync.folder.kind')}</p>
            <div className="mt-auto flex flex-wrap gap-2 pt-1">
              <Button className={btn} onPress={() => void actions.importFolder()}>
                <FolderInput aria-hidden="true" size={14} />
                {t('sync.folder.import')}
              </Button>
              <Button className={btn} onPress={() => void actions.importFolder(true)}>
                <FolderTree aria-hidden="true" size={14} />
                {t('sync.folder.asPlaylists')}
              </Button>
            </div>
          </section>
        </li>
      </ul>
    </div>
  );
}
