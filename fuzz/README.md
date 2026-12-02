# Fuzz targets (release gate step 6)

One libFuzzer target per Beta 1 parser (SECURITY.md §3). Own workspace; needs nightly and `cargo-fuzz`.
Run on Linux or macOS: on Windows/MSVC the libFuzzer coverage sections (`__start___sancov_cntrs`) don't link.

```bash
cargo +nightly fuzz build -s none -O
cargo +nightly fuzz run <target> -s none -O -- -max_total_time=600 -rss_limit_mb=2048 -timeout=10
```

Licenses and sources: `cargo deny --manifest-path fuzz/Cargo.toml check` (libfuzzer-sys is NCSA, allowed by a crate-scoped exception in `deny.toml`).

`-s none`: every crate is `#![forbid(unsafe_code)]`, so the findings are panics, hangs, stack overflows and
memory blow-ups, which libFuzzer catches without a sanitizer.

| target | input |
|---|---|
| `serato_db` | `database V2`, crate and smart crate TLV records, `neworder.pref`, snapshot read |
| `markers2` / `beatgrid` | Serato GEOB payloads (cues/loops, beat grid, Serato 5 tempo map) |
| `traktor_nml` / `rekordbox_xml` / `apple_xml` / `m3u` | DJ-app library and playlist files |
| `tags` | lofty tag read with our limits, Serato tag blobs, MP3 encoder header (first byte picks the container) |
| `audio_check` | LIB-20 symphonia decode check (panics are caught in production, so only aborts/hangs count) |
| `waveform_cache` | our overview cache file read back from disk |
| `query` | search query syntax |
