import { create } from 'zustand';

interface LocksUi {
  /** The "Lock fields…" / "Unlock fields…" dialog: which way it goes, `null` = closed. */
  mode: 'lock' | 'unlock' | null;
  open: (mode: 'lock' | 'unlock') => void;
  close: () => void;
}

export const useLocksUi = create<LocksUi>((set) => ({
  mode: null,
  open: (mode) => set({ mode }),
  close: () => set({ mode: null }),
}));
