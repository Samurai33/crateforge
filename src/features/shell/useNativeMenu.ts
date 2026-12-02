import { useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands, events } from '../../bindings';
import type { PaletteAction } from './CommandPalette';

/** Every native menu item and submenu id the backend knows (SYS-09); texts are `menu.<id>`. */
const MENU_IDS = [
  'menu-file',
  'menu-edit',
  'menu-library',
  'menu-view',
  'menu-go',
  'menu-backup',
  'menu-help',
  'menu-window',
  'import',
  'import-folder-as-playlists',
  'sync-import',
  'sync-export',
  'undo',
  'redo',
  'find-replace',
  'recipe',
  'check-missing',
  'relocate',
  'remap',
  'duplicates',
  'quick-fixes',
  'genres',
  'artists',
  'archive',
  'inspector',
  'theme-system',
  'theme-dark',
  'theme-light',
  'zoom-in',
  'zoom-out',
  'zoom-reset',
  'reload-tags',
  'lock-fields',
  'broken',
  'custom-tags',
  'home',
  'library',
  'sync',
  'settings',
  'backup-now',
  'backups',
  'diagnostics',
  'shortcuts-help',
] as const;

/** Menu items that stay available over an open modal dialog: they don't touch the library or
 *  the selection behind it (navigation, theme, settings, backups, diagnostics). */
const DIALOG_SAFE = new Set<string>([
  'zoom-in',
  'zoom-out',
  'zoom-reset',
  'home',
  'library',
  'sync',
  'duplicates',
  'quick-fixes',
  'genres',
  'artists',
  'settings',
  'backups',
  'backup-now',
  'diagnostics',
  'shortcuts-help',
  'theme-system',
  'theme-dark',
  'theme-light',
]);

/**
 * Native menu bar (SYS-09): sends the localized labels to the backend at startup and whenever the
 * language changes, and runs the palette action whose id a clicked item carries.
 */
export function useNativeMenu(actions: PaletteAction[]): void {
  const { t, i18n } = useTranslation();
  const latest = useRef(actions);
  useEffect(() => {
    latest.current = actions;
  });

  const language = i18n.resolvedLanguage;
  useEffect(() => {
    if (!language) {
      return;
    }
    void commands
      .menuSetLabels(MENU_IDS.map((id) => ({ id, label: t(`menu.${id}`, { lng: language }) })))
      .catch(() => undefined);
  }, [language, t]);

  useEffect(() => {
    let stopped = false;
    let unlisten: (() => void) | undefined;
    void events.menuAction
      .listen((e) => {
        const id = e.payload.id;
        const inDialog = document.activeElement?.closest('[role="dialog"],[role="alertdialog"]') != null;
        if (inDialog && !DIALOG_SAFE.has(id)) {
          // Undo, archive, find & replace… would act on the library behind the dialog.
          useUi.getState().setStatus(t('menu.blockedByDialog'));
          return;
        }
        latest.current.find((a) => a.id === id)?.run();
      })
      .then((fn) => {
        if (stopped) {
          fn();
        } else {
          unlisten = fn;
        }
      });
    return () => {
      stopped = true;
      unlisten?.();
    };
  }, [t]);
}
