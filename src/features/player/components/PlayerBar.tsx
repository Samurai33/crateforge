import { Pause, Play, Volume1, Volume2, VolumeX } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button, Slider, SliderThumb, SliderTrack } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useArtUrl } from '../../../lib/art';
import { formatDuration } from '../../../lib/format';
import { usePlayerActions } from '../api';
import { usePlayer } from '../store';
import { useWaveform, Waveform } from './Waveform';

const thumb =
  'top-1/2 h-3 w-3 rounded-full border border-border-strong bg-fg outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2';

/**
 * Bottom player bar (LIB-05): transport, position (waveform), volume. Playback runs in Rust
 * (cf-audio). Everything but the slider shrinks or drops out on narrow windows / high zoom.
 */
export function PlayerBar() {
  const { t } = useTranslation();
  const status = usePlayer((s) => s.status);
  const nowPlaying = usePlayer((s) => s.nowPlaying);
  const actions = usePlayerActions();
  // While the user drags (or steps with keys), show their value instead of the engine's.
  const [dragSec, setDragSec] = useState<number | null>(null);
  const positionInput = useRef<HTMLInputElement>(null);

  const loaded = status !== null && status.trackId !== null && status.state !== 'error';
  const playing = status?.state === 'playing';
  const durationSec = Math.max(0, Math.round((status?.durationMs ?? 0) / 1000));
  const positionSec = Math.min(durationSec, Math.round((status?.positionMs ?? 0) / 1000));
  const shownSec = dragSec ?? positionSec;
  const volume = status?.volume ?? 1;
  const VolumeIcon = volume === 0 ? VolumeX : volume < 0.5 ? Volume1 : Volume2;
  const title = nowPlaying?.title ?? '';
  const artist = nowPlaying?.artist ?? '';
  const cover = useArtUrl(nowPlaying?.art);
  const overview = useWaveform(loaded ? (status?.trackId ?? null) : null);
  const positionText = t('player.positionValue', {
    position: formatDuration(shownSec * 1000),
    duration: formatDuration(durationSec * 1000),
  });

  // React Aria derives the thumb's value text from `formatOptions` (no m:ss); state it as the
  // screen shows it — "2:05 of 5:30" — after each render.
  useEffect(() => {
    positionInput.current?.setAttribute('aria-valuetext', positionText);
  });

  return (
    <section
      aria-label={t('player.label')}
      className="flex min-h-12 flex-wrap items-center gap-x-3 gap-y-1 border-border border-t bg-surface px-3 py-1"
    >
      <Button
        isDisabled={!loaded}
        onPress={actions.toggle}
        aria-label={t(playing ? 'player.pause' : 'player.play')}
        aria-keyshortcuts="Space"
        className="shrink-0 rounded-full border border-border-strong p-1.5 outline-none data-[disabled]:text-fg-muted data-[hovered]:bg-surface-raised data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
      >
        {playing ? <Pause aria-hidden="true" size={14} /> : <Play aria-hidden="true" size={14} />}
      </Button>

      {loaded && cover && (
        <img
          src={cover}
          alt=""
          width={36}
          height={36}
          className="hidden h-9 w-9 shrink-0 rounded-sm object-cover md:block"
        />
      )}
      <div className="min-w-16 shrink basis-56">
        {loaded ? (
          <>
            <p className="truncate font-semibold" title={title}>
              {title}
            </p>
            <p className="truncate text-fg-muted text-xs" title={artist}>
              {artist}
            </p>
          </>
        ) : (
          <p className="truncate text-fg-muted">
            {status?.state === 'error' && status.error ? t(status.error) : t('player.idle')}
          </p>
        )}
      </div>

      <span className="min-w-[5ch] shrink-0 text-right text-fg-muted tabular-nums" aria-hidden="true">
        {loaded ? formatDuration(shownSec * 1000) : ''}
      </span>
      <Slider
        aria-label={t('player.position')}
        isDisabled={!loaded || durationSec === 0}
        minValue={0}
        maxValue={Math.max(1, durationSec)}
        step={1}
        value={shownSec}
        onChange={setDragSec}
        onChangeEnd={(sec) => {
          setDragSec(null);
          actions.seekTo(sec * 1000);
        }}
        className="min-w-24 flex-1"
      >
        <SliderTrack className="relative h-9 w-full">
          {({ state }) =>
            overview ? (
              <>
                <Waveform overview={overview} progress={state.getThumbPercent(0)} />
                <SliderThumb
                  inputRef={positionInput}
                  className={`${thumb} opacity-0 data-[focus-visible]:opacity-100`}
                />
              </>
            ) : (
              <>
                <div className="-translate-y-1/2 absolute top-1/2 h-1 w-full rounded-full bg-border-strong" />
                <div
                  className="-translate-y-1/2 absolute top-1/2 h-1 rounded-full bg-accent"
                  style={{ width: `${state.getThumbPercent(0) * 100}%` }}
                />
                <SliderThumb inputRef={positionInput} className={thumb} />
              </>
            )
          }
        </SliderTrack>
      </Slider>
      <span className="min-w-[5ch] shrink-0 text-fg-muted tabular-nums" aria-hidden="true">
        {loaded ? formatDuration(durationSec * 1000) : ''}
      </span>

      <Button
        onPress={actions.toggleMute}
        aria-label={t(volume === 0 ? 'player.unmute' : 'player.mute')}
        className="shrink-0 rounded p-1 text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
      >
        <VolumeIcon aria-hidden="true" size={16} />
      </Button>
      <Slider
        aria-label={t('player.volume')}
        minValue={0}
        maxValue={1}
        step={0.05}
        value={volume}
        onChange={actions.setVolume}
        formatOptions={{ style: 'percent' }}
        className="hidden w-24 shrink-0 sm:block"
      >
        <SliderTrack className="relative h-7 w-full">
          {({ state }) => (
            <>
              <div className="-translate-y-1/2 absolute top-1/2 h-1 w-full rounded-full bg-border-strong" />
              <div
                className="-translate-y-1/2 absolute top-1/2 h-1 rounded-full bg-fg-muted"
                style={{ width: `${state.getThumbPercent(0) * 100}%` }}
              />
              <SliderThumb className={thumb} />
            </>
          )}
        </SliderTrack>
      </Slider>
    </section>
  );
}
