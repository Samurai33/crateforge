import { create } from 'zustand';
import type { ListKind, SmartRules } from '../../bindings';

/** Which list dialog is open, with what it acts on. */
export type ListDialog =
  | { kind: 'create'; list: ListKind; parent: number | null }
  | { kind: 'rename'; id: number; name: string }
  | { kind: 'duplicate'; id: number; name: string; asPlaylist: boolean }
  | { kind: 'rules'; id: number | null; name: string; parent: number | null; rules: SmartRules }
  | { kind: 'move'; id: number; name: string }
  | { kind: 'deleted' }
  | { kind: 'addTo' }
  /** Some tracks are already in the playlist: skip them or add them again (PL-13). */
  | { kind: 'repeats'; list: number; name: string; ids: number[]; repeats: number[] }
  | null;

/** Actions on the shown playlist's selected entries, registered by the library view (palette). */
export interface EntryActions {
  remove: () => void;
  moveUp: () => void;
  moveDown: () => void;
}

interface ListUi {
  dialog: ListDialog;
  entryActions: EntryActions | null;
  setEntryActions: (actions: EntryActions | null) => void;
  open: (dialog: ListDialog) => void;
  close: () => void;
}

export const useListUi = create<ListUi>((set) => ({
  dialog: null,
  entryActions: null,
  setEntryActions: (entryActions) => set({ entryActions }),
  open: (dialog) => set({ dialog }),
  close: () => set({ dialog: null }),
}));
