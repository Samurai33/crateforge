import { create } from 'zustand';
import type { ExportApp, ImportApp } from './types';

interface SyncUiState {
  /** Import dialog: the app and the job reading the picked file. */
  importing: { app: ImportApp; jobId: number } | null;
  exporting: ExportApp | null;
  options: ExportApp | null;
  guide: boolean;
  setImporting: (v: { app: ImportApp; jobId: number } | null) => void;
  setExporting: (v: ExportApp | null) => void;
  setOptions: (v: ExportApp | null) => void;
  setGuide: (v: boolean) => void;
}

/** Which sync dialogs are open. Opened from the Sync view, the palette and the welcome guide. */
export const useSyncUi = create<SyncUiState>()((set) => ({
  importing: null,
  exporting: null,
  options: null,
  guide: false,
  setImporting: (importing) => set({ importing }),
  setExporting: (exporting) => set({ exporting }),
  setOptions: (options) => set({ options }),
  setGuide: (guide) => set({ guide }),
}));

const GUIDE_KEY = 'cf.guide.dismissed';
const HINTS_KEY = 'cf.sync.hints';

export function guideDismissed(): boolean {
  try {
    return localStorage.getItem(GUIDE_KEY) === '1';
  } catch {
    return false;
  }
}

export function dismissGuide(): void {
  try {
    localStorage.setItem(GUIDE_KEY, '1');
  } catch {
    // storage unavailable: the guide may show again next launch
  }
}

/** Apps whose explainer the user dismissed. */
export function loadDismissedHints(): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(HINTS_KEY) ?? '[]');
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];
  } catch {
    return [];
  }
}

export function saveDismissedHints(apps: string[]): void {
  try {
    localStorage.setItem(HINTS_KEY, JSON.stringify(apps));
  } catch {
    // storage unavailable: hints come back next launch
  }
}
