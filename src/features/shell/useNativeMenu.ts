import { useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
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
  'home',
  'library',
  'sync',
  'settings',
  'backup-now',
  'backups',
  'diagnostics',
  'shortcuts-help',
] as const;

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
      .listen((e) => latest.current.find((a) => a.id === e.payload.id)?.run())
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
  }, []);
}
