//! Preview player (LIB-05): Rust-side playback so every format symphonia decodes plays the same on
//! `WebKit` and Chromium.
//!
//! One engine thread owns the output stream and the decoder (cpal streams are not `Send` on every
//! platform). It decodes ahead into a lock-free ring buffer that the audio callback drains; the
//! callback never allocates, locks or blocks. Position = seek base + frames the callback played.
//! The engine never touches paths: the app opens the file through `fs_guard` and hands it over.

use std::{
    collections::VecDeque,
    fs::File,
    panic::AssertUnwindSafe,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

use cpal::{
    SampleFormat, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use rubato::{
    Async, FixedAsync, PolynomialDegree, Resampler, audioadapter_buffers::direct::InterleavedSlice,
};
use serde::Serialize;
use specta::Type;

use crate::decode::{Next, Source};

/// Status pushes while playing (LIB-05: 30 Hz; the loop wakes every ≤10 ms, so aim a bit early).
const TICK: Duration = Duration::from_millis(30);
/// Audio decoded ahead of the speaker.
const BUFFER_SECS: f64 = 0.5;
/// Resampler block (frames in).
const RESAMPLE_CHUNK: usize = 1024;
/// Packets decoded (or skipped) per engine-loop turn before commands are checked again.
const MAX_DECODES_PER_FILL: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackState {
    Idle,
    Playing,
    Paused,
    Ended,
    Error,
}

/// What the UI shows. Sent on every change and at 30 Hz while playing.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlayerStatus {
    pub track_id: Option<f64>,
    pub state: PlaybackState,
    pub position_ms: f64,
    pub duration_ms: f64,
    /// 0.0 ..= 1.0
    pub volume: f64,
    /// i18n key when `state == error`.
    pub error: Option<String>,
}

/// Receives status updates (the app turns them into a typed event).
pub trait PlayerEvents: Send + Sync {
    fn changed(&self, status: &PlayerStatus);
}

enum Cmd {
    Load {
        track_id: f64,
        file: File,
        extension: Option<String>,
        duration_hint_ms: Option<f64>,
        autoplay: bool,
    },
    Toggle,
    Play,
    Pause,
    Seek(f64),
    Stop,
    Volume(f64),
}

/// Handle to the engine thread. Cheap to clone; commands are fire-and-forget.
#[derive(Debug, Clone)]
pub struct Player {
    tx: mpsc::Sender<Cmd>,
}

impl Player {
    pub fn spawn(events: Arc<dyn PlayerEvents>) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("cf-player".into())
            .spawn(move || Engine::new(events).run(&rx))?;
        Ok(Self { tx })
    }

    /// Opens `file` and (optionally) starts playing it. `extension` is a format hint.
    pub fn load(
        &self,
        track_id: f64,
        file: File,
        extension: Option<String>,
        duration_hint_ms: Option<f64>,
        autoplay: bool,
    ) {
        self.send(Cmd::Load {
            track_id,
            file,
            extension,
            duration_hint_ms,
            autoplay,
        });
    }
    pub fn toggle(&self) {
        self.send(Cmd::Toggle);
    }
    pub fn play(&self) {
        self.send(Cmd::Play);
    }
    pub fn pause(&self) {
        self.send(Cmd::Pause);
    }
    pub fn seek(&self, ms: f64) {
        self.send(Cmd::Seek(ms));
    }
    pub fn stop(&self) {
        self.send(Cmd::Stop);
    }
    pub fn set_volume(&self, volume: f64) {
        self.send(Cmd::Volume(volume));
    }

    fn send(&self, cmd: Cmd) {
        if self.tx.send(cmd).is_err() {
            tracing::error!("player engine is not running");
        }
    }
}

/// State shared with the audio callback (atomics only).
#[derive(Debug, Default)]
struct Shared {
    playing: AtomicBool,
    /// Set by the engine to make the callback drop everything buffered (seek / load / stop).
    flush: AtomicBool,
    /// Device frames played since the last flush.
    frames: AtomicU64,
    /// f32 bits.
    volume: AtomicU32,
    /// The device failed (unplugged, â€¦); the engine rebuilds the stream on the next load.
    failed: AtomicBool,
}

