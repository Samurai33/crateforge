# Serato DJ Pro/Lite — format research (SYNC-02, epic E26)

> Written from public reverse-engineering docs and third-party tool READMEs, in our own words. No code was
> copied (Mixxx is GPL-2+, serato-tools is MIT, serato-tags docs are CC BY-SA 4.0, triseratops MPL-2.0).
> Serato publishes **no** spec; everything below is observed behaviour. Items marked **VERIFY** are not
> confirmed by at least one credible source, or come from a single source. Fixtures from real 3.x, 4.x and 5.x
> installs are required before any write path ships (SAFE-06).
> Source labels: [HOL] Holzhaus serato-tags docs; [MX] Mixxx `seratofeature.cpp`; [ST] bvandercar-vt/serato-tools
> source (MIT); [TRI] triseratops; [SPIN] SpinTools/seratoparser; [RB2S] rb2serato README; [CSS] LegendT/serato-crates-sync
> README + internals; [MCP] Venut-Technologies/serato-dj-mcp README + serato-4x-notes; [CC] cratecleaner.com guides;
> [SER] Serato release notes; [LEX] Lexicon 1.10 coverage. URLs are in section 8.

## 1. Locations, files, versions

### 1.1 Legacy store (Serato DJ 1.x–3.x, still exported by 4.x/5.x)
- Boot drive: `<Music>/_Serato_/` (`~/Music/_Serato_` on macOS, `%USERPROFILE%\Music\_Serato_` on Windows). [ST][RB2S]
- Every other drive (USB, external, internal secondary): `<drive root>/_Serato_/`. Tracks on a drive are only
  listed in that drive's own `_Serato_`; a drive's library can only point at tracks on its own drive. [ST][RB2S]
- Track paths inside `database V2` (`pfil`) and crates (`ptrk`) are **relative to the drive root**: no drive letter or
  volume name, `/` separators, no leading slash (e.g. `Users/me/Music/a.mp3` on the boot volume, `Music/House/a.mp3` on
  an external drive). [ST][CSS]
  - Mixxx's resolution rule: Windows = walk up from the `_Serato_` folder to the drive root; mac/Linux = root is the
    parent of the folder that contains `_Serato_`, except when that is inside the user home, then root is `/`. [MX]
  - Case/Unicode: real libraries hold both NFC and NFD names; compare NFC + case-insensitive for ASCII. [CSS]
- Files in `_Serato_/`:
  | Path | Meaning | Source |
  |---|---|---|
  | `database V2` | track list + per-track state (binary, section 2) | [MX][ST] |
  | `Subcrates/<name>.crate` | regular crates; subcrates encoded as `Parent%%Child.crate` | [ST] |
  | `SmartCrates/<name>.scrate` | smart crates; subcrate separator is `≫≫` (U+226B twice) in file name and pref | [ST] |
  | `Crates/` | older legacy crate folder, Serato calls it legacy; `Subcrates` is the live one | search snippet of Serato support, VERIFY |
  | `neworder.pref` | crate display order; **UTF-16BE** text lines `[crate]<name>`, wrapped in `[begin record]`... ; smart crates listed too (see §10.8) | [ST][LOCAL] |
  | `collapsed.pref` | collapsed parents; 3-line records `[begin record]` / `[playlist]<name>` (or `[crate]`) / `[end record]`, final newline | [ST] |
  | `Export Backups/` | 4.x: zipped previous crates written on each quit | [CC] |
  | `Metadata/` | XML per-track analysis for non-embeddable AAC | [HOL fileformats] |
  | `History/` | session history (legacy) | VERIFY, not covered by sources read |
