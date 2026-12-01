# Audio analysis (ANA-*)

One decode per track → shared PCM → all analyzers. Crate `cf-audio`. Version every analyzer
(`analysis_ver`) so improved algorithms can re-run only what changed.

## Pipeline
```
symphonia decode (gapless) → downmix mono f32 → rubato resample 22050 Hz → [waveform, onset env, chroma, rms, fingerprint(11025 Hz)]
```
- Queue: rayon pool = cores−1; priority: visible/selected tracks first, then Incoming, then rest.
- Resumable: per-track result written immediately; `analyzed_at` set. Skip if `analysis_ver` current.
- Budget: < 400 ms/track/core for a 6-min MP3.

## ANA-01 Waveform
- Overview: 1000 columns; detailed: 150 px/s. Per column: peak + RMS for 3 bands (low <200 Hz, mid, high >2.5 kHz) via 2nd-order biquads (no FFT). u8 quantized, zstd file in `cache/waveforms/`.
- UI renders with Canvas 2D (WebGL later if needed).
> NOTE (E05, overview only): mid = mono − low − high (the residual of the two biquads), so the three bands always add back to the signal. Cache file = `cache/waveforms/<track_id>.bin`, zstd of a 22-byte header (magic, columns, file size, file mtime) + 6000 bytes; a size/mtime mismatch recomputes it. Computed by an `analyze` read job the first time a track is loaded in the player; E13 moves it into the shared analysis pipeline.

## ANA-02 BPM & beatgrid
- Onset strength: spectral flux on 1024-FFT/hop 256 (realfft), log magnitude, half-wave rectified.
- Tempo: autocorrelation of onset envelope, comb-filter scoring in 60–200 BPM; prior centered at 124 BPM (user setting range e.g. 70–140 / 85–170 to resolve octave errors).
- Beat phase: dynamic-programming beat tracker (Ellis 2007) → beat times; fit constant grid by least squares; if residual drift > 20 ms over track → multi-segment grid (new marker where drift starts).
- **First downbeat**: bar-phase = which of 4 beat offsets maximizes low-band energy + onset at bar starts (kick on 1). Lexicon improved this in 1.9 — budget extra effort here.
- Output: bpm (2 decimals; snap to integer if within 0.03), `beatgrid_marker` rows.
- Candidate crates to evaluate before writing our own: `stratum-dsp`, `aubio-rs` (GPL — avoid linking), `bliss-audio` features. Default: own implementation (small, controllable).

## ANA-03 Key
- Chroma (CQT-like by folding FFT bins to 12 pitch classes, 55–1760 Hz), averaged over track with tuning estimation.
- Template correlation (Krumhansl-Schmuckler / Temperley / EDMA profiles; EDMA best for electronic) → 24 keys.
- Store camelot/open/musical. Lexicon uses OpenKeyScan in 1.10 — evaluate as optional engine (check license).

## ANA-04 Energy (1–10)
Features: integrated loudness (EBU R128 via `ebur128` crate), onset density, spectral centroid, low-band RMS ratio, BPM. Weighted sum → percentile-calibrated to 1–10 over the user's library (re-calibrate when library grows 20 %).

## ANA-05 Cue Point Generator (+ ANA-10 review)
1. Segment track into phrases of 8/16/32 bars using the grid.
2. Per phrase: RMS, low-band energy, onset density, novelty (self-similarity matrix of chroma+MFCC-lite, checkerboard kernel).
3. Label: **Intro** (first downbeat), **Mix-in** (first phrase where energy ≥ 60 % of track median), **Breakdown** (low-band drops ≥ 40 % vs previous phrase), **Build** (rising onset density before drop), **Drop** (low-band returns ≥ 70 % after breakdown, strong novelty), **Outro/Mix-out** (last phrase before energy falls), **Fade-out** start, **End**.
4. Snap to grid (nearest bar; Lexicon snaps to 4-bar boundaries — default 4 bars, option 1/8/16).
5. Confidence 0–1 per cue = novelty peak strength × rule margin.
6. **Template** (saved, default template shipped): slot → (event, nth occurrence, label, color), e.g. A=Intro blue, B=Mix-in green, C=Drop1 red, D=Breakdown yellow, E=Drop2 red, F=Outro purple, G/H=memory. Option "also as memory cues".
7. Never overwrite existing cues unless run with `overwrite` (SAFE-03). Default `fill_empty_slots`.
8. Review mode: list with waveform thumbnails, ← → move cue by 1 bar, Enter accept, Del reject.
9. **Learn**: from tracks where user has manual cues, compute median offset (bars) between our events and their cues per slot → apply as template adjustment (ANA-10).

## ANA-06/07 Cue & grid editors
Waveform editor component: hot cues A–P (16), memory cues, loops (in/out, lengths 1/2/4/8/16/32 beats), labels, color picker (app palettes), quantize toggle. Grid: drag downbeat, nudge ±1/±10 ms, BPM ×2 /2, tap tempo, add/remove segment marker, lock grid.

## Fingerprint (for DD audio scan)
`rusty-chromaprint` (MIT; VERIFY license and output compatibility) on first 120 s @ 11025 Hz; store raw u32 array.

## ANA-11 ML tags (P2)
ONNX Runtime (`ort` crate), optional model download. Models: vocal/instrumental, genre, mood (Essentia models are CC BY-NC-SA → **cannot ship commercially**; need permissive models or own training). Output → custom tag suggestions, never auto-applied.