struct Output {
    _stream: Stream,
    producer: rtrb::Producer<f32>,
    rate: u32,
    channels: usize,
}

struct Session {
    source: Source,
    resampler: Option<Async<f32>>,
    /// Decoded, source-interleaved, waiting for the resampler.
    pending: Vec<f32>,
    /// Device-interleaved, waiting for ring-buffer space.
    out: VecDeque<f32>,
    scratch: Vec<f32>,
    /// Source frames to drop after an accurate seek.
    skip: usize,
    eof: bool,
}

struct Engine {
    events: Arc<dyn PlayerEvents>,
    shared: Arc<Shared>,
    output: Option<Output>,
    session: Option<Session>,
    status: PlayerStatus,
    /// Position of the first frame after the last flush.
    base_ms: f64,
    last_tick: Instant,
}

impl Engine {
    fn new(events: Arc<dyn PlayerEvents>) -> Self {
        let shared = Arc::new(Shared::default());
        shared.volume.store(1.0f32.to_bits(), Ordering::Relaxed);
        Self {
            events,
            shared,
            output: None,
            session: None,
            status: PlayerStatus {
                track_id: None,
                state: PlaybackState::Idle,
                position_ms: 0.0,
                duration_ms: 0.0,
                volume: 1.0,
                error: None,
            },
            base_ms: 0.0,
            last_tick: Instant::now(),
        }
    }

    fn run(mut self, rx: &mpsc::Receiver<Cmd>) {
        loop {
            // Busy (decoding ahead) â†’ just poll; idle â†’ sleep until a command or the next tick.
            let wait = if self.needs_fill() {
                Duration::ZERO
            } else {
                Duration::from_millis(10)
            };
            match rx.recv_timeout(wait) {
                Ok(cmd) => self.handle(cmd),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.fill();
            self.check_device();
            self.check_end();
            if self.status.state == PlaybackState::Playing && self.last_tick.elapsed() >= TICK {
                self.emit();
            }
        }
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Load {
                track_id,
                file,
                extension,
                duration_hint_ms,
                autoplay,
            } => self.load(
                track_id,
                file,
                extension.as_deref(),
                duration_hint_ms,
                autoplay,
            ),
            Cmd::Toggle => match self.status.state {
                PlaybackState::Playing => self.set_playing(false),
                PlaybackState::Paused => self.set_playing(true),
                PlaybackState::Ended => {
                    self.seek(0.0);
                    self.set_playing(true);
                }
                PlaybackState::Idle | PlaybackState::Error => {}
            },
            Cmd::Play => {
                if self.status.state == PlaybackState::Paused {
                    self.set_playing(true);
                }
            }
            Cmd::Pause => {
                if self.status.state == PlaybackState::Playing {
                    self.set_playing(false);
                }
            }
            Cmd::Seek(ms) => {
                if self.session.is_some() {
                    self.seek(ms);
                    if self.status.state == PlaybackState::Ended {
                        self.status.state = PlaybackState::Paused;
                    }
                    self.emit();
                }
            }
            Cmd::Stop => {
                self.shared.playing.store(false, Ordering::Release);
                self.flush();
                self.session = None;
                self.status.track_id = None;
                self.status.state = PlaybackState::Idle;
                self.status.position_ms = 0.0;
                self.status.duration_ms = 0.0;
                self.status.error = None;
                self.emit();
            }
            Cmd::Volume(v) => {
                let v = if v.is_finite() {
                    v.clamp(0.0, 1.0)
                } else {
                    1.0
                };
                #[allow(clippy::cast_possible_truncation)] // 0..=1
                self.shared
                    .volume
                    .store((v as f32).to_bits(), Ordering::Relaxed);
                self.status.volume = v;
                self.emit();
            }
        }
    }

