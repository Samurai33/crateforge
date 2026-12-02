# DJ software formats — implementation notes

> Items marked **VERIFY** are from memory/community reverse engineering; confirm against a real
> library export before shipping. Keep sample libraries in `fixtures/<app>/` (gitignored if large).
> Reference implementations to *read* (respect licenses, don't copy GPL code): pyrekordbox (MIT),
> rekordcrate (Rust, MPL-2.0), triseratops (Rust, MPL-2.0), serato-tags (Python), libdjinterop (LGPL),
> Mixxx source (GPL — read only).

## Rekordbox (SYNC-01) — process names `rekordbox`, `rekordboxAgent`
**XML (P0 — officially supported import/export)**. Root `DJ_PLAYLISTS Version="1.0.0"` → `PRODUCT`, `COLLECTION Entries`, `PLAYLISTS`.
- `TRACK`: `TrackID, Name, Artist, Composer, Album, Grouping, Genre, Kind, Size, TotalTime(s), DiscNumber, TrackNumber, Year, AverageBpm, DateAdded(yyyy-mm-dd), BitRate, SampleRate, Comments, PlayCount, Rating(0,51,102,153,204,255), Location(file://localhost/ URL-encoded), Remixer, Tonality, Label, Mix, Colour(0xRRGGBB)`.
- `TEMPO Inizio(s) Bpm Metro("4/4") Battito(1-4)` — one per grid segment.
- `POSITION_MARK Name Type(0 cue,4 loop) Start(s) End(s) Num(-1 memory, 0..7 hot) Red Green Blue`.
- Playlists: `NODE Type="0"` folder (`Count`), `Type="1"` playlist (`KeyType="0"`, `Entries`) → `TRACK Key=TrackID`.
- XML import in rekordbox is user-driven (Preferences → bridge). Show instructions after export.
**master.db (P1, read)**: rekordbox 6/7 SQLCipher-encrypted SQLite (`djmdContent`, `djmdCue`, `djmdPlaylist`, `djmdSongPlaylist`, `djmdHistory`...). Key handling per pyrekordbox docs — **VERIFY legal/ToS stance before writing to master.db**; MVP writes via XML only.
**ANLZ files** (`PIONEER/USBANLZ/.../ANLZ0000.DAT/.EXT/.2EX`): cues (PCOB/PCO2), beatgrid (PQTZ), waveforms. Use for read; parse with `binrw` following rekordcrate/pyrekordbox structure docs.
**USB export** (`PIONEER/rekordbox/export.pdb`, DeviceSQL): read for SYNC-12 (history/cues done on CDJs).

## Serato DJ Pro/Lite (SYNC-02) — process `Serato DJ Pro`, `Serato DJ Lite`
- Library: `~/Music/_Serato_/database V2` (+ `_Serato_` on each external drive root with drive-relative paths). Binary: big-endian TLV records; 4-char tag, u32 len. `vrsn` header (UTF-16BE), `otrk` track records containing `pfil` (path, UTF-16BE), `tsng` title, `tart` artist, `talb`, `tgen`, `tbpm`, `tkey`, `tcom`, `tadd`, `bmis` (missing) … **VERIFY full tag list**.
- Crates: `_Serato_/Subcrates/<Parent>%%<Child>.crate` (same TLV; `otrk`→`ptrk` paths). Smart crates `SmartCrates/*.scrate`.
- **Serato 4.0** introduced a new database (Lexicon 1.10 added support) — **VERIFY structure** on a Serato 4 install; keep adapter versioned (`serato_v2`, `serato_v4`).
- **In-file data (GEOB / equivalents)**: `Serato Markers2` (base64 payload: `CUE` idx/pos ms/color/name, `LOOP`, `COLOR` track color, `BPMLOCK`), `Serato BeatGrid` (markers: non-terminal pos+beats_until_next, terminal pos+bpm), `Serato Autotags` (bpm, auto gain), `Serato Overview`, `Serato Analysis`. MP3/AIFF: ID3 GEOB; M4A: `----:com.serato.dj:*` atoms; FLAC/Ogg: Vorbis comments `SERATO_MARKERS_V2` etc. (base64). Use `triseratops` crate as reference.
- **SAFE-03**: before any tag write on a Serato-linked file, read & store all Serato frames; after write, re-read and byte-compare; restore on diff.
- Limits: 8 hot cues, 9 saved loops, no memory cues. 18-color cue palette (VERIFY RGB table).

## Traktor Pro 3/4 (SYNC-03) — process `Traktor`
- `~/Documents/Native Instruments/Traktor <ver>/collection.nml` (XML, UTF-8). Pick newest version folder.
- `ENTRY TITLE ARTIST` → `LOCATION DIR="/:Users/:me/:Music/:" FILE="x.mp3" VOLUME="Macintosh HD" VOLUMEID`, `ALBUM TITLE TRACK`, `INFO BITRATE GENRE LABEL COMMENT KEY PLAYTIME RANKING(0-255) IMPORT_DATE("2026/1/2") FLAGS COLOR(1-7)`, `TEMPO BPM BPM_QUALITY`, `MUSICAL_KEY VALUE(0-23)`, `LOUDNESS`.
- `CUE_V2 NAME DISPL_ORDER TYPE(0 cue,1 fade-in,2 fade-out,3 load,4 grid,5 loop) START(ms) LEN(ms) REPEATS HOTCUE(-1 or 0..7)`. Beatgrid = TYPE 4 marker + TEMPO BPM.
- Playlists: `PLAYLISTS > NODE TYPE="FOLDER" NAME="$ROOT" > SUBNODES > NODE TYPE="PLAYLIST" > PLAYLIST ENTRIES TYPE="LIST" > ENTRY > PRIMARYKEY TYPE="TRACK" KEY="<VOLUME><DIR><FILE>"`. Smart: `TYPE="SMARTLIST"` (limited).
- Traktor key index 0-23 → mapping table in `cf-core::key` (VERIFY order: 0=C,1=C#... major then minor).
- Write: full-file rewrite to temp → atomic rename; keep unknown elements verbatim (round-trip via `quick-xml` events, not serde).
- Limits: 8 hot cues, no memory cues (non-hot cues exist as HOTCUE=-1 — map memory cues there; VERIFY display).

## Engine DJ (SYNC-04) — process `Engine DJ`
- `<Music>/Engine Library/Database2/m.db` (+ same on each USB drive root). SQLite.
- Tables: `Track` (path relative to DB dir, title, artist, bpmAnalyzed, key (0-23), rating, ...), `Playlist` (id, title, parentListId, nextListId — linked list order), `PlaylistEntity` (listId, trackId, nextEntityId — linked list), `PerformanceData` (trackId, trackData, beatData, quickCues, loops, overviewWaveFormData — blobs zlib with 4-byte BE uncompressed length prefix, Qt qCompress style). `Information` (uuid, schema version).
- **Order bugs reported by users** come from these linked lists — write them in one transaction and verify (SAFE-02).
- Reference: libdjinterop docs for blob layouts (VERIFY per schema version 2.x/3.x/4.x; refuse unknown versions).
- Limits: 8 hot cues, 8 saved loops.

## VirtualDJ (SYNC-05) — process `virtualdj`
- `~/Documents/VirtualDJ/database.xml` (+ per-drive `VirtualDJ/database.xml`). `<Song FilePath FileSize>` → `<Tags Author Title Genre Album Label Remix Year Bpm Key Flag Grouping Comment/>`, `<Infos SongLength Bitrate PlayCount LastPlay FirstSeen/>`, `<Scan Version Bpm(seconds per beat!) AltBpm Volume Key/>`, `<Poi Pos(s) Type="cue|beatgrid|loop|remix|automix" Num Name Color Size/>`.
- Playlists: `Folders/*.vdjfolder` XML `<VirtualFolder><song path=... /></VirtualFolder>`. Smart: `*.vdjfolder` with `filter=`.
- Many hot cues (up to 128?) — VERIFY; treat as 16.

## Mixxx (SYNC-13) — process `mixxx`
- `~/.mixxx/mixxxdb.sqlite` (Linux), `~/Library/Containers/org.mixxx.mixxx/Data/Library/Application Support/Mixxx/` (mac), `%LOCALAPPDATA%\Mixxx\` (win).
- Tables: `library`, `track_locations`, `cues` (type, position in **stereo samples** (frames×2), length, hotcue, label, color), `Playlists`, `PlaylistTracks`, `crates`, `crate_tracks`. Beatgrid in `library.beats` protobuf blob (`beats_version`).

## djay Pro (SYNC-06, P2)
Proprietary DB (YapDatabase-like on mac). Lexicon supports it; research later. Fallback: export M3U + tags.

## Apple Music / iTunes XML (SYNC-07)
`Library.xml` plist: Tracks dict (Track ID, Name, Artist, Location, Rating 0-100, Play Count, Date Added), Playlists array (Playlist Items → Track ID). Parse with `plist` crate.

## Cross-cutting
- **MP3 timing offset**: apps decode MP3 with/without LAME/Xing encoder delay compensation, so cues can be shifted ~26–50 ms between apps. Store cues relative to *our* decoder (symphonia, gapless on) and apply per-app offset table `cf-formats::offsets` (VERIFY per app with a click-track fixture).
- **Key table** (`cf-core::key`): 24 rows × {camelot "8A", open_key "1m", musical "Am", rekordbox Tonality, traktor index, engine index, serato string}.
- **Colors**: each app palette as `[(r,g,b)]`; map with nearest Lab ΔE.
- **Paths**: Traktor `/:` separators + volume; Engine/Serato drive-relative; rekordbox file URL; Windows drive letters ↔ mac volume names via LIB-14 remap table.

> NOTE (E10 round 1, still **VERIFY** against real exports before shipping):
> - Rekordbox: `POSITION_MARK` Type 1/2/3 written for fade-in/fade-out/load; `Metro="4/4"` on every TEMPO;
>   hot slots above 7 written as-is; `album_artist` has no XML attribute (lost on export); playlist
>   `KeyType="1"` (location keys) not resolved — real exports use `KeyType="0"`.
> - Apple Music: XML plists only (binary rejected); DOCTYPE allowed only without internal subset/ENTITY;
>   depth pre-scanned before the `plist` crate parses. `Album Rating Computed` not checked.
> - Traktor: `KEY_NAMES` order (0..11 major from C, 12..23 minor from C); COLOR 1..7 RGB palette is an
>   approximation; mac boot-volume detection is a heuristic ("Macintosh HD" default); grid written as
>   `CUE_V2 TYPE=4 NAME="AutoGrid"`; playlist UUIDs are a deterministic hash; a fresh minimal NML (no
>   VOLUMEID/MUSICBRAINZ) must be confirmed to load. Fields we hold as empty don't clear Traktor's value.
>   BITRATE is stored in kbps (NML bps / 1000).

> NOTE (E25, LIB-17 extra fields): only attributes a format natively has are mapped; everything else stays in our library
> (field compatibility matrix, SYNC-16). Rekordbox XML: `Mix` read/write (already), nothing else (no Producer/Lyricist/
> Publisher/Comment 2/Extra/score attributes). Traktor NML: `INFO MIX` and `INFO PRODUCER` read/write (`SnapTrack.mix`,
> new `SnapTrack.producer`) and Comment 2 ↔ `INFO RATING` (Traktor's free-text "Comment 2" column; stars are `RANKING`;
> VERIFY on a live collection); Lyricist, Publisher, Extra 1/2 and the scores are not mapped (no attribute we can
> confirm). Apple Music XML, M3U and Serato (`docs/formats/serato.md` frame list): no native field, not mapped.
> Only `mix`, `producer` and `comment2` exist on `SnapTrack`; the other extra fields are never exported.
