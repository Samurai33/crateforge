import { create } from 'zustand';
import type { PlayerStatus_Serialize as PlayerStatus } from '../../bindings';

/** What the player bar shows about the loaded track (taken from the grid row when loading). */
export interface NowPlaying {
  id: number;
  title: string | null;
  artist: string | null;
  bpm: number | null;
  /** Camelot key, for the compatible-key highlight in the grid (LIB-18). */
  key?: string | null;
  /** Cover thumbnail hash (`artUrl`), if any. */
  art: string | null;
}

interface PlayerUiState {
  /** Last status pushed by the Rust engine (`playerChanged`), `null` until the first event. */
  status: PlayerStatus | null;
  nowPlaying: NowPlaying | null;
  /** Last volume above zero, restored by Unmute whether 0 came from Mute or the slider. */
  lastVolume: number;
  setStatus: (status: PlayerStatus) => void;
  setNowPlaying: (track: NowPlaying | null) => void;
}

/** Player UI state (LIB-05). The engine is the source of truth; this mirrors its events. */
export const usePlayer = create<PlayerUiState>()((set) => ({
  status: null,
  nowPlaying: null,
  lastVolume: 1,
  setStatus: (status) =>
    set((s) => ({
      status,
      lastVolume: status.volume !== null && status.volume > 0 ? status.volume : s.lastVolume,
    })),
  setNowPlaying: (nowPlaying) => set({ nowPlaying }),
}));
