import { useEffect, useRef } from 'react';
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
import { formatShortcut } from '../../lib/shortcuts';

export interface PaletteAction {
  id: string;
  label: string;
  /** Key combo (`mod+k`); user overrides from Settings are already applied. */
  shortcut?: string | undefined;
  run: () => void;
}

/** Mod+K command palette: every action reachable by keyboard (UX.md §1). */
export function CommandPalette({ actions }: { actions: PaletteAction[] }) {
  const { t } = useTranslation();
  const open = useUi((s) => s.paletteOpen);
  const setOpen = useUi((s) => s.setPaletteOpen);
  const { contains } = useFilter({ sensitivity: 'base' });
  // Run the chosen action only after the modal has closed and restored focus; running it inside
  // the modal's focus scope would pull focus back (e.g. "Search the library").
  const pending = useRef<PaletteAction | undefined>(undefined);
  useEffect(() => {
    if (!open && pending.current) {
      const action = pending.current;
      pending.current = undefined;
      requestAnimationFrame(() => action.run());
    }
  }, [open]);
  return (
    <ModalOverlay
      isOpen={open}
      onOpenChange={setOpen}
      isDismissable
      className="fixed inset-0 z-50 flex justify-center bg-scrim pt-[15vh]"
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
            <section
              // biome-ignore lint/a11y/noNoninteractiveTabindex: a scrolling region must be keyboard-focusable (axe scrollable-region-focusable); the menu inside keeps virtual focus in the search field
              tabIndex={0}
              aria-label={t('palette.open')}
              className="max-h-80 overflow-auto outline-none focus-visible:outline-2 focus-visible:outline-focus"
            >
              <Menu
                items={actions}
                onAction={(key) => {
                  pending.current = actions.find((a) => a.id === key);
                  setOpen(false);
                }}
                renderEmptyState={() => <p className="p-3 text-fg-muted">{t('palette.empty')}</p>}
                className="p-1 outline-none"
              >
                {(a) => (
                  <MenuItem
                    id={a.id}
                    textValue={a.label}
                    className="flex cursor-default items-center justify-between rounded-md px-2 py-1.5 outline-none data-[focused]:bg-selection data-[focused]:text-selection-fg data-[focused]:outline-2 data-[focused]:outline-focus data-[focused]:-outline-offset-2"
                  >
                    {a.label}
                    {a.shortcut && <kbd className="text-xs opacity-80">{formatShortcut(a.shortcut)}</kbd>}
                  </MenuItem>
                )}
              </Menu>
            </section>
          </Autocomplete>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}
