//! Opening and decoding audio files with symphonia. Audio files are hostile input (SECURITY.md Â§3):
//! tag/picture memory is capped, decode errors skip the packet, and callers run the decode loop
//! under `catch_unwind` with a time budget.

use std::fs::File;

use symphonia::core::{
    codecs::audio::{AudioDecoder, AudioDecoderOptions},
    common::Limit,
    errors::Error as SymError,
    formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType, probe::Hint},
    io::{MediaSourceStream, MediaSourceStreamOptions},
    meta::MetadataOptions,
    units::{Time, TimeBase},
};

/// Tag and picture data symphonia may hold in memory while demuxing (we read tags with lofty).
const META_LIMIT: usize = 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("unsupported or unreadable audio file")]
    Unsupported,
    #[error("audio decoding failed")]
    Failed,
    #[error("decoding took too long")]
    TimedOut,
}

/// An open, decodable audio stream.
pub(crate) struct Source {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    pub(crate) rate: u32,
    pub(crate) channels: usize,
    pub(crate) duration_ms: Option<f64>,
    /// Container-declared length in frames, when known (LIB-20).
    pub(crate) declared_frames: Option<u64>,
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Source")
            .field("rate", &self.rate)
            .field("channels", &self.channels)
            .field("duration_ms", &self.duration_ms)
            .field("declared_frames", &self.declared_frames)
            .finish_non_exhaustive()
    }
}

/// Outcome of decoding one packet.
pub(crate) enum Next {
    /// Interleaved f32 samples were appended to the output buffer.
    Audio,
    /// The packet was corrupt or belonged to another track; keep going.
    Skip,
    End,
}

/// Outcome of one integrity-scan step.
pub(crate) enum Step {
    Frames(u64),
    /// Packet of another track.
    Other,
    /// Packet or frame the decoder rejected.
    Bad,
    /// IO error mid-stream.
    Io,
    /// Decoder can't continue.
    Fatal,
    End,
}

impl Source {
    /// Probes `file`; `extension` (e.g. "mp3") is only a hint.
    pub(crate) fn open(file: File, extension: Option<&str>) -> Result<Self, DecodeError> {
        let mut hint = Hint::new();
        if let Some(ext) = extension {
            hint.with_extension(ext);
        }
        let mut meta = MetadataOptions::default();
        meta.limit_tag_bytes = Limit::Maximum(META_LIMIT);
        meta.limit_visual_bytes = Limit::Maximum(META_LIMIT);
        let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
        let format = symphonia::default::get_probe()
            .probe(&hint, mss, FormatOptions::default(), meta)
            .map_err(|_| DecodeError::Unsupported)?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or(DecodeError::Unsupported)?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or(DecodeError::Unsupported)?;
        let rate = params
            .sample_rate
            .filter(|&r| (8_000..=384_000).contains(&r));
        let channels = params
            .channels
            .as_ref()
            .map(symphonia::core::audio::Channels::count);
        let (Some(rate), Some(channels)) = (rate, channels.filter(|&c| (1..=32).contains(&c)))
        else {
            return Err(DecodeError::Unsupported);
        };
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(|_| DecodeError::Unsupported)?;
        let time_base = track.time_base;
        let duration_ms = match (track.num_frames, time_base, track.duration) {
            (Some(n), _, _) => Some(n as f64 * 1000.0 / f64::from(rate)),
            (None, Some(tb), Some(d)) => tb.calc_duration(d).map(|t| t.as_secs_f64() * 1000.0),
            _ => None,
        };
        let track_id = track.id;
        let declared_frames = track.num_frames;
        Ok(Self {
            format,
            decoder,
            track_id,
            time_base,
            rate,
            channels,
            duration_ms,
            declared_frames,
        })
    }

    /// Decodes the next packet, appending interleaved samples to `out`.
    pub(crate) fn next(&mut self, out: &mut Vec<f32>) -> Next {
        let Ok(Some(packet)) = self.format.next_packet() else {
            return Next::End;
        };
        if packet.track_id != self.track_id {
            return Next::Skip;
        }
        match self.decoder.decode(&packet) {
            Ok(buf) => {
                // A stream may change its layout mid-file; we can't follow that, so stop cleanly.
                if buf.spec().channels().count() != self.channels {
                    return Next::End;
                }
                let start = out.len();
                out.resize(start + buf.samples_interleaved(), 0.0);
                buf.copy_to_slice_interleaved(&mut out[start..]);
                Next::Audio
            }
            Err(SymError::DecodeError(_)) => Next::Skip,
            Err(_) => Next::End,
        }
    }

    /// One step of the LIB-20 integrity scan: decodes a packet and discards the samples.
    pub(crate) fn check_next(&mut self) -> Step {
        let packet = match self.format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => return Step::End,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Step::End;
            }
            Err(SymError::IoError(_)) => return Step::Io,
            // Demuxer-level damage (bad framing, reset required): count it and go on.
            Err(_) => return Step::Bad,
        };
        if packet.track_id != self.track_id {
            return Step::Other;
        }
        match self.decoder.decode(&packet) {
            Ok(buf) => Step::Frames(buf.frames() as u64),
            Err(SymError::DecodeError(_)) => Step::Bad,
            Err(SymError::IoError(_)) => Step::Io,
            Err(_) => Step::Fatal,
        }
    }

    /// Seeks to `ms`. Returns the position actually reached (ms) and how many frames to drop
    /// from the next decoded audio to land exactly on the target.
    pub(crate) fn seek(&mut self, ms: f64) -> Option<(f64, usize)> {
        let target = Time::try_from_secs_f64((ms / 1000.0).max(0.0))?;
        let seeked = self
            .format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: target,
                    track_id: Some(self.track_id),
                },
            )
            .ok()?;
        self.decoder.reset();
        let to_ms = |ts| {
            self.time_base
                .and_then(|tb| tb.calc_time(ts))
                .map(|t| t.as_secs_f64() * 1000.0)
        };
        let actual = to_ms(seeked.actual_ts).unwrap_or(ms);
        let required = to_ms(seeked.required_ts).unwrap_or(actual);
        let skip_ms = (required - actual).max(0.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // non-negative, < 1 h
        let skip = (skip_ms * f64::from(self.rate) / 1000.0) as usize;
        Some((required.max(actual), skip))
    }
}
