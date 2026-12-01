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

interface ListUi {
  dialog: ListDialog;
  open: (dialog: ListDialog) => void;
  close: () => void;
}

export const useListUi = create<ListUi>((set) => ({
  dialog: null,
  open: (dialog) => set({ dialog }),
  close: () => set({ dialog: null }),
}));
