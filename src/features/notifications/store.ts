import { create } from 'zustand';

const SEEN_KEY = 'cf.notifications.seen';

/** When the center was last opened (epoch ms). First run: now, so an old library starts with no badge. */
function storedSeen(): number {
  try {
    const v = Number(localStorage.getItem(SEEN_KEY));
    if (Number.isFinite(v) && v > 0) {
      return v;
    }
    const now = Date.now();
    localStorage.setItem(SEEN_KEY, String(now));
    return now;
  } catch {
    return Date.now();
  }
}

/** The finished bulk action offered inline (status message + Undo · Details). */
export interface InlineNotice {
  text: string;
  batchId: number;
  label: string;
  nonce: number;
}

interface NotificationsState {
  lastSeenAt: number;
  inline: InlineNotice | null;
  /** The batch whose changes the Details dialog shows. */
  details: { id: number; label: string } | null;
  /** The app's undo flow (registered by the shell, so there is one implementation). */
  undo: (() => Promise<void>) | null;
  markSeen: () => void;
  showInline: (text: string, batchId: number, label: string) => void;
  clearInline: () => void;
  openDetails: (id: number, label: string) => void;
  closeDetails: () => void;
  setUndo: (undo: (() => Promise<void>) | null) => void;
}

export const useNotifications = create<NotificationsState>()((set) => ({
  lastSeenAt: storedSeen(),
  inline: null,
  details: null,
  undo: null,
  markSeen: () => {
    const now = Date.now();
    try {
      localStorage.setItem(SEEN_KEY, String(now));
    } catch {
      // storage unavailable: the badge resets for this session only
    }
    set({ lastSeenAt: now });
  },
  showInline: (text, batchId, label) =>
    set((s) => ({ inline: { text, batchId, label, nonce: (s.inline?.nonce ?? 0) + 1 } })),
  clearInline: () => set({ inline: null }),
  openDetails: (id, label) => set({ details: { id, label } }),
  closeDetails: () => set({ details: null }),
  setUndo: (undo) => set({ undo }),
}));
