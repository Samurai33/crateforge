# Find Duplicates (DD-01..07)

Lexicon's Utility → Find Duplicates, with dupeGuru's matching algorithms. Key Lexicon behavior:
**removing a duplicate must not break playlists** — the keeper inherits everything.

Recommended flow in UI: hint "Run Smart Fixes first" (clean titles match better).

## 1. Scan types
| Type | How | Default threshold |
|---|---|---|
| `exact` | Group by `file_size` → drop singletons → compare `hash_partial` → confirm with full `file_hash` | n/a |
| `audio` | Chromaprint fingerprint similarity (see §4) — catches same song, different encode/format | 85 |
| `tags` | Fielded worded match over selected tags (default: artist, title, remixer) | 90 |
| `filename` | Worded match on filename without extension | 80 |
| `filename_fields` | Split filename by ` - `; compare field i with field i; score = min | 80 |
| `fields_no_order` | Each field matched to best unused field of other; score = min of best | 80 |

Options (persisted in `setting` key `dupes.options`):
`threshold: 1..100`, `word_weighting: bool`, `match_similar_words: bool`, `tags_to_scan: Field[]`,
`can_mix_formats: bool (default true)`, `ignore_same_inode: bool (default true)`,
`min_duration_ms`, `duration_tolerance_ms (default 3000, for tags/audio)`, `scope: library | playlist ids | folders`,
`reference_folders: string[]`, `excluded_folders: string[]`, `exclude_regex: string[]`.

## 2. Word matching (exact dupeGuru semantics — reimplement, do not copy)
**Tokenize**: lowercase → NFKD + strip diacritics → remove punctuation (`'` removed, others `-_.,()[]{}&/` → space) → split on whitespace.
Example: `"This guy's song(remix)"` → `[this, guys, song, remix]`.

**Score(a, b)** (multiset):
- `total = len(a) + len(b)`; `matched = 2 * |a ∩ b|` (each common word counts 2)
- `score = round(matched * 100 / total)`
- Example: `a b c d` vs `c d e` → 4/7 = 57.
- **Word weighting**: each word's weight = its char length (total = sum of chars of both; matched = 2 × chars of common words). `ab cde fghi` vs `ab cde fghij` → 10/19 = 53.
- **Similar words**: before scoring, a word in `a` matches a word in `b` if similarity ratio ≥ 0.8 (Ratcliff/Obershelp like difflib; use `strsim::normalized_levenshtein` ≥ 0.8 as our approximation). `The White Stripes` vs `The White Stripe` → 100. Warn in UI: slower + false positives.

**Fields**: `filename_fields` → fields split by `-`; score = min over fields i of Score(fa[i], fb[i]); different field counts → 0.
Dolly Parton vs Whitney Houston "- I Will Always Love You" → min(0,100)=0 (naive would be 71).
**No order**: for each field in a, best Score vs any *unused* field of b, then mark used; final = min.
**Tags** scan is always fielded: each selected tag is a field.

**Candidate generation (perf — critical for 100k)**: never all-pairs. Build inverted index word → track ids.
For each track, candidates = tracks sharing ≥1 word (for fielded: sharing ≥1 word in field 0). Skip words
with df > 2% of corpus (stopwords like "remix", "original", "mix", "feat") for candidate gen only. Parallel
with rayon over tracks; emit pairs (i<j) with score ≥ threshold; then union-find into groups.
Group consistency: dupeGuru-style — a group only keeps members that match the group's reference (not transitive chains).
Also require `|dur_a - dur_b| <= duration_tolerance_ms` for tags/filename types (Lexicon-specific improvement: avoids radio edit vs extended mix). Expose as option.

## 3. Exact content
- `hash_partial` = xxh3-128 over 3 samples of 1 MiB: offset 0, middle, end. Files < 3 MiB → full hash.
- Hash cache: stored in `track` row with (size, mtime); invalidate when either changes.
- Optional "audio-only exact": hash decoded-free audio frames ignoring tags (MP3: skip ID3v2/APE/ID3v1 headers; FLAC: skip metadata blocks) so a retagged copy still matches. P1.