    fn load(
        &mut self,
        track_id: f64,
        file: File,
        extension: Option<&str>,
        hint_ms: Option<f64>,
        autoplay: bool,
    ) {
        self.shared.playing.store(false, Ordering::Release);
        self.session = None;
        self.status.track_id = Some(track_id);
        self.status.position_ms = 0.0;
        self.status.error = None;
        if let Err(key) = self.ensure_output() {
            self.fail(key);
            return;
        }
        // Probing parses hostile headers: a panic there must not take the engine thread down.
        let source = match guarded(|| Source::open(file, extension)) {
            Some(Ok(s)) => s,
            Some(Err(e)) => {
                tracing::info!(error = %e, "cannot play file");
                self.fail("player.errors.unsupported");
                return;
            }
            None => {
                tracing::warn!("decoder panicked while opening a file");
                self.fail("player.errors.unsupported");
                return;
            }
        };
        let Some(out) = &self.output else { return };
        let resampler = if source.rate == out.rate {
            None
        } else {
            match Async::<f32>::new_poly(
                f64::from(out.rate) / f64::from(source.rate),
                1.0,
                PolynomialDegree::Septic,
                RESAMPLE_CHUNK,
                source.channels,
                FixedAsync::Input,
            ) {
                Ok(r) => Some(r),
                Err(e) => {
                    tracing::warn!(error = %e, "resampler setup failed");
                    self.fail("player.errors.unsupported");
                    return;
                }
            }
        };
        self.status.duration_ms = source.duration_ms.or(hint_ms).unwrap_or(0.0);
        self.session = Some(Session {
            source,
            resampler,
            pending: Vec::new(),
            out: VecDeque::new(),
            scratch: Vec::new(),
            skip: 0,
            eof: false,
        });
        self.flush();
        self.base_ms = 0.0;
        self.status.state = PlaybackState::Paused;
        if autoplay {
            // Start with a little audio buffered so playback doesn't begin with an underrun.
            self.fill();
            self.set_playing(true);
        } else {
            self.emit();
        }
    }

    fn set_playing(&mut self, playing: bool) {
        if self.session.is_none() {
            return;
        }
        self.shared.playing.store(playing, Ordering::Release);
        self.status.state = if playing {
            PlaybackState::Playing
        } else {
            PlaybackState::Paused
        };
        self.emit();
    }

    fn seek(&mut self, ms: f64) {
        let Some(session) = &mut self.session else {
            return;
        };
        let max = if self.status.duration_ms > 0.0 {
            self.status.duration_ms
        } else {
            f64::MAX
        };
        let target = if ms.is_finite() {
            ms.clamp(0.0, max)
        } else {
            0.0
        };
        let reached = guarded(|| session.source.seek(target)).flatten();
        let Some((at, skip)) = reached else {
            tracing::info!("seek not supported for this file");
            return;
        };
        session.pending.clear();
        session.out.clear();
        session.skip = skip;
        session.eof = false;
        if let Some(r) = &mut session.resampler {
            r.reset();
        }
        self.flush();
        self.base_ms = at;
        self.status.position_ms = at;
    }

    /// Makes the callback drop buffered audio, then resets the played-frames counter.
    fn flush(&mut self) {
        if self.output.is_none() {
            return;
        }
        self.shared.flush.store(true, Ordering::Release);
        // The callback clears the flag on its next run (a few ms). A dead device never runs it,
        // so don't wait forever.
        let deadline = Instant::now() + Duration::from_millis(200);
        while self.shared.flush.load(Ordering::Acquire) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        self.shared.flush.store(false, Ordering::Release);
        self.shared.frames.store(0, Ordering::Release);
    }