- Windows boot drive Serato path of the new store: `%LOCALAPPDATA%\Serato\Library\` [CSS] (not measured there).

### 1.2 Serato DJ Pro 4.x / 5.x new library (SQLite)
- Serato DJ Pro/Lite **4.0.0** ("new Serato DJ Library") moved the working library to SQLite. [SER][CSS][LEX]
- macOS: `~/Library/Application Support/Serato/Library/`; Windows: `%LOCALAPPDATA%\Serato\Library\` (**VERIFY**,
  unmeasured). Files: `master.sqlite` (+`-wal`,`-shm`), `root.sqlite`, `Backups/` (zips). [CC][CSS][MCP]
- Two databases, per [MCP][CSS] (one library, one Mac, Lite 4.0.9 and Pro 5.0):
  - `root.sqlite`: the boot disk's own store; rollback journal (`journal_mode=DELETE`); authoritative, revision-tracked
    store for the "Serato Library" space. Serato attaches it as `db1`, so its triggers say `ON db1.<table>` and
    fail on a plain connection. Has its own `master` table with `last_sync_secret` (a >2^53 integer: read as text/blob).
  - `master.sqlite`: aggregate that the UI opens; WAL mode; the only one with `lock` and `history_*` tables; rebuilt
    from `root.sqlite` on launch ("Sync: Added/Updated N container entries"). Edits made to `master.sqlite` alone may be
    lost on launch (inferred). On 5.0 plain SQLite cannot run `integrity_check`/`quick_check` on it (custom
    collation `serato_asset_string_comparator` on 13 indexes). [CSS]
  - Boot-disk vs external drive: external drives have their own `_Serato_` store; Serato attaches per-drive stores.
    Exact on-drive file names of the new store are **VERIFY** (not found in sources; CSS refuses `/Volumes` roots).
- Schema versions via `PRAGMA user_version`: **202 = Serato DJ Lite 4.0.9 / 4.x**, **203 = Serato DJ Pro 5.0**. 51
  migration scripts ship in `master.sqlite`. Before a schema upgrade Serato zips a copy
  (`master.sqlite-schema_v38-upgrade-<date>.zip`, so a separate *schema* counter ~38 exists) into `Library/Backups`. [MCP][CSS][CC]
  Other 4.x/5.x schema numbers (4.0.0 launch, 5.1.x) are **VERIFY**.
- **Legacy files are still written and read**: on quit Serato 4.0.9 backs up `master.sqlite` to `Library/Backups`, zips
  old crates to `Export Backups`, then writes a fresh `database V2` and `.crate` files into `_Serato_` (log line
  "Dbv2: Exporting DBv2 library"); on launch it re-imports `database V2`/crates when changed since its last read. [CC][RB2S]
  Conflict: [CSS] says "Serato 4.x ignores `Subcrates/`" for its write path (it writes SQLite) while [RB2S] reports a
  file-based import still works for crates written to `_Serato_` on 4.0. **VERIFY on 5.x**: whether the import of
  legacy files is still on, and under which conditions (first run only? file hash changed?). [CC] says first run of 4.0
  imports the old library, crates and history.
- Serato 5.0.0 (20 Oct 2026; beta from 10 Sep): Lucid Beatgrids (tempo changes), Open Streaming, Cue Loops, M3U/M3U8
  import, "Protect Library". 5.1.0 added macOS 27 support. "Existing beatgrids are not overwritten; older versions open the
  library without changes" per Serato marketing as quoted by [CC]. A 5.1 smart-crate change is referenced in
  COMMUNITY.md #20 (Lexicon forum) but **no primary text found**: VERIFY. Lucid Beatgrid in-file encoding: unknown. VERIFY.

### 1.3 Detecting the version from disk
- `database V2` header `vrsn` value: `2.0/Serato Scratch LIVE Database` (all tested versions, including the file 4.x
  re-exports). [ST] Crate: `1.0/Serato ScratchLive Crate`; smart crate: `1.0/Serato ScratchLive Smart Crate`. [ST]
  These strings do **not** change per Serato release, so they can't identify the app version. Per-release `vrsn`
  values: unknown/none. VERIFY.
- Detection order we should use: (1) `Library/master.sqlite` or `root.sqlite` exists -> read `PRAGMA user_version`
  (read-only, `immutable=1` on a copy, never open the live WAL file in place) -> 202/203 known, others = read-only warn;
  (2) else `_Serato_/database V2` present -> "3.x-style". (3) Both -> the SQLite store is authoritative, legacy files
  are an export (can be stale if Serato was not quit cleanly). [MCP][CSS]
- `Info.plist`/exe version of the installed app (`Serato DJ Pro.app`) as secondary signal: **VERIFY**.
- Running check: process `Serato DJ Pro` / `Serato DJ Lite`; also the `lock` table in `master.sqlite` has no key and
  stale rows survive unclean exit (one lingered 10 days), so it is not reliable alone. [MCP]

## 2. `database V2` (binary)

### 2.1 Record layout [MX][ST]
- Whole file = a sequence of records. Header 8 bytes: 4 ASCII tag bytes + `u32` **big-endian** payload length, then payload.
- Tag first letter gives the type [ST]:
  - `o` / `r` = container: payload is itself a record sequence (`otrk`, `osrt`, `ovct`, `rurt`, `rlut`, `rart`).
  - `t` / `p` = text, **UTF-16BE**, no terminator, no BOM. `p` = path text. Numeric things shown as text (`tlen`, `tbit`, `tbpm`...) are text, parse after decoding. [MX]
  - `b` = 1 byte boolean.
  - `u` = unsigned 32-bit BE int; `s` = unsigned 16-bit BE int.
  - `vrsn` is the exception: it has no type letter but is UTF-16BE text. [ST]
- Unknown tags must be skipped by length and preserved on rewrite. A short/malformed header ends parsing. [MX]
- Top level: `vrsn`, then repeated `otrk` (one per track); other top-level records may exist (`osrt`/`ovct` appear in crates, not
  known in the DB) -> preserve verbatim. VERIFY any other top-level tags.

### 2.2 Track (`otrk`) field tags
| Tag | Type | Meaning | Source |
|---|---|---|---|
| `ttyp` | text | file type: extension-like (`mp3`, `m4a`, `aiff`, `flac`, `ogg`, `wave`; **WAV must be `wave`, not `wav`**, or the track is dropped) | [MX][RB2S] |
| `pfil` | path text | file path, drive-relative (section 1.1) | all |
| `tsng` | text | title | |
| `tart` | text | artist | |
| `talb` | text | album | |
| `tgen` | text | genre | |
| `tlen` | text | duration as text, e.g. `05:42.50` (format VERIFY) | [MX] |
| `tbit` | text | bitrate text e.g. `320.0kbps` (format VERIFY) | |
| `tsmp` | text | sample rate text e.g. `44.1k` (VERIFY) | |
| `tsiz` | text | file size text e.g. `12.3MB` (VERIFY) | [ST] |
| `tbpm` | text | BPM | |
| `tkey` | text | key (standard notation; Serato DJ writes "F#m"/"Eb"; Camelot/OpenKey must be converted) | [RB2S] |
| `utme` | u32 | file modified time (unix s) | [MX] |
| `tgrp` | text | grouping | |
| `tlbl` | text | label/publisher | |
| `tcmp` | text | composer | |
| `ttyr` | text | year | |
| `tcom` | text | comment | |
| `trmx` | text | remixer | [ST] |
| `utkn` | u32 | track number | [ST] |
| `udsc` | u32 | disc number | [ST] |
| `tadd` | text | date added as text (same moment as `uadd`) | |
| `uadd` | u32 | date added, unix seconds | |
| `utpc` | u32 | play count | [ST] |
| `ulbl` | u32 | track color `0xRRGGBB` (same colour as the in-file COLOR entry) | [ST] ([SPIN] says raw bytes) |
| `bbgl` | bool | beatgrid locked | [MX][ST] |
| `bcrt` | bool | corrupt flag | [ST][SPIN] |
| `tcor` | text | corruption reason | [ST] |
| `bmis` | bool | file missing (Mixxx reads only when size is 1) | [MX] |
| `bstm` | bool | has stems | [ST] |
| `bply` | bool | "played" (set on last played track only) | [ST] |
| `biro` | bool | read-only | [ST] |
| `bovc` | bool | overview waveform built (False at add, True once analyzed; setting False forces re-analysis) | [ST] |
| `dvol` | text | volume name (seen in seratoparser struct only) | [SPIN] VERIFY |
| `ptrk` | path | only in crates (section 3) | |
- Seen on every track, meaning unknown: `bitu`, `buns`, `bwlb`, `blop`, `bhrt`, `bkrk`, `bwll` (bool); `ufsb` (u32, maybe the file
  size when Serato last read it; retagging changes it). Keep verbatim. [ST]
- Serato "help" article says the file stores played flag, overview-built flag and corrupt tracks, consistent with
  `bply`, `bovc`, `bcrt`. (support.serato.com page returned 403 to us; quoted via search snippet.) VERIFY.
- Order of fields in a track record follows Serato's own order; we should copy a real record as template and append new
  tracks in that order (reorder unlikely to matter, VERIFY).
- A tool that rewrites `database V2` must also keep crates consistent when it changes a path (pfil/ptrk live in
  separate files). [ST]

## 3. `.crate` (regular crates)
- Same record format. Content [ST]:
  1. `vrsn` = `1.0/Serato ScratchLive Crate` (text). **A different header makes Serato create the crate but silently skip its contents.** [RB2S]
  2. `osrt` (container): `tvcn` text column name (default `key`), `brev` bool reverse order. (Mixxx: ignored.) [MX][ST]
  3. `ovct` x N (container each): `tvcn` text column name, `tvcw` text width (`"0"` default). Default column set Serato gives a new
     crate: `song, playCount, artist, bpm, key, album, length, comment, added`. [ST]
  4. `otrk` x N (container): inner `ptrk` path text, drive-relative. Crate track order = file order. [MX][ST]
- Column entries (`ovct`) apply to the "DJ" column set only in 4.x; changing the actual view needs SQLite
  (`container_asset_list_columns`, usage 1, names joined by ASCII 0x1e). [RB2S]
- Crate matching to tracks is by path (re-writing is idempotent). [RB2S]
- **Names / nesting**: file name = full path with `%%` between ancestors: `Subcrates/House%%Deep.crate` is "Deep" under "House". The parent
  crate file `House.crate` normally exists too. Illegal file-name chars: handled by Serato; exact escaping **VERIFY**.
- **Parent shows child tracks?** Serato shows a parent crate's own tracks only; parent `.crate` lists only tracks added to it directly. The "parent-crate
  tracks as a list" (SYNC-15) therefore = tracks present in `Parent.crate`. Whether the Serato 4 UI can show the *union*
  of children is **VERIFY** (4.0 notes mention "Crates can be expanded without changing the selection", nothing about union). [SER]
- **Order**: `neworder.pref` lists crate names (full `%%` path) in display order; crates absent from the file go last/alphabetical (VERIFY). 4.x crate sorting is
  alphabetic / by date created / custom. [SER] Known Serato issue: order can change at restart when crates exist on several drives. [Serato KB, search snippet]
- 4.x extras with no `.crate` equivalent known: crate colour, favorite (pinned) crates, streaming tracks in crates. [SER][LEX] Where stored: in SQLite (`container`
  columns); names unknown. VERIFY.

## 4. `.scrate` (smart crates)
Source: serato-tools [ST] (MIT) ... single reverse-engineering source; treat as VERIFY until a fixture is diffed.
- Folder `SmartCrates/`, header `vrsn` = `1.0/Serato ScratchLive Smart Crate`; subcrate name separator `≫≫`.
- Records, in order [ST]:
  - `rart` (container) { `brut` bool }: match **all** (true) vs any (false).
  - `rlut` (container) { `brut` bool }: live update.
  - `osrt`, `ovct`... same view entries as a crate.
  - `rurt` (container) x N: one rule:
    - `urkt` u32 = field id; `trft` text = comparison id; and exactly one value record:
      `trpt` text (string comparisons) | `trtt` text (date) | `urpt` u32 (integer comparisons). The value record is chosen by the
      comparison suffix, not by the value: an integer typed on a text field is stored as text.
  - `otrk`/`ptrk` entries: the tracks that matched when Serato last saved (a snapshot, may be stale; our writer can emit an empty list or a
    fresh match).
- Field ids (`urkt`): 4 filename, 6 song, 7 artist, 8 album, 9 genre, 15 bpm, 17 comment, 19 grouping, 20 remixer, 21 label, 22 composer,
  23 year, 25 added (date), 51 key, 79 plays. Others (length, bitrate, rating?, colour, stems...) unknown; an unknown id must be preserved/ignored, not guessed. [ST]
- Comparison ids (`trft`): `cond_con_str` contains, `cond_dnc_str` does not contain, `cond_is_str` is, `cond_isn_str` is not, `cond_bef_str`/`cond_aft_str`
  date before/after (text value), `cond_bef_time`/`cond_aft_time` (time value), `cond_greq_uint` >=, `cond_lseq_uint` <=. [ST] Missing: `<`/`>`/`=`
  numeric exact? VERIFY.
- Serato 1.9.2 let smart crates be subcrates. [SER via search]
- **Serato 4.x/5.x**: smart crates are excluded from crate read paths in [MCP] (stored in SQLite as another `container` type; encoding unknown);
  Lexicon 1.10 "handles smart crates" for Serato 4 without details; a 5.1 change is claimed by the community (COMMUNITY #20) but unsourced. **Treat smart-crate
  write on 4.x/5.x as unsupported until reversed (read-only warning, SAFE-06).** VERIFY all.
- Mixxx: smart crates unsupported (TODO). [MX]

## 5. In-file tags
All ints big-endian. Sources: [HOL] unless stated; implementation reference [ST] for sizes and colours.

### 5.1 Containers per file format [HOL fileformats]
| Format | Where | Notes |
|---|---|---|
| MP3, AIFF | ID3v2.4 `GEOB` frames; description = tag name: `Serato Overview`, `Serato Analysis`, `Serato Autotags`, `Serato Markers_`, `Serato Markers2`, `Serato BeatGrid`, `Serato Offsets_` (MP3 only) | Markers2 GEOB is padded with NULs to 470 bytes, growing in 512-byte steps [ST]. MIME `application/octet-stream`. |
| FLAC | Vorbis comments: `SERATO_ANALYSIS`, `SERATO_AUTOGAIN`, `SERATO_BEATGRID`, `SERATO_MARKERS_V2`, `SERATO_OVERVIEW`, `SERATO_RELVOL`, `SERATO_VIDEO_ASSOC` | Value = base64 **without padding**, LF every 72 chars. Decoded value starts with a small header: `application/octet-stream\0`, `\0`, then `<tag name>\0`, then the payload. |
| MP4/M4A (AAC, ALAC) | freeform atoms `----` with mean `com.serato.dj`, names: `analysisVersion`, `autgain`, `beatgrid`, `markers`, `markersv2`, `overview`, `relvol`, `videoassociation` | Same decoded layout as FLAC; base64 no padding; LF every 72 chars only for `markers`/`markersv2`. `markers` must be fixed-length and written even with no cues; Serato reads only the first 5 cue slots and all loops from it. BPM goes in `tmpo`. [HOL][RB2S] |
| Ogg Vorbis | comments `serato_analysis_ver`, `serato_overview`, `serato_beatgrid`, `serato_markers`, `serato_markers2` | Layout "differs significantly", undocumented. VERIFY: treat as read-only. |
| WAV | ID3 chunk in same GEOB form (rb2serato writes WAV/AIFF GEOB) [RB2S] | [HOL] gives no details. VERIFY. |
| Non-embeddable AAC | XML under `_Serato_/Metadata/` | VERIFY. |

### 5.2 `Serato Markers2`
- Raw tag (ID3 form): bytes `01 01`, then base64 text of the payload (LF every 72 chars). Serato sometimes writes one char too many: append `A` (or `A==`)
  before decoding. If `Serato Markers_` exists Serato prefers it for cues 1-5. [HOL][RB2S]
- Decoded payload: `01 01`, then entries back to back, then `00`. Entry = ASCII type + `\0`, `u32` length, `length` data bytes. Unknown types must be preserved.
- `BPMLOCK`: 1 byte bool (grid locked).
- `COLOR`: data = `00` + RGB(3) (track color).
- `CUE` (hot cue): `00`, index u8, position u32 ms, `00`, RGB(3), `00 00`, name UTF-8 NUL-terminated (<= ~0x33 bytes per [HOL]).
- `LOOP`: `00`, index u8, start u32 ms, end u32 ms, `ff ff ff ff`, ARGB(4), `00 00 00`, locked u8, name UTF-8 NUL. (Size cap per [HOL]: 0x7fec for the name.)
- `FLIP`: `00`, index u8, enabled u8, name NUL, loop u8, subentry count u32, subentries (type u8, len u32, data): type 0 jump = 2 doubles (seconds), type 1 censor = 3 doubles. Round-trip verbatim, don't edit.
- Cue colours are one of 18 "stored" values; slot palette is the Serato default set (RGB, [ST]): `CC0000, CC4400, CC8800, CCCC00, 88CC00, 44CC00, 00CC00, 00CC44, 00CC88,
  00CCCC, 0088CC, 0044CC, 0000CC, 4400CC, 8800CC, CC00CC, CC0088, CC0044`. Serato displays them slightly brighter than stored. [ST][RB2S]
- Track colour palette (21 values, stored as in-file COLOR/`ulbl`): `FF99FF, FF99DD, FF99BB, FF9999, FFBB99, FFDD99, FFFF99, DDFF99, BBFF99, 99FF99, 99FFBB, 99FFDD,
  99FFFF, 99DDFF, 99BBFF, 9999FF, BB99FF, DD99FF` + white `FFFFFF` (new analysed track default), grey `BBBBBB`, black-ish `999999`. [ST] The library column shows different
  display colours (e.g. WHITE shown as 333333). VERIFY exact mapping.
- Positions are ms integers, so grid-relative precision is limited to 1 ms; **8 hot-cue slots** (index 0-7) + saved loops (index 0-7, [RB2S] says 1-8); memory cues do not exist in Serato. [RB2S]
- Lexicon "128 marker cap" is unsourced (Lexicon manual page not reachable): VERIFY. Likely reflects a per-file tag size ceiling (Markers2 GEOB size) or a Lexicon rule;
  assume tag size must stay < ~64 KiB per ID3 frame and cap at a safe count.

### 5.3 `Serato Markers_` (v1, legacy)
Fixed-size: header `02 05`, `u32` count (14), 14 x 22-byte entries, 4-byte track colour footer. Entry: start-set flag (`00` set, `7f` unset), start ms in "serato32", end-set flag,
end ms, 6 unknown bytes (example `00 7f 7f 7f 7f 7f`), 4-byte colour (serato32), type (1 cue, 3 loop), locked bool. No labels (they live in Markers2). [HOL]
- serato32: packs 3 bytes into 4 bytes using 7 bits per byte (top bit ignored); used for both positions and colours. Formulas are on the HOL page; implement from them. [HOL]
- Both Markers_ and Markers2 are written by tools because Serato prefers Markers_ for cues 1-5. [RB2S]

### 5.4 `Serato BeatGrid`
- Header: 2 unknown bytes (`01 00`), `u32` marker count. Markers 8 bytes each: non-terminal = position f32 (seconds, BE) + `u32` beats until next marker; the final marker = position f32 + BPM f32.
  Footer 1 byte (example `37`; likely a CRC/unknown). Total 6 + 8n + 1. [HOL]
- Footer meaning unknown. VERIFY by re-reading a Serato-written file; copy when rewriting. Position f32 limits grid precision on long tracks.
- Grid lock = `BPMLOCK` in Markers2 and `bbgl` in `database V2`. Writing the lock to only one of them is known to desync (serato-tools docs). [ST]
- Lucid Beatgrids (5.0) storage: unknown. VERIFY. We must refuse to write a grid onto a 5.x track that has one.

### 5.5 `Serato Autotags`
Two bytes `01 01` then NUL-terminated ASCII: BPM (`115.00`), auto gain dB (`-3.257`), gain (`0.000`). [HOL]

### 5.6 `Serato Overview`, `Serato Analysis`, `Serato Offsets_`
Overview = waveform overview, Analysis = analysis version, Offsets_ = MP3 only, "not started" in HOL. We never author them; preserve verbatim (SAFE-03).

### 5.7 Timing / codec offset issue (COMMUNITY #22)
- Position basis: Serato stores cue positions in ms from its own decoder's start; MP3 encoder delay and AAC priming offsets differ between apps. rb2serato measured
  median ~8 ms between Rekordbox and Serato on 1,563 MP3s and applies none. [RB2S]
- Nothing in the sources quantifies the **M4A/AAC half-beat** error; that comes from COMMUNITY #22 (Lexicon forum, unreachable). VERIFY with a click-track fixture per
  codec (MP3 LAME/Xing, AAC iTunSMPB, FLAC, WAV/AIFF).

## 6. Pitfalls and safety rules for our writer
- **Serato must be closed** during any write: it keeps libraries in memory and rewrites its files on quit, overwriting changes ([ST][RB2S][CSS][MCP]). Detect running process and refuse
  (also stale `lock` rows are not proof of liveness). [MCP]
- Backups before any write: copy `_Serato_` (all drives touched), and, on 4.x/5.x, SQLite Backup API snapshots of both `root.sqlite` and `master.sqlite`; remove `-wal`/`-shm`/`-journal` on restore.
  Serato itself keeps zip backups in `Library/Backups` and `_Serato_/Export Backups`; offer to show them. [CC][CSS][MCP]
- **4.x/5.x SQLite write protocol (single tool each, very small sample, experimental):** [MCP][CSS]
  - Write `root.sqlite` only; let Serato aggregate into `master.sqlite` at next launch (3-6 s for a small crate). Do not write `master.sqlite` to create crates.
  - Order inside one transaction (`BEGIN IMMEDIATE`): bump global `serato.revision`, insert `container` (type 1, `parent_id` = root container of the "Serato Library" space, found by `parent_id = 0`, not by
    name), then insert `container_asset` rows (reverse order = invisible to Serato). Each new row also needs the right `revision` stamps; `asset` rows (`portable_id` = drive-relative path, `file_name`),
    `space_asset` rows for tracks not yet known. `container` has `UNIQUE(parent_id, name COLLATE NOCASE, type)`; `container_asset` has no unique constraint (so de-dup ourselves) and has `list_order`.
  - Serato deletes nested crates created without its own logic and empty crates on sync; so top-level only until proven. `container.parent_id` cascades.
  - Streaming: `portable_id` prefix `streaming:`; tracks of a different drive's store: refuse.
  - Run `foreign_key_check` + `quick_check` (not on 5.0 `master.sqlite`) before commit.
- **Crates vanish after a third-party tool wrote only legacy files on 4.x** (April 2026 case: a sync tool's Serato-4 mode stopped writing crate files; reverting to 3.x mode restored them). [CC]
  Our rule: after write, re-open (read-only) and verify crate + track count, per SAFE-02; roll back on mismatch.
- Missing/empty crates for an external drive when the drive is offline or macOS blocks removable volumes (Files and Folders / Full Disk Access). [CC]
- Write order/typing gotchas: `ttyp` must be `wave` for WAV; crate header must be exact; paths drive-relative; WAV `wav` drops track. [RB2S]
- Per-drive crate ordering can reshuffle at restart. [Serato KB]
- Changing a track's path requires updating `pfil` in the DB, `ptrk` in every crate, SQLite `asset.portable_id`/`file_name`, and spaces' revisions manually (no trigger fires on these updates). A
  prior tool that moved only `asset_id` not `space_asset_id` lost crate membership via cascade; an orphan delete also erased play history (`history_entry.asset_id` is ON DELETE SET NULL). [CSS]
- Hot cue limit 8; beyond that must drop with a report; memory cues -> optional hot slots; "CUE(Auto)" labels from Rekordbox cleared. [RB2S]
- BPM -> `TBPM` (ID3) or `tmpo` (MP4); key in standard notation. [RB2S]
- Write grids as **locked** if the user chose "don't touch my grids" (ANA-08): set `BPMLOCK` and `bbgl` together. [RB2S][ST]
- Mixed-version file: old `Serato Markers_` and new `Markers2` must stay consistent for cues 1-5.
- Only some types are safely editable in `database V2` by tag-writing tools: serato-tools supports MP3/AIFF only for tags in the DB. [ST]

## 7. Implementation plan for E26 (adapter versioning)
- `serato_v2` adapter: read/write `database V2`, `.crate`, `.scrate`, `neworder.pref`, in-file tags via lofty GEOB / Vorbis / MP4 atoms, parse with size limits (16 MiB frame cap).
- `serato_sqlite` adapter (4.x/5.x): **read** `root.sqlite`+`master.sqlite` (copy + immutable, never ATTACH user path), table inventory from [MCP][CSS]; **write** crates only after fixtures prove protocol;
  gated by `user_version in {202, 203}`; unknown = read-only warning.
- Import preference when both stores exist: SQLite, with `database V2`/crates as fallback if the SQLite read fails.
- Smart crates: read `.scrate` on 3.x-style; for 4.x/5.x store `container` types are unknown -> import as static playlists until reversed.
- Never write in-file Serato tags in B1 (E15). In B1 only crates, smart crates (3.x only), `database V2`.

> NOTE (E26, 2026-12-01): shipped as **one** adapter, `cf_formats::serato`, on the legacy files for both import and export
> (§10.6 family B), because §10.9 proved Serato 5.1 imports them; the SQLite store is only read (a private copy) for the
> version guard and the "files in sync" MD5 preflight. Decisions: the version is the location's `user_version` (`dbv2` when
> there is no SQLite store); only 203 is writable and importable, others are read-only until a fixture proves them. Import
> reads `database V2` + crates, not the SQLite library (simpler, and it is what Serato itself round-trips). A parent crate
> with children becomes a folder whose first playlist (same name) holds the parent's own tracks; export maps it back. Export
> is merge-only: no track or crate is ever deleted (mirror is ignored for Serato in B1). Smart crates are read as static
> lists and are never written back as crates. Our smartlists export as static crates. Cues/grids (Markers2/BeatGrid read)
> and `.scrate` rules on import are still open in E26.

## 8. VERIFY list (not confirmed by 2 sources or not at all)
1. Per-release `vrsn` strings: none found; only fixed strings for DB/crate/smart crate. Need real 3.x, 4.x, 5.x files.
2. **CONFIRMED by a live round-trip (§10.9)** for crate edits, new (nested) crates, a new smart crate and DB V2 colour/title;
   open: crate delete, smart-crate rule *edits*. Earlier notes: Serato 5.1 has a per-location "DBv2 AutoSync": it records size + MD5 of each legacy file in
   `root.sqlite.last_seen_dbv2_library`; a mismatch at launch/connect = `IMPORT_REQUIRED` -> auto import, unless
   `dbv2_status.autosync_disabled` = 1 or old Serato DJ is running. Seen in the 5.1.0.25 binary + log, and reported live
   on 5.0.0 by [DJS]. Still to test on our install: a real crate edit round-trip, deleting a `.crate`, and what import does to
   per-track metadata (does `database V2` overwrite SQLite `asset` fields?).
3. **CONFIRMED on Windows 5.1.0.25 (§10.2)**: `%LOCALAPPDATA%\Serato\Library\{master,root,remote_libraries}.sqlite`;
   external drive store = `<drive>:/_Serato_/Library/location.sqlite` (from `master.connection`); legacy export
   stays in `%USERPROFILE%\Music\_Serato_`. No registry key for a custom library path found.
4. **MOSTLY CONFIRMED (§10.2)**: full `root.sqlite` 203 schema + triggers dumped from a fresh 5.1.0.25 library. 5.1.0 still
   uses `user_version` 203. 203 vs 202 = `asset.import_id`, `asset.explicit`, `asset.pending_tempo_map_analysis`,
   `space_asset.revision` (+ revision indexes). Still open: 4.0.0 number, the `master.sqlite` triggers in full.
5. **CONFIRMED storage (§10.4)**: 4.x/5.x smart crates = `container.type = 2` + one `smart_crate_rules` row (JSON rules).
   The 5.1 problem Lexicon users hit = container written without its rules row (Lexicon forum, 24 Nov 2026). The full JSON
   attribute vocabulary is still VERIFY.
6. `.scrate` field ids beyond the 15 listed (still open). Operators: the 5.1 binary also knows `cond_eq_bool` / `cond_neq_bool`
   (§10.4); `rlut`/`rart` semantics (single source).
7. Crate colour, favorite crates, crate sort mode and union view in 4.x: storage unknown.
8. Lexicon's "128 markers" cap; Serato real limits for Markers2 size and count.
9. M4A/AAC half-beat offset magnitude (only the community report); codec offset table values.
10. Lucid Beatgrid in-file encoding; BeatGrid footer byte; Autotags leading bytes; `Offsets_` content.
11. **Text formats + 5.1 tag set/order CONFIRMED (§10.8)**. Still open: `dvol` tag; field ordering sensitivity on import.
12. Serato history files and format (`History/`), play count semantics.
13. `neworder.pref` grammar for crates **CONFIRMED (§10.8)** (UTF-16BE, one record). Open: smart-crate lines, crates missing from the file.
14. WAV tags container and Ogg Vorbis layout.
15. Serato official statement on third-party writes (none found again in 2026-12; Serato publishes no spec). Library
    locking is now **CONFIRMED** to be a private named mutex + `master.lock` rows, with no public API (§10.5).
17. **CONFIRMED (§10.8)**: a clean quit of 5.1 on Windows removes `master.sqlite-wal`/`-shm`; a leftover `-wal` = force-quit.
18. (new) `dj_container_metadata.export_state` values (`DjContainerExportState` enum) and when Serato writes
    `filename`; needed to know which `.crate` file maps to which container on import.
16. Hot-cue/loop index base (0 vs 1) differences between Markers2 and Markers_ (HOL examples vs RB2S text).

## 9. Sources
- Holzhaus/serato-tags docs: https://github.com/Holzhaus/serato-tags (blob/main/docs/serato_markers2.md, serato_markers_.md, serato_beatgrid.md, serato_autotags.md, fileformats.md; docs CC BY-SA 4.0)
- Mixxx Serato feature (read-only, GPL): https://github.com/mixxxdj/mixxx/blob/main/src/library/serato/seratofeature.cpp
- triseratops (MPL-2.0): https://github.com/Holzhaus/triseratops
- serato-tools (MIT): https://github.com/bvandercar-vt/serato-tools (src/serato_tools/{utils/bin_file_base,database_v2,crate,smart_crate,pref_files,track_cues_v2}.py)
- seratoparser (Go): https://pkg.go.dev/github.com/SpinTools/seratoparser
- rb2serato: https://github.com/SM4RTENHEIMER/rb2serato
- serato-crates-sync: https://github.com/LegendT/serato-crates-sync (docs/internals.md)
- serato-dj-mcp: https://github.com/Venut-Technologies/serato-dj-mcp (docs/serato-4x-notes.md)
- Crate Cleaner guides: https://cratecleaner.com/guides/serato-4-crates-missing-after-update/ , https://cratecleaner.com/guides/backup-serato-library/
- Serato release notes 4.0.0: https://serato.com/dj/pro/downloads/4.0.0/releasenotes ; announcement: https://the-drop.serato.com/announcements/serato-dj-new-library-beta/
- Serato downloads (5.0/5.1 text): https://serato.com/dj/pro/downloads/5.1.0 , https://serato.com/dj/pro/downloads/win
- Serato KB (not fetchable; quoted via search): https://support.serato.com/hc/en-us/articles/204194250-What-is-the-DatabaseV2-file , https://support.serato.com/hc/en-us/articles/360002167296-KNOWN-ISSUE-Crate-ordering-can-change-when-restarting-Serato-DJ-Pro-Lite-if-crates-from-different-drives-or-partitions-are-present
- Lexicon 1.10 coverage: https://www.digitaldjtips.com/lexicon-1-10-brings-serato-4-0-support-track-timeline-play-history/
- Lexicon forum/changelog (unreachable): https://discuss.lexicondj.com/t/lexicon-changelog/64

## 10. Serato 4/5 ecosystem (research 2026-12)

> Method: web search + GitHub/forum pages (Nov–Dec 2026), plus **read-only inspection of the local Serato DJ Pro 5.1.0.25
> (Windows 10) install**: strings of `Serato DJ Pro.exe` and `serato_library_ipc_lock_tool.exe`, the Serato log, the
> kernel object namespace, and the schema/rows of a *copy* of `%LOCALAPPDATA%\Serato\Library`. The copy was taken while
> Serato ran, so row data may be a little stale; the schema is exact. The library is a fresh install with no tracks, so
> everything about track rows comes from other sources. New labels: [LOCAL] our inspection of 5.1.0.25; [DJS]
> BadMask121/ai-agents PR #25 + `docs/dj-sync/44-serato-library.md`; [CC2] mookiejones/crateCraft + serato-library-manager;
> [CRF] xue-yuan/cratify; [SL] mookiejones/serato-listener; [LXF] Lexicon forum thread 3709. No code copied; protocols are
> described in our own words.

### 10.1 Projects that touch the 4.x/5.x library
| Project | License | Last activity | Reads | Writes / how | Smart crates 5.x | Tested on | Notes / known issues |
|---|---|---|---|---|---|---|---|
| LegendT/serato-crates-sync [CSS] | MIT | runs logged to 27 Nov 2026 | `master`+`root` | Crates + missing tracks into **`root.sqlite` only**, Serato closed; Serato copies them into `master` at next launch. `--prune/--clean` write root then master (refused on 5.0). Nested crates supported. | no | 4.x (202) on 1 library, 5.0.0 (203) 3 runs, macOS only | Gated by schema number; 5.1 not mentioned; running check uses `pgrep` (no Windows). |
| Venut-Technologies/serato-dj-mcp [MCP] | see repo | 2026 | `master` | New top-level crates into `root.sqlite` in one `BEGIN IMMEDIATE` tx, bumps `serato.revision` | no (excluded) | Lite 4.0.9, one Mac | Pro untested. Stale `lock` rows noted. |
| BadMask121/ai-agents "DJ Sync" [DJS] | not stated | merged 7 Nov 2026 | `master`/`root` read-only | **Legacy files only**: `database V2`, `Subcrates/*.crate`, `neworder.pref`, Serato closed; "never touches SQLite"; Serato re-imports on launch via MD5 check | skipped | **5.0.0 real library** (spike script, ~414 tracks, 1 crate); 4.x refused | Rust writer output not yet loaded by a live Serato; crate colours and cues across re-import untested; streaming tracks refused. Preflight refuses if `autosync_disabled`, leftover `-wal`, unknown schema, or a crate file is older than the DB. |
| xue-yuan/cratify [CRF] | MIT | 2026 (no date shown) | copies of both DBs | Plans on a private copy, backs up, then writes **both `master` and `root`** in one tx; also writes genre/comment/colour into audio files | no | Pro 4.0 (202) only; refuses others | Checks that master/root mirror each other after write. FLAC/untagged files keep old tags and Serato may restore them. |
| mookiejones/serato-listener [SL] | not stated | 2026 | `master` (`query_only`) | Mirrors crate create/rename/delete/add/remove into `root.sqlite` (path from `master.connection`); backs both DBs up first; refuses while Serato runs | detects `.scrate` via `dj_container_metadata.filename` | not stated (cites 5.0.0.1251 binary) | — |
| mookiejones/crateCraft + serato-library-manager [CC2] | not stated | Nov 2026, very active | both | Writes `master.sqlite` (+ drive crate files + `database V2`) as one all-or-nothing step with snapshot/rollback (#379, closed 20 Nov 2026); registers restored crates in `master` because Serato 4/5 **deletes `.crate`/`.scrate` files the DB does not know** on launch (PR #152) | partial | **no real-hardware test** (labels `needs-serato-4/5`; synthetic fixtures) | Lots of process, little live verification; treat its claims as hypotheses. |
| peterjlay/crate-transfer | see repo | 2026 | `master` read-only | LAN crate transfer; snapshots before writes | — | — | — |
| Lexicon 1.10–1.12 (closed source) | proprietary | 1.12.x Nov 2026 | — | Writes the SQLite library directly (inferred from [LXF]: rows appear in `master.sqlite` right after sync, before Serato starts) | yes, buggy | — | [LXF] 24 Nov 2026: Lexicon 1.12.3 → Serato 5.1.0 smart crates created as `container` rows **without** the matching `smart_crate_rules` row. Serato then says "There is a problem with this Smart Crate. Please recreate the Crate." A fix shipped the same day, root cause unexplained; the user still had 5 broken crates. |
| Mixxx | GPL-2+ | — | legacy `database V2` + crates only | none | no | — | No Serato 4/5 SQLite support found. |
| serato-tools (PyPI) [ST] | MIT | 3.7.x 2026 | legacy files | legacy files only | `.scrate` only | — | No SQLite support found (PyPI page did not load for us). |

Takeaway: **nobody has a published, hardware-verified write path for 5.1**. Two families exist: (A) write SQLite directly
(CSS, MCP, CRF, SL, CC2, Lexicon), (B) write the legacy files and let Serato import them (DJS). The only public failure on
5.1 is in family A (Lexicon smart crates). Family B uses Serato's own import code, which §10.3 shows is a designed feature.

### 10.2 What the Windows 5.1.0.25 install shows [LOCAL]
- Store: `%LOCALAPPDATA%\Serato\Library\master.sqlite` (WAL, `-wal`/`-shm` present while running), `root.sqlite`
  (`journal_mode=delete`), `remote_libraries.sqlite`. `master.connection` maps locations to files:
  `1 = …\remote_libraries.sqlite`, `2 = D:/_Serato_/Library/location.sqlite` (**external/secondary drive store name**),
  `3 = …\root.sqlite`. Legacy export: `%USERPROFILE%\Music\_Serato_\` (`database V2`, `neworder.pref`, `Subcrates/`,
  `SmartCrates/`, `Export Backups/`, `Logs/`). No registry value for a custom library path (`HKCU\Software\Serato\SeratoDJ`).
- Log (`_Serato_\Logs\<date>.<pid>.log`) lines worth parsing in our diagnostics: SQLite 3.36.0 is Serato's engine;
  `quick_check` runs on both DBs at open; `Dbv2: Exporting DBv2 library to '<path>'` a few seconds after connect;
  `RefreshDBv2ImportStateAndAutoImport: … Old Library DJ Running? 0, Auto Import/Export disabled? N`.
- `PRAGMA user_version` = **203 on 5.1.0.25** (same as 5.0). `migration_script` (52 rows) also holds *downgrade* scripts,
  so a newer Serato can hand a drive back to an older one. The 203→202 script removes `asset.import_id`, `asset.explicit`,
  `asset.pending_tempo_map_analysis` (Lucid tempo-map analysis flag) and `space_asset.revision`. So 202↔203 is the
  Lucid/streaming-ID delta, and Serato 4 and 5 are designed to share location DBs.
- `root.sqlite` tables: `asset`, `asset_auxiliary`, `container`, `container_asset`, `container_asset_list_columns`,
  `dbv2_status`, `dj_asset_metadata`, `dj_container_metadata`, `last_seen_dbv2_library`, `master`, `migration_script`,
  `serato`, `smart_crate_rules`, `space`, `space_asset`, view `serato_db`. Key facts:
  - `asset`: `portable_id` (UNIQUE NOCASE), `revision`, tag columns as **text** (`year`, `track_number`, `key`), `bpm` REAL,
    `rating` REAL 0..1, `color` INT, `length_ms`, `is_beatgrid_locked`, `dj_play_count`, `analysis_flags`, `import_id` BLOB.
  - `container`: `(id, revision, parent_id, name, type, list_order, space_id, time_added, expanded, portable_id, color)`,
    `UNIQUE(parent_id, name NOCASE, type)`, FK `parent_id` **ON DELETE CASCADE**. `type` 0 = root, 1 = crate,
    **2 = smart crate** (Serato's own Stems smart crate has type 2). Smart crates (system **and** user, §10.9) carry a
    hidden name suffix (U+105E8A + db uuid): strip it for display, never write it.
  - `space_asset.revision` defaults to INT64 max, so rows from an older product look "newer than any sync".
  - Triggers (`ON db1.<table>`, so Serato attaches root as `db1`): inserting/deleting `space_asset`, `container_asset`,
    `container` (non-root) and updating `smart_crate_rules` set `space.revision = serato.revision`; deleting the last
    `space_asset` of an asset deletes the asset. Single-row guards on `serato` and `dbv2_status`.
  - `dbv2_status(last_import_revision, last_import_time, last_export_revision, last_export_time, migrate_old_smart_crate,
    autosync_disabled)`; `last_seen_dbv2_library(filename PK, size, md5_hash)` (fresh install: `database V2`, 72 bytes;
    `neworder.pref`, 0 bytes).
- `master.sqlite` adds UI/cache tables (`anonymous_table_N` sort caches with collation `serato_asset_string_comparator`,
  `assetlist_*`, `updated_*` change queues, `location`, `location_container`, `connection`, `lock`, `history_*`).
  `master.container` has no `revision`; `location_container(container_id, location_id, external_container_id)` maps master
  container ids to each location DB's ids. That is another reason not to write `master` by hand.

### 10.3 Serato's own legacy import/export ("DBv2 AutoSync") [LOCAL][DJS]
From the 5.1 binary's log strings and SQL, with the behaviour confirmed by [DJS] on 5.0.0:
1. **Export** (Serato → legacy files): on connect, a few seconds after changes, and on quit, per location. It writes to
   temporary files/dirs and renames them in place (`Subcrates`, `SmartCrates`, `neworder.pref`, `database V2`), backs up
   the previous set first, and skips if old Serato DJ is running. Smart crates **are exported** as `.scrate` from
   `smart_crate_rules` (rules that can't be expressed are skipped with a log line). After export it stores the size + MD5 of
   each file in `last_seen_dbv2_library` and sets `dbv2_status.last_export_revision`.
2. **Change detection**: at launch/connect it compares the current files to `last_seen_dbv2_library` (file count, size, MD5;
   invalid UTF-8 paths count as "changed"). Any difference ⇒ `IMPORT_REQUIRED`.
3. **Auto import**: runs when import is required, AutoSync is not disabled (`dbv2_status.autosync_disabled = 0`) and old
   Serato DJ is not running. Two stages: (a) parse `database V2` + crates + `.scrate` (`ProcessSmartCrateRuleTag`) +
   `neworder.pref` + collapsed prefs into a **temporary database**; (b) **reconcile** it into the location DB (creates
   missing ancestor crates, updates smart crate names). [DJS]: crate contents are replaced by the file's contents; deleting
   a `.crate` deletes the crate; tracks stay in the library; new tracks need only `ttyp` + `pfil`.
4. Both directions take the DBv2 **named mutex** (§10.5) and refuse to run while old Serato DJ holds it.
This is the same pipeline Serato uses to migrate 3.x users, so it is the most exercised write path into the 5.x library.
Open (VERIFY on our install): does import overwrite `asset` metadata fields (title/BPM/key/colour) from `database V2`, or
does it only add tracks and crates? Does it import smart-crate *rules* changed in a `.scrate`, or only new smart crates?

### 10.4 Smart crates in 4.x/5.x [LOCAL][LXF]
- Storage: a `container` row with `type = 2` + **exactly one** `smart_crate_rules(container_id PK, revision, version, rules
  TEXT, needs_refresh)` row in the same location DB (master mirrors it). A missing rules row ⇒ broken crate in the UI [LXF].
  `smart_crate_rules` dates from early schema (~v28), so 4.x has the same storage.
- `rules` is JSON. Serato's own Stems crate stores:
  `{"spaces":["Serato Library","iTunes"],"conjunction":"AND","live_updates":true,"rules":[{"type":"UINT32","attribute":"stems_analyze_state","operation":"GREATER_THAN_OR_EQUAL_TO","version":1,"value":1}]}`.
  `attribute` = an `asset` column name. Types seen in the binary: `STRING`, `UINT32`, `BOOLEAN` (date type name VERIFY).
  Operations: `IS`, `IS_NOT`, `CONTAINS`, `DOES_NOT_CONTAIN`, `GREATER_THAN_OR_EQUAL_TO`, `LESS_THAN_OR_EQUAL_TO`, `BEFORE`,
  `AFTER`. Legacy `.scrate` comparisons known to 5.1: the 10 in §4 plus `cond_eq_bool` / `cond_neq_bool`.
- Smart crates cannot have child crates, cannot be expanded, and tracks cannot be added to them by hand (binary error strings).

### 10.5 Locking and process coordination [LOCAL]
- `serato_library_ipc_lock_tool.exe` (52 KB, signed by Serato Limited) is started by Serato DJ Pro as a **child process**
  (log: `[Thread] Starting …serato_library_ipc_lock_tool.exe`). It is a tiny stdin/stdout server: it reads text commands
  from its parent (`CreateMutexW`, `WaitForSingleObject` with a ms timeout, `ReleaseMutex`, `CloseHandle`, `Exit`), calls
  those Win32 APIs, and exits on a broken pipe. Likely reason: a Win32 mutex belongs to the thread that took it, and Serato's
  async library code needs one owner it can release from any thread. It is **not** a user CLI.
- The mutex it holds is named after the legacy DB path: **`C:/Users/<user>/Music/_Serato_/database`** (forward slashes, no
  `Global\` prefix, session namespace; seen in `\Sessions\<n>\BaseNamedObjects`). Serato's code calls it the DBv2 "shared
  mutex" (`WindowsMutexLock` in namespace `dbv2`). It guards reads/writes of `database V2` + crates against Serato DJ 3.x
  ("Old library DJ") and other Serato apps. A drive store presumably uses `<drive>:/_Serato_/database` (VERIFY).
- SQLite level: `master.lock(time_locked, duration_locked, lock_policy, owner_process_id, owner_process_name,
  owner_machine_id, owner_application_id)`; one row per owner (here `Serato DJ Pro.exe`, its pid, policy 1). Serato apps
  use it for "Pass the Baton": a second Serato app asks the owner to close the library (`RequestLibraryLock`,
  `PassTheBatonDialog`). Stale rows survive crashes [MCP], so liveness = the row's pid is a running process with that name.
- Running-detection recipe for us (no unsafe code): (1) process list (`sysinfo`) for `Serato DJ Pro`, `Serato DJ Lite`,
  `Serato DJ`, `serato_library_ipc_lock_tool`, `Serato Studio`, `SeratoVideo`; (2) `master.lock` rows whose pid is alive;
  (3) on Windows, optionally try to open the named mutex above. (3) needs a Win32 binding, and `windows` crate calls are
  `unsafe`, so it needs an ADR exception or a vetted safe wrapper. Skip it in B1: (1)+(2) are enough when we refuse while
  Serato runs.
- 4.0 removed the old user-facing "library lock" option (Serato forum, Dec 2025). 5.0 added "Protect Library" (setting
  `protect_library_enabled` in the binary); semantics VERIFY.

### 10.6 Safest known write protocol for 5.1 (our recommendation)
Use Serato's own import (family B) for crates and smart crates. Never write `master.sqlite`. Write SQLite directly only for
what import can't carry, and only after fixtures prove it.
1. **Preflight (refuse = read-only with a reason, SAFE-06)**: Serato not running (§10.5 recipe); `root.sqlite`
   `user_version` ∈ {203} for 5.x (202 for 4.x only after its own fixture); `dbv2_status.autosync_disabled = 0`; **legacy
   files in sync**: MD5/size of `database V2`, `neworder.pref` and every crate file equal the `last_seen_dbv2_library` rows.
   Otherwise Serato has a pending import or the user edited elsewhere: import first, or refuse. No stale `-journal` next to
   `root.sqlite`. Resolve the target paths from `master.connection` (read on a copy) and show them (SAFE-09).
2. **Backup**: copy every `_Serato_` folder we touch + `root.sqlite` + `master.sqlite`(+`-wal`/`-shm`), using the SQLite
   backup API on copies (SAFE-01). Serato's own `Library/Backups` and `Export Backups` are a second net; list them.
3. **Write legacy files only**, each to a temporary name in the same folder followed by an atomic rename, keeping unknown
   tags/records byte for byte (§2, §3): crates `Subcrates/<a>%%<b>.crate`, smart crates `SmartCrates/<a>≫≫<b>.scrate`
   (only the rule set 5.1 can import: §4 field ids + 12 comparisons), `neworder.pref`, and `database V2` only for new
   tracks (`ttyp`+`pfil` minimum) or for fields proven to import. Every crate path must match the drive store the track
   lives on (§1.1).
4. **Never** delete a crate we did not create unless the user ticked it (SAFE-01): deleting the `.crate` file deletes the crate.
5. **Verify** (SAFE-02): ask the user to start Serato (or detect it starting) and wait for the log line of a completed
   import (`OnLocationImportCompleted`; next launch logs `IMPORT_NOT_REQUIRED`). Then quit, re-read `root.sqlite` on a copy
   and diff containers, `container_asset` counts/order and `smart_crate_rules` against the plan. Mismatch ⇒ offer a
   one-click restore of the step-2 backup.
6. **Cues/grids/BPM/key/colour**: in-file tags (E15) or, if import proves to carry them, `database V2`. Direct `asset`
   updates in `root.sqlite` are the fallback: one transaction, bump `serato.revision` and stamp each row's `revision` (no
   trigger fires on `asset` updates), then `foreign_key_check`. Each field must be proven with a fixture first.

Why family A (direct SQLite) is not the default: the schema changes between minors (202→203 rebuilt `asset`); `master`
keeps id maps and change queues we would have to imitate; Serato deletes nested/unknown crates and `.crate` files it does
not know (CSS, CC2 #82); and the only public 5.1 smart-crate failure is a direct-write bug [LXF]. If import (§10.3) turns
out not to carry something we need (e.g. crate colour, smart-crate rule edits), fall back to the CSS/MCP protocol in §6,
**into `root.sqlite` only**. Always write a type-2 container together with its `smart_crate_rules` row in one transaction.

### 10.7 What to verify on the local 5.1.0.25 install (fixture script, before any write ships)
1. Quit Serato cleanly; record whether `master.sqlite-wal` remains and whether the `last_seen_dbv2_library` MD5s match the files.
2. Add 3 tracks + 2 crates (one nested) + 1 smart crate in Serato; quit; snapshot `_Serato_` + both DBs (golden fixture 5.1).
3. Edit a `.crate` offline (add/remove/reorder) and relaunch: confirm the import log line + SQLite order. Repeat for
   delete-crate, new nested crate, `neworder.pref` reorder, new `.scrate`, and an edited `.scrate` rule.
4. Edit a `database V2` field (title, BPM, key, colour, `bbgl`) for an existing track and relaunch: does SQLite take it?
5. Find the UI setting that sets `autosync_disabled = 1` and confirm import is skipped.
6. Confirm the drive-store mutex name and the `D:/_Serato_/Library/location.sqlite` layout with an external drive.
7. Repeat 2–4 with Serato DJ Pro 4.x (user_version 202) before enabling 4.x writes.

### 10.8 Measured on the local 5.1.0.25 install (2026-12-01) [LOCAL]
Golden fixture (real paths, **not committed**): `fixtures-private/serato-5.1.0.25-win/after-quit/` (git-excluded locally).
Library: 1 crate "Icarus - Low Key (98)" (97 FLAC, added by dropping a folder) + subcrate "Crate 1" (3 tracks). No user smart
crate, colour or cue yet, so §10.7 step 2 is only partly done.
- **Clean quit removes `master.sqlite-wal`/`-shm`** (VERIFY 17 answered): a leftover `-wal` while Serato is not running =
  unclean exit. `root.sqlite` stays `journal_mode=delete`.
- **Export timing**: not on every edit. Seen at connect, ~2 min after the edits (20:22, log "export status updated to:
  Automatic") and on quit, right after Serato zips both DBs into `Library/Backups`. While Serato runs the legacy files can be
  stale, one more reason to refuse while it runs.
- After the quit export, `last_seen_dbv2_library` has one row per file (`database V2`, `neworder.pref`, each
  `Subcrates/<name>.crate`) and **size + MD5 match the files byte for byte**. So the §10.6 preflight check works as designed.
  `dbv2_status.last_export_revision` = the highest `container.revision` (45).
- On quit Serato also copies the whole `_Serato_` folder to **`<Music>/_Serato_Backup/`** (via `_Serato_BackupTemp`; log
  "Backing up location: C:/"). A third safety net we can list in the restore UI.
- `dj_container_metadata(container_id, revision, export_state, filename)`: `filename` = the exported crate file name
  (`Icarus - Low Key (98)%%Crate 1.crate`), `export_state` 0 for both. This is the crate-file ↔ container map (VERIFY 18, partly).
- `database V2` (82,781 B, 97 `otrk`): only `vrsn` + `otrk` at top level. Each track has the same 33 tags in this order:
  `ttyp pfil tsng tart talb tlen tsiz tbit tsmp tbpm [tcmp] [ttyr] tadd tkey uadd utkn utme ufsb udsc utpc bhrt bmis bply blop
  bitu bovc bcrt biro bwlb bwll buns bbgl bkrk` (empty text fields are left out). Text formats (VERIFY 11):
  `tlen` = `MM:SS.cc` (`02:52.71`); `tsiz` = MiB, 1 decimal, `MB` (`13.1MB` for 13,753,100 B); `tbit` = `1376.0kbps`;
  `tsmp` = `44.1k`; `tbpm` = 2 decimals (`118.00`); `tadd` = unix seconds **as text** (same value as `uadd`); `ttyr` copies the
  tag as-is (`2021-02-10`); `tkey` = musical notation (`Ebm`, `F#m`, `Ab`). `ufsb` = exact file size in bytes. `bovc` = 1
  after analysis. `bmis`, `bbgl`, etc. are written as 1-byte bools even when 0.
- Paths: `pfil`/`ptrk` drive-relative without drive letter (`Users/Samurai/Downloads/...`), `/` separators, NFC (10 non-ASCII
  paths, all NFC). Matches §1.1.
- `.crate`: `vrsn` = `1.0/Serato ScratchLive Crate`, then **7 `ovct`** (`song 250`, `artist 250`, `bpm 30`, `key 30`,
  `album 250`, `length 250`, `comment 250`; `tvcw` = width text), **no `osrt`**, then `otrk{ptrk}` in crate order. Subcrate file
  = `Parent%%Child.crate`, and the parent file lists only its own tracks (97 here; the child's 3 are also direct members).
- **`neworder.pref` is UTF-16BE without BOM** (not ASCII as §1.1 implied; VERIFY 13): one record for the whole file:
  `[begin record]\n`, one `[crate]<full %% path>\n` per crate in display order (parent before child), `[end record]\n`.
- No `collapsed.pref` was written although the parent crate is `expanded = 1` in SQLite.
- `SmartCrates/` stays empty: Serato's own system smart crate (Stems, hidden-suffix name) is not exported.
- Still open from §10.7: user smart crate → `.scrate` export (step 2) and hot cues; steps 3/4 done in §10.9.

### 10.9 Offline write → Serato import, measured (2026-12-01, 5.1.0.25) [LOCAL]
Fixtures (not committed): `fixtures-private/serato-5.1.0.25-win/{before-offline-edit,after-offline-import}/`.
With Serato closed and the §10.6 preflight passing (all `last_seen_dbv2_library` MD5s equal), a Python spike wrote six edits
to the legacy files only (temp file + rename, unknown records copied byte for byte), then Serato was opened once and quit:
| # | Edit (legacy file) | Result in `root.sqlite` |
|---|---|---|
| 1 | `Parent%%Crate 1.crate`: 3 tracks reversed + 1 appended | **imported**: 4 rows, `list_order` 1–4 in file order |
| 2 | new top-level `CF Test.crate` (2 tracks, header + `ovct` copied from another crate) | **imported**: container type 1 under the library root |
| 3 | new nested `CF Test%%CF Child.crate` | **imported** with `parent_id` = CF Test (nested crates work through import) |
| 4 | new `SmartCrates/CF Smart.scrate`: `rart{brut=1}`, `rlut{brut=1}`, 7 `ovct`, `rurt{urkt=15, trft=cond_greq_uint, urpt=120}` | **imported**: container **type 2** + `smart_crate_rules` row `{"conjunction":"AND","live_updates":true,"rules":[{"type":"UINT32","attribute":"bpm","operation":"GREATER_THAN_OR_EQUAL_TO","version":1,"value":120}]}`, `spaces` `["Serato Library","iTunes"]` |
| 5 | `neworder.pref`: two `[crate]` lines added | order kept (`container.list_order` 3 for CF Test) |
| 6 | `database V2`: `ulbl` = `0xFF9999` added to track 0; `tsng` + " (CF edit)" on track 1 | **imported**: `asset.color` = 16751001 (= `0xFF9999`, same integer); `asset.name` = new title |

Import log: `Location 'C:/' DJ library status is now IMPORT_REQUIRED` → `Dbv2: Starting DBv2 import of '<_Serato_>/database V2'`
→ a temporary `Library/dbv2-import-<id>.sqlite` is attached + `quick_check` → `Sync: Updated 97 assets … Added/Updated 4 container
entries`. Afterwards `dbv2_status.last_import_revision` = 50 and `last_seen_dbv2_library` holds **our** files' size + MD5 (all 7);
Serato did not re-export at quit (files keep our timestamps), so the next launch is `IMPORT_NOT_REQUIRED`.

Findings that change the plan:
- **The import rewrites every asset from `database V2`** ("Updated 97 assets", every `asset.revision` bumped to 50). So
  `database V2` is authoritative for track metadata on import: a stale or partial `database V2` would overwrite newer SQLite
  values. Our writer must start from the file Serato just exported (MD5 preflight) and change only the fields in the plan.
- **User smart crates also get the hidden suffix**: name = `CF Smart` + U+105E8A + location uuid (hex, no dashes), like Serato's
  Stems crate. The suffix marks type-2 containers, not system ones (corrects §10.2): match smart crates by
  `dj_container_metadata.filename`, show the name without the suffix, never write the suffix ourselves.
- Smart crates have **no `container_asset` rows**; members are computed live. A `.scrate` without `otrk` entries is fine.
- `dj_container_metadata.filename` is filled for every imported crate and smart crate: the file ↔ container map for the
  SAFE-02 verify (VERIFY 18 answered for import).
- Crate colour (`container.color`) stays NULL; no `.crate` field is known for it (VERIFY 7 still open).
- Hot cues were not tested (they live in the audio file, E15).

**Conclusion**: family B (§10.6) is proven on 5.1.0.25 for crates, nested crates, a smart crate (bpm ≥), crate order, track
colour and title. Still to prove before B1 ships: deleting a `.crate`, other smart-crate fields/operators, 4.x (202), a drive store.

### 10.10 End-to-end in the app (2026-12-01, CrateForge dev build + Serato 5.1.0.25) [LOCAL]
Fixture (not committed): `fixtures-private/serato-5.1.0.25-win/{before-app-test,after-app-export}/`.
1. **Import** (Sync → Serato DJ → Import, `Music\_Serato_`): preview 97 tracks / 5 lists / version 203 supported / 104
   entries; imported 97 tracks, paths resolved on `C:/` correctly, tree = Icarus folder (own list + Crate 1), CF Test folder
   (own list + CF Child), CF Smart (static, empty).
2. **Export** of one new playlist "CF Export" (3 tracks): preview 0 added / 0 updated / 1 list added; wrote exactly
   `Subcrates/CF Export.crate` (new) + `neworder.pref` (one line appended), every other file byte-identical; verify OK;
   backup in `<app data>/backups/serato/<ms>-_Serato_/`; no temp files left.
3. **Serato** opened once: `IMPORT_REQUIRED` → `Sync: Updated 0 assets … Added/Updated 3 container entries`; `CF Export`
   container with the 3 tracks in order; nothing else changed. A later Serato export left all files in sync.
Learned:
- The generic export diff counted all 97 tracks as "updated" (Serato stores fewer fields than our snapshot). The Serato
  preview now uses the writer's own counts (exact). A whole-library export of a library imported from Serato would add the
  import folder ("Serato DJ") as a crate holding copies of every crate, and a static copy of each smart crate: the
  round-trip folder problem, shared by every adapter (open decision).
- Round trip after both fixes (unwrap the import folder, same color label = no change; re-import first so the folder is
  recorded): whole-library export preview = **"Nothing would change"** (0 tracks, 0 lists).
- Serato's own `.scrate` export writes `rurt` as `trft, urkt, urpt` (we wrote `urkt, trft, urpt`; both import) and a snapshot of
  the matching tracks as `otrk` (61 here). `neworder.pref` lists smart crates too, as `[crate]<name>`, first.

### 10.11 Serato 5 in-file grid: `Serato Tempo Map` (measured 2026-12-01, 5.1.0.25) [LOCAL]
Serato 5.1 analysis of 97 FLAC files wrote **no** `SERATO_BEATGRID` and no `SERATO_MARKERS_V2` (no cues were set), but
`SERATO_TEMPO_MAP`, `SERATO_ANALYSIS_FLAGS` (5 bytes), `SERATO_IMPORT_ID` (24 bytes, = `asset.import_id`), `SERATO_AUTOGAIN`,
`SERATO_OVERVIEW`. Tempo map = Lucid Beatgrid (VERIFY 10 partly answered). Container like the other FLAC tags (base64 of
`application/octet-stream\0\0Serato Tempo Map\0` + payload); the GEOB description for MP3/AIFF is presumably
`Serato Tempo Map` (VERIFY with an MP3), MP4 name unknown.
Payload (big-endian):
| Offset | Type | Meaning |
|---|---|---|
| 0 | 4 bytes | `02 00 00 01` (version/header; constant in all 97 files) |
| 4 | `f64` | first beat, seconds (may be **negative**: a beat before the file start) |
| 12 | `u32` | segment count n |
| 16 + 33k | `u64` | segment start in ticks, **960 per beat** (first = 0, strictly increasing) |
| +8 | `f64` | BPM of the segment |
| +16 | `f64` | beat length as a fraction of a whole note: `0.25` (quarter) in every file |
| +24 | `u8` | `1` in every file (meaning unknown) |
| +25 | 8 bytes | zero in every file |
Length = 16 + 33n exactly (95 files n=1 → 49 bytes; "Innerbloom" n=13 → 445; "Kin" n=10 → 346). 960 ticks/beat is
inferred: it is the only unit that puts the last segment inside the track on both multi-tempo files (554.8 s of 578 s;
285.7 s of 324.3 s); 480 runs past the end, 1920 ends halfway. The BPM of 1-segment maps matches `tbpm` (117.998 vs 118.00).
Our reader (`decode_tempo_map`) accepts only this exact layout (unknown variants → no grid), converts segments to grid
markers (time of segment k = first + Σ beats·60/BPM), moves a negative first beat forward by whole beats, and sets
`beat_in_bar` = 1 (the map has no downbeat). Downbeat, the meaning of `0.25`/`1`, and writing it back: VERIFY (E15).
Markers2 decoding follows §5.2 for `CUE` (slot, ms, RGB, name) and `BPMLOCK`; `LOOP` per §10.12.

### 10.12 Markers2 measured (2026-12-02, 5.1.0.25, FLAC) [LOCAL]
3 hot cues (one named), 1 saved loop and "Enable Beatgrid Lock" (library right-click menu; the Edit Grid panel has
no lock) on one FLAC. Serato wrote `SERATO_MARKERS_V2` = MIME/name header + `01 01` + base64 (wrapped at 72 chars
with `\n`) of `01 01`, entries, `00`:
- `COLOR` 4: `00 ff ff ff` (track color unset).
- `CUE` 13 + name: `00`, slot u8, ms u32, `00`, RGB(3), `00 00`, name NUL — matches §5.2. Default colors CC0000,
  CC8800, 0000CC for slots 1–3.
- `LOOP` 21 (empty name): `00`, slot u8, start u32 ms, end u32 ms, `ff ff ff ff`, `00`, RGB(3) (default 27AAE1),
  locked u8, name NUL. So the "ARGB" in §5.2 is `00`+RGB and the `00 00 00` padding is absent on 5.1.
- `BPMLOCK` 1: `01` after locking, `00` before.
Our reader takes loop color and name from these offsets (regression test with the real bytes).
App import checked the same day: 97/97 grids, the 3 hot cues + loop land in `cue` with these colors/names.
> NOTE (E26): `BPMLOCK` is decoded but not stored yet — the library has no grid-lock field until field locks
> (SAFE-08, E25); then it maps to a lock on the grid.
Reading opens each audio file (tags only, ~12 ms for 97 files on all cores) and only for files in approved folders
(fs_guard); the import shows how many were not allowed.

Sources (2026-12): https://github.com/BadMask121/ai-agents/pull/25 ; https://github.com/BadMask121/ai-agents/blob/main/docs/dj-sync/44-serato-library.md ;
https://discuss.lexicondj.com/t/urgent-smart-crate-sync-failure-lexicon-1-12-3-serato-dj-pro-5-1-0/3709 ;
https://github.com/mookiejones/crateCraft/issues/379 ; https://github.com/mookiejones/serato-library-manager/pull/152 ;
https://github.com/mookiejones/serato-listener ; https://github.com/xue-yuan/cratify ; https://github.com/peterjlay/crate-transfer ;
https://github.com/LegendT/serato-crates-sync ; https://github.com/Venut-Technologies/serato-dj-mcp ;
https://serato.com/forum/discussion/2069859 (4.0 removed library lock) ; local install: Serato DJ Pro 5.1.0.25, Windows 10.

### 10.13 Serato DJ Pro 4.0.9 (macOS) measured (2026-12-02) [LOCAL]
Real library on macOS 26.7, Serato DJ Pro 4.0.9.3054, read from private copies only (no write, Serato untouched):
- `~/Library/Application Support/Serato/Library/` holds `master.sqlite`, `root.sqlite`, `beatport.sqlite`,
  `tidal.sqlite`, `Backups/` (macOS path in §1.2 **confirmed** for 4.x). Both `master` and `root` have
  `PRAGMA user_version` **202** and `journal_mode=delete` (master is not WAL on 4.0.9; §1.2 describes 5.x).
  `root.asset` 6,928 rows, `master.asset` 18,313; `root.container` 61, `master.container` 246.
- Legacy files: `database V2` 6.8 MB (6,928 tracks), 54 crates, no smart crates, `neworder.pref`. Our reader: 6,928
  tracks, 52 top-level lists, no bad headers, `out_of_sync` empty (56 `last_seen_dbv2_library` rows).
- **A parent crate can exist only in `neworder.pref`**: `Leo%%pop.crate`, `Leo%%Hip Hop.crate`, `Leo%%warme up.crate`
  with no `Leo.crate`, and `[crate]Leo` listed before its children. Writing back must not create the parent file.
- 191 tracks carry trailing spaces in text fields (`tsng`, `talb`, `tart`: `"Beyoncé "`). We read text trimmed, so
  the writer must treat Serato's untrimmed text as equal or it rewrites those records on every export.
- Both were found by an unchanged read → write on this library (2 files would have changed) and are fixed; after the
  fix the plan is empty and re-read is identical (`unchanged_export_writes_nothing`). Writes on 202 stay off
  (`SUPPORTED_SCHEMAS = [203]`): enabling them still needs the import-into-Serato proof of §10.9 on a 4.x library.
- **Paths are NFD on macOS**: 1,691 of 6,928 `pfil` values carry combining marks (`Arrependidac\u0327o`), while our
  library stores paths NFC (`track.path`). With a lowercase-only path key, an import → export would have appended
  1,692 duplicate tracks and rewritten 31 crates. Paths now compare NFC + lowercase, and an existing track keeps
  Serato's exact spelling in crates (`nfd_paths_match_our_nfc_paths`). The same file: Traktor keys compare NFC too.
- In-file tags of 798 local files (795 MP3, 2 WAV, 1 M4A): all 782 Markers2 decode (3,303 cues); every non-empty
  grid decodes. 25 MP3s carry an empty BeatGrid (7 bytes, 0 markers) = no grid.

