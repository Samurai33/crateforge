import {
  Autocomplete,
  Dialog,
  Input,
  Menu,
  MenuItem,
  Modal,
  ModalOverlay,
  SearchField,
  useFilter,
} from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { formatShortcut, type ShortcutId } from '../../lib/shortcuts';

export interface PaletteAction {
  id: string;
  label: string;
  shortcut?: ShortcutId;
  run: () => void;
}

/** Mod+K command palette: every action reachable by keyboard (UX.md §1). */
export function CommandPalette({ actions }: { actions: PaletteAction[] }) {
  const { t } = useTranslation();
  const open = useUi((s) => s.paletteOpen);
  const setOpen = useUi((s) => s.setPaletteOpen);
  const { contains } = useFilter({ sensitivity: 'base' });
  return (
    <ModalOverlay
      isOpen={open}
      onOpenChange={setOpen}
      isDismissable
      className="fixed inset-0 z-50 flex justify-center bg-black/40 pt-[15vh]"
    >
      <Modal className="h-fit w-full max-w-lg rounded-lg border border-border-strong bg-surface-raised shadow-xl">
        <Dialog aria-label={t('palette.title')} className="outline-none">
          <Autocomplete filter={contains}>
            <SearchField aria-label={t('palette.search')} autoFocus className="border-border border-b p-2">
              <Input
                placeholder={t('palette.placeholder')}
                className="w-full bg-transparent px-1 py-1 outline-none"
              />
            </SearchField>
            <Menu
              items={actions}
              onAction={(key) => {
                setOpen(false);
                actions.find((a) => a.id === key)?.run();
              }}
              renderEmptyState={() => <p className="p-3 text-fg-muted">{t('palette.empty')}</p>}
              className="max-h-80 overflow-auto p-1 outline-none"
            >
              {(a) => (
                <MenuItem
                  id={a.id}
                  textValue={a.label}
                  className="flex cursor-default items-center justify-between rounded-md px-2 py-1.5 outline-none data-[focused]:bg-selection data-[focused]:text-selection-fg"
                >
                  {a.label}
                  {a.shortcut && <kbd className="text-xs opacity-80">{formatShortcut(a.shortcut)}</kbd>}
                </MenuItem>
              )}
            </Menu>
          </Autocomplete>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}
