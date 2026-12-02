import { create } from 'zustand';

interface BackupsUiState {
  /** The running restore job, kept here so it survives leaving the Backups view. */
  restoreJob: number | null;
  setRestoreJob: (id: number | null) => void;
}

export const useBackupsUi = create<BackupsUiState>()((set) => ({
  restoreJob: null,
  setRestoreJob: (restoreJob) => set({ restoreJob }),
}));