    fn ensure_output(&mut self) -> Result<(), &'static str> {
        if self.output.is_some() && !self.shared.failed.load(Ordering::Acquire) {
            return Ok(());
        }
        self.output = None;
        self.shared.failed.store(false, Ordering::Release);
        let out = open_output(&self.shared)?;
        self.output = Some(out);
        Ok(())
    }

    fn needs_fill(&self) -> bool {
        match (&self.session, &self.output) {
            (Some(s), Some(o)) => !s.eof && o.producer.slots() >= o.channels * 256,
            _ => false,
        }
    }

    /// Decodes until the ring buffer is full (or the file ends). Bounded per call, so commands
    /// (stop, seek, load) are handled between bursts even for a file full of undecodable packets.
    fn fill(&mut self) {
        let (Some(session), Some(out)) = (&mut self.session, &mut self.output) else {
            return;
        };
        for _ in 0..MAX_DECODES_PER_FILL {
            push_ready(&mut session.out, &mut out.producer, out.channels);
            if !session.out.is_empty() || session.eof {
                return;
            }
            match guarded(|| decode_some(session, out.channels)) {
                Some(true) => {}
                Some(false) => session.eof = true,
                None => {
                    tracing::warn!("decoder panicked; stopping playback");
                    self.session = None;
                    self.fail("player.errors.decode");
                    return;
                }
            }
        }
    }

    fn check_device(&mut self) {
        if self.output.is_some() && self.shared.failed.load(Ordering::Acquire) {
            self.shared.playing.store(false, Ordering::Release);
            self.output = None;
            self.session = None;
            self.fail("player.errors.device");
        }
    }

    /// End of file and everything buffered has been played.
    fn check_end(&mut self) {
        let (Some(session), Some(out)) = (&self.session, &self.output) else {
            return;
        };
        let drained = out.producer.slots() == out.producer.buffer().capacity();
        if session.eof
            && session.out.is_empty()
            && drained
            && self.status.state == PlaybackState::Playing
        {
            self.shared.playing.store(false, Ordering::Release);
            self.status.state = PlaybackState::Ended;
            self.status.position_ms = self.position();
            self.emit();
        }
    }

    fn position(&self) -> f64 {
        let Some(out) = &self.output else {
            return self.base_ms;
        };
        let frames = self.shared.frames.load(Ordering::Acquire);
        let ms = self.base_ms + frames as f64 * 1000.0 / f64::from(out.rate);
        if self.status.duration_ms > 0.0 {
            ms.min(self.status.duration_ms)
        } else {
            ms
        }
    }

    fn fail(&mut self, key: &'static str) {
        self.shared.playing.store(false, Ordering::Release);
        self.status.state = PlaybackState::Error;
        self.status.error = Some(key.to_owned());
        self.emit();
    }

    fn emit(&mut self) {
        if self.session.is_some() {
            self.status.position_ms = self.position();
        }
        self.last_tick = Instant::now();
        self.events.changed(&self.status);
    }
}

/// Runs decoder code that may panic on hostile input (SECURITY.md Â§3).
fn guarded<T>(f: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(AssertUnwindSafe(f)).ok()
}

/// Decodes one packet into `session.out` (device layout). `false` = end of stream.
fn decode_some(session: &mut Session, device_channels: usize) -> bool {
    let src_ch = session.source.channels;
    session.scratch.clear();
    let mut ended = false;
    for _ in 0..MAX_DECODES_PER_FILL {
        match session.source.next(&mut session.scratch) {
            Next::Audio => break,
            Next::Skip => {}
            Next::End => {
                ended = true;
                break;
            }
        }
    }
    if session.skip > 0 {
        let frames = session.scratch.len() / src_ch;
        let drop = session.skip.min(frames);
        session.scratch.drain(..drop * src_ch);
        session.skip -= drop;
    }
    match &mut session.resampler {
        None => map_channels(&session.scratch, src_ch, device_channels, &mut session.out),
        Some(r) => {
            session.pending.extend_from_slice(&session.scratch);
            if ended {
                // Pad the tail so the last partial block is played too.
                let need = r.input_frames_next() * src_ch;
                if !session.pending.is_empty() && session.pending.len() < need {
                    session.pending.resize(need, 0.0);
                }
            }
            resample_ready(
                r,
                &mut session.pending,
                src_ch,
                device_channels,
                &mut session.out,
            );
        }
    }
    !ended || !session.out.is_empty()
}

fn resample_ready(
    r: &mut Async<f32>,
    pending: &mut Vec<f32>,
    src_ch: usize,
    device_channels: usize,
    out: &mut VecDeque<f32>,
) {
    let mut block = vec![0.0f32; r.output_frames_max() * src_ch];
    loop {
        let need = r.input_frames_next();
        if pending.len() < need * src_ch {
            return;
        }
        let Ok(input) = InterleavedSlice::new(&pending[..need * src_ch], src_ch, need) else {
            return;
        };
        let frames_out = r.output_frames_max();
        let Ok(mut output) = InterleavedSlice::new_mut(&mut block[..], src_ch, frames_out) else {
            return;
        };
        match r.process_into_buffer(&input, &mut output, None) {
            Ok((used, written)) => {
                map_channels(&block[..written * src_ch], src_ch, device_channels, out);
                pending.drain(..used * src_ch);
            }
            Err(e) => {
                tracing::warn!(error = %e, "resampling failed");
                pending.clear();
                return;
            }
        }
    }
}