## 4. Audio content (fingerprint)
- Chromaprint fingerprint of first 120 s (computed in analysis job; compute lazily if missing).
- Compare: align with offset search ±10 s, similarity = 1 − (popcount(xor) / (32·n)) over overlapping u32 frames; score = max over offsets ×100.
- Candidate gen: index of first-12-bit codes of each u32 frame (LSH buckets); candidates share ≥ 3 buckets. Then full compare.

## 5. Results & keeper ("reference") selection
Group = 1 keeper + N dupes. Default keeper by ordered criteria (user-editable, drag-to-reorder, like dupeGuru reprioritize):
1. In reference folder (always wins)
2. Format quality: lossless (FLAC/WAV/AIFF/ALAC) > 320 MP3/AAC 256 > lower
3. Bitrate highest · 4. Sample rate highest · 5. Duration longest
6. Has more cues · 7. Has beatgrid · 8. In more playlists · 9. Higher play count
10. Date added oldest · 11. Path: not containing "copy|(1)|duplicate" · 12. Folder X preferred
Each criterion = (category, argument); ties fall to next; final tie = previous order.

## 6. Merge action (DD-04) — the Lexicon differentiator
For each group, for each dupe → keeper, in one DB transaction + edit_log batch:
- Replace dupe in every `playlist_track` with keeper (keep position; if keeper already in that playlist, drop dupe row).
- Cues: if keeper has none, copy dupe's; else union by slot when keeper slot empty (option).
- Tags/custom tags: union custom tags; fill keeper empty fields from dupe (option per field).
- Rating/color/play_count: max / keeper / sum. History entries re-pointed.
- `app_link`: re-point so next sync updates the DJ app instead of losing the track.
- File: send dupe to OS trash (`trash` crate) | move to folder | keep file but remove from library | replace with hardlink/symlink.
- Log in `file_ops_log` for undo (restore from trash where OS allows; else from our move folder).

## 7. Review UI
- Table grouped: keeper row (bold, checkbox disabled) + indented dupes, each with match %.
- Toggles: **Dupes only** (flat list, sortable), **Delta values** (numeric cols show diff vs keeper; text cols orange if different).
- Columns: match %, filename, folder, format, bitrate, sample rate, duration, size, BPM, key, cues count, playlists count, date added, title/artist/album/genre/year/comment.
- Actions: mark all/none/invert, Make keeper, Remove from results, Add to ignore list (pair), Reveal in Finder/Explorer, A/B preview (play both, switch with Tab), Merge marked, Export CSV.
- Filter box over whole path (simple with `*` wildcard, or regex), case-insensitive; groups shown if ≥1 dupe matches; non-matching dupes are locked.
- Progress: phase (indexing/hashing/comparing/grouping) + counts; cancellable.

> NOTE (E09 storage): the ignore list (DD-05) is stored as ordered **track-id pairs** (`dupe_ignore_pair`, migration 0005),
> not path hashes: it survives Relocate and goes away with either track. The V1 `dupe_ignore` table stays unused.
> NOTE (E09 storage): a merge archives the losers (`track.date_archived`, LIB-16/DD-08); their files are not touched. Trash /
> move / hardlink of files (§6 "File") waits for FILE-04 so the merge stays fully undoable. Archived tracks are hidden from the
> library, search (`is:archived` shows them), counts, smartlists and are skipped by scans.
> NOTE (E09 storage): the hash cache is cleared on re-import when size or mtime changed (`upsert_tracks`); `set_hashes` is a
> cache write (no history). Cue copy is all-or-nothing from the first duplicate that has cues, only onto a keeper with none
> (per-slot union is deferred). App links move only for apps where the keeper has no link; play history entries are re-pointed.
> NOTE (E09 UI): Export CSV is "Copy as CSV" to the clipboard (no safe save-path command yet; RFC 4180,
> formula-prefixed cells escaped). A/B: "Play A/B" / B key switches keeper and dupe at the same position.
> Not in this epic: audio fingerprint scan (DD-01 audio, E17) and the Rekordbox "remove these" list
> (DD-09, moved to E10 with the XML export). 100k synthetic tracks: fuzzy scans 0.2-0.35 s, exact (cached) 0.6 s. While a path filter is active, non-matching dupes are hidden rather than shown locked.
> "Make keeper" is client-side until the next results refresh.
