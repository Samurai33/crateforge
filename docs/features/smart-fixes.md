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
| `key_notation` | Convert key field to chosen notation; parse any input (`Am`, `8A`, `1m`, `A min`) | |
| `bpm_round` / `bpm_halve_double` | Round to int; fix out-of-range (e.g. 64→128) based on configured range | |
| `year_from_date` | Release date → year; year 0/invalid → empty | |
| `fill_album_artist` | From artist when empty | |
| `comment_cleanup` | Remove rip/encoder junk ("Visit…", "Downloaded from…", "Purchased at") | |
| `remove_dup_artists` | "A, A & B" → "A & B" | |
| `missing_art` | List tracks w/o art → action "Find art" | P1 |
| `missing_files` | List missing → Relocate | |
| `not_analyzed` | List → Analyze | |
| `zero_cues` | Tracks without cues → Generate cues | |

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
