import { useCallback, useEffect, useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands, events, type TrackRow_Serialize as TrackRow } from '../../bindings';
import { toApiError } from '../../lib/api';
import { usePlayer } from './store';

/** Seek step when the track has no BPM (LIB-05 "1 bar" needs a tempo). */
const FALLBACK_STEP_MS = 2000;
const BIG_STEP_MS = 10_000;

/** Mirrors engine events into the store; announces errors in the global live region. */
export function usePlayerEvents(): void {
  const { t } = useTranslation();
  const setUiStatus = useUi((s) => s.setStatus);
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    void events.playerChanged
      .listen((e) => {
        const next = e.payload;
        const prev = usePlayer.getState().status;
        usePlayer.getState().setStatus(next);
        if (next.state === 'error' && prev?.state !== 'error' && next.error) {
          setUiStatus(t(next.error));
        }
        // A newly loaded track started: say what's playing (focus stays in the grid).
        const track = usePlayer.getState().nowPlaying;
        if (next.state === 'playing' && prev?.trackId !== next.trackId && track?.id === next.trackId) {
          setUiStatus(
            track.artist
              ? t('player.nowPlaying', { title: track.title ?? '', artist: track.artist })
              : t('player.nowPlayingTitle', { title: track.title ?? '' }),
          );
        }
      })
      .then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [setUiStatus, t]);
}

export interface PlayerActions {
  play: (row: TrackRow) => void;
  toggle: () => void;
  seekTo: (ms: number) => void;
  /** Moves by `bars` bars of the loaded track's tempo (±1 bar per arrow key). */
  seekBars: (bars: number) => void;
  /** Moves by ±10 s per step. */
  seekBig: (steps: number) => void;
  setVolume: (volume: number) => void;
  /** Mute, or back to the last volume above zero. */
  toggleMute: () => void;
}

/** Commands for the preview player; errors go to the live region, never thrown at the caller. */
export function usePlayerActions(): PlayerActions {
  const { t } = useTranslation();
  const setUiStatus = useUi((s) => s.setStatus);

  const report = useCallback(
    (e: unknown) => {
      const code = toApiError(e).code;
      setUiStatus(t(code === 'not_found' ? 'player.errors.missing' : `errors.${code}`));
    },
    [setUiStatus, t],
  );

  const seekBy = useCallback(
    (deltaMs: number) => {
      const status = usePlayer.getState().status;
      if (!status || status.trackId === null) {
        return;
      }
      commands.playerSeek(Math.max(0, (status.positionMs ?? 0) + deltaMs)).catch(report);
    },
    [report],
  );

  return useMemo<PlayerActions>(
    () => ({
      play: (row) => {
        if (row.id === null) {
          return;
        }
        usePlayer.getState().setNowPlaying({
          id: row.id,
          title: row.title,
          artist: row.artist,
          bpm: row.bpm,
          key: row.key,
          art: row.art,
        });
        commands.playerLoad(row.id, true).catch(report);
      },
      toggle: () => {
        if (usePlayer.getState().status?.trackId != null) {
          commands.playerToggle().catch(report);
        }
      },
      seekTo: (ms) => {
        commands.playerSeek(ms).catch(report);
      },
      seekBars: (bars) => {
        const bpm = usePlayer.getState().nowPlaying?.bpm;
        const bar = bpm && bpm > 0 ? (4 * 60_000) / bpm : FALLBACK_STEP_MS;
        seekBy(bars * bar);
      },
      seekBig: (steps) => seekBy(steps * BIG_STEP_MS),
      setVolume: (volume) => {
        commands.playerSetVolume(Math.min(1, Math.max(0, volume))).catch(report);
      },
      toggleMute: () => {
        const { status, lastVolume } = usePlayer.getState();
        const muted = (status?.volume ?? 1) === 0;
        commands.playerSetVolume(muted ? lastVolume : 0).catch(report);
      },
    }),
    [report, seekBy],
  );
}
