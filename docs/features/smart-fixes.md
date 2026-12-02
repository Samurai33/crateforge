# Smart Fixes & Recipes (FIX-*)

Sidebar "Quick Fixes": each fix shows a live count of affected tracks. Click → preview diff table
(old → new, per field, per track, checkbox each) → Apply (one `edit_log` batch, undoable).

## Fix interface (`cf-tags::fixes`)
```rust
pub trait Fix: Send + Sync {
    fn id(&self) -> &'static str;           // "remove_original_mix"
    fn fields(&self) -> &[Field];           // fields read/written
    fn apply(&self, t: &TrackTags, cfg: &serde_json::Value) -> Option<Vec<FieldChange>>; // None = no change
}
```
Pure functions, run with rayon over the scope (library / playlist / selection / incoming).

## Built-in fixes (P0 unless noted)
| id | Does | Example |
|---|---|---|
| `trim_whitespace` | Trim, collapse double spaces, all text fields | `" A  B "`→`"A B"` |
| `remove_original_mix` | Drop "(Original Mix)", "(Original)", "- Original Mix" | |
| `extract_feat_from_title` | "Song (feat. X)" → title "Song", artist "A feat. X" (style configurable: `feat.`/`ft.`/`&`) | |
| `normalize_feat` | ft / ft. / featuring / Feat → chosen style | |
| `extract_remixer` | "Song (Y Remix)" → remixer = Y (keep in title by setting) | |
| `artist_title_from_filename` | Empty tags filled from "Artist - Title.mp3" | |
| `split_artist_in_title` | Title "Artist - Song" & artist empty → split | |
| `swap_artist_title` | Detect swapped (artist looks like title via library stats) — suggestion only | P1 |
| `remove_track_number_prefix` | "01 - Song" / "01. Song" in title | |
| `remove_urls_junk` | "www.xyz.com", "[FREE DL]", "(Clean)", promo-pool tags, emojis (configurable list) | |
| `fix_casing` | Title Case with exceptions (feat., vs., DJ, MC, UK, acronyms, Roman numerals); ALL CAPS → title case | |
| `fix_encoding` | Mojibake repair (`Ã©`→`é`), Latin-1 misdecoded ID3v1 | |
| `remove_brackets_empty` | "Song ()" / "[]" | |
| `unify_brackets` | `[Remix]` → `(Remix)` | |
| `genre_normalize` | Map variants via user table (`Tech-House`, `Tech House`, `techhouse` → `Tech House`) | |
| `genre_split_multi` | "House; Deep House" → primary + custom tags | P1 |
| `extract_mix` | "Song (Extended Mix)" / "- Dub Mix" / "(Club Edit)" / "(VIP)" → title "Song", Mix field = the phrase (only when Mix is empty) | |
| `key_notation` | Not a fix: see note below | |
| `bpm_round` | BPM within ±0.02 of a whole number → that number (127.98 → 128) | |
| `bpm_halve_double` | Fix out-of-range (e.g. 64→128) | |
| `year_from_date` | Empty/0 year ← year of the release date (`2019-05-03`, `2019`); invalid years are `year_invalid` | |
| `fill_album_artist` | From artist when empty | |
| `comment_cleanup` | Remove rip/encoder junk ("Visit…", "Downloaded from…", "Purchased at") | |
| `remove_dup_artists` | "A, A & B" → "A & B" | |
| `missing_art` | List tracks w/o art → action "Find art" | P1 |
| `missing_files` | List missing → Relocate | |
| `not_analyzed` | List → Analyze | |
| `zero_cues` | Tracks without cues → Generate cues | |

> NOTE (gate): `extract_mix` precedence. `remove_original_mix` owns "Original Mix" (extract_mix never matches a phrase containing "original"). `extract_remixer` owns "(X Remix/Rmx/Rework/Bootleg/Flip)" and person-named edits/dubs ("(Joe Dub)"); `extract_mix` only matches a trailing bracket or " - " phrase made entirely of descriptor words (extended, club, radio, dub, instrumental, acapella, vocal, short, long, clean, dirty, intro, main, album, dj, tool, mashup) ending in mix/edit/version/vip/dub, so "(Club Edit)" is a mix and `extract_remixer` skips it. The title must keep some text.
> NOTE (gate): `bpm_round` tolerance is ±0.02 (compared in hundredths) so true fractional BPMs such as 123.45 are never rounded; it only cleans analyzer noise like 127.98/128.02.
> NOTE (gate): `key_notation` is not needed. Every key edit and import is parsed into Camelot + Open Key + musical (`cf_core::key::parse_key`) and an unparseable key is rejected, so a track never holds unparsed key text; the display notation is a setting (SYS-11), not stored data.
> NOTE (gate): `missing_files`, `not_analyzed`, `zero_cues` and `missing_art` are list-only entries, not smart fixes: they live on the Library health page (LIB-15, "fix now" / "suggestions") and the Quick Fixes counts, each with its own action (Relocate, Analyze, Generate cues, Find art). `swap_artist_title` and `genre_split_multi` are P1.

## Recipes (FIX-03/04)
JSON: `{ name, steps: [{fix_id, cfg}], custom_rules: [{field, regex, replace, flags}] }`.
Run as one batch. Export/import `.cfrecipe` files. Assign a recipe to a watch folder → auto-applies to Incoming (still undoable; no file writes unless "write tags" enabled).

## Writing to files
Fixes change DB only. "Write tags to files" (TAG-07) is a separate explicit action/job with SAFE-03 guard.

## FIX-05/06 Genre & artist cleanup
- Sidebar **Tools → Genres / Artists** (and the palette). Left: suggested merges — values whose fold key
  (lowercase, no accents/punctuation, `&` = "and") matches, or differs by one typo (6+ chars) / two (12+),
  swapped letters counting as one. Each: **Merge** into the most-used value, or **Keep apart** (locks them).
- Right: every distinct value with its track count (virtualized, filter box). On a selection: **Rename/Merge…**
  (one undoable action; backed up first above 1,000 tracks), **Remove from tracks**, **Copy to custom tags…**
  (category "Genre"/"Artist" by default, created if missing; adding tags is undoable, the tags themselves stay),
  **Lock/Unlock**. Locked values are never suggested as a member and can't be renamed or removed.
- Artists: "Also change Remixer, Composer and Album Artist" (on by default) applies the rename to those fields too.
> NOTE: values match as whole field text ("A & B" is its own value); splitting multi-artist strings comes
> with LIB-17's Producer/Lyricist fields. Lexicon's "group under main genres" is covered by merging (or by
> copying the sub-genres to custom tags first, then merging) — no separate genre hierarchy is stored.
> Locks live in `setting.cleanup_locks` (`{column: [values]}`).