/// Source layout â†’ device layout: mono is copied to the front pair, a mono device gets the
/// average, otherwise channels map 1:1 and extra device channels stay silent.
fn map_channels(src: &[f32], src_ch: usize, dev_ch: usize, out: &mut VecDeque<f32>) {
    for frame in src.chunks_exact(src_ch) {
        for c in 0..dev_ch {
            let s = if dev_ch == 1 {
                frame.iter().sum::<f32>() / src_ch as f32
            } else if src_ch == 1 {
                if c < 2 { frame[0] } else { 0.0 }
            } else {
                frame.get(c).copied().unwrap_or(0.0)
            };
            out.push_back(s);
        }
    }
}

/// Moves whole frames from `queue` into the ring buffer, as many as fit.
fn push_ready(queue: &mut VecDeque<f32>, producer: &mut rtrb::Producer<f32>, channels: usize) {
    let n = (producer.slots() / channels * channels).min(queue.len() / channels * channels);
    if n == 0 {
        return;
    }
    if let Ok(chunk) = producer.write_chunk_uninit(n) {
        chunk.fill_from_iter(queue.drain(..n));
    }
}

/// Opens the default output device as f32 at its default rate.
fn open_output(shared: &Arc<Shared>) -> Result<Output, &'static str> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or("player.errors.noDevice")?;
    let default = device
        .default_output_config()
        .map_err(|_| "player.errors.noDevice")?;
    let config: StreamConfig = if default.sample_format() == SampleFormat::F32 {
        default.config()
    } else {
        // Prefer f32 at the default rate; every desktop backend offers it.
        let rate = default.sample_rate();
        device
            .supported_output_configs()
            .map_err(|_| "player.errors.noDevice")?
            .find(|c| {
                c.sample_format() == SampleFormat::F32
                    && c.min_sample_rate() <= rate
                    && rate <= c.max_sample_rate()
            })
            .map(|c| c.with_sample_rate(rate).config())
            .ok_or("player.errors.noDevice")?
    };
    let channels = usize::from(config.channels).max(1);
    let rate = config.sample_rate;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // small positive
    let capacity = ((f64::from(rate) * BUFFER_SECS) as usize).max(4096) * channels;
    let (producer, mut consumer) = rtrb::RingBuffer::<f32>::new(capacity);

    let cb = Arc::clone(shared);
    let err = Arc::clone(shared);
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                // Realtime thread: no allocation, no locks, no logging.
                if cb.flush.load(Ordering::Acquire) {
                    let n = consumer.slots();
                    if let Ok(chunk) = consumer.read_chunk(n) {
                        chunk.commit_all();
                    }
                    cb.flush.store(false, Ordering::Release);
                }
                if !cb.playing.load(Ordering::Acquire) {
                    data.fill(0.0);
                    return;
                }
                let volume = f32::from_bits(cb.volume.load(Ordering::Relaxed));
                let mut played = 0u64;
                for frame in data.chunks_mut(channels) {
                    if consumer.slots() < frame.len() {
                        frame.fill(0.0);
                        continue;
                    }
                    for s in frame.iter_mut() {
                        *s = consumer.pop().unwrap_or(0.0) * volume;
                    }
                    played += 1;
                }
                cb.frames.fetch_add(played, Ordering::AcqRel);
            },
            move |e| {
                tracing::warn!(error = %e, "audio output error");
                err.failed.store(true, Ordering::Release);
            },
            None,
        )
        .map_err(|_| "player.errors.noDevice")?;
    stream.play().map_err(|_| "player.errors.noDevice")?;
    Ok(Output {
        _stream: stream,
        producer,
        rate,
        channels,
    })
}
