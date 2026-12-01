# Playlists & Smartlists (PL-*)

## PL-01 Playlists
- Tree: folders, playlists, smartlists. Drag tracks from table → playlist; drag to reorder rows (manual order mode) or folders.
- Same track twice in playlist: allowed, shows warning icon; "Remove duplicates in playlist" action.
- Context: rename, duplicate, delete (to "Recently deleted" for 30 days), export (M3U8 / CSV / TXT / Rekordbox XML subset), merge into…, show in DJ apps sync scope.

## PL-02/06 Smartlist rules
```jsonc
{ "match": "all" | "any",
  "rules": [
    { "field": "bpm", "op": "between", "value": [120, 128] },
    { "field": "key", "op": "compatible_with", "value": "8A" },        // Camelot ±1 & relative
    { "field": "tag", "op": "has_any", "value": ["Vocal", "Peak"] },
    { "field": "playlist", "op": "in", "value": [42] },                // PL-06: reference other list/smartlist
    { "field": "playlist", "op": "not_in", "value": [43] },
    { "field": "history.last_played", "op": "older_than_days", "value": 30 },
    { "field": "file_missing", "op": "is", "value": true },
    { "group": { "match": "any", "rules": [ /* nested */ ] } }
  ],
  "limit": { "count": 50, "by": "rating", "dir": "desc" },              // PL-06
  "sort":  [{ "field": "bpm", "dir": "asc" }] }
```
- Ops by type: text (`is, is_not, contains, not_contains, starts, ends, regex, empty`), number/date (`=, !=, <, <=, >, >=, between, in_last_days`), enum/tag (`has_any, has_all, has_none`), bool.
- Compile to SQL in `cf-db::smart` (parameterized; never string-concat user values). Cycle detection for playlist refs (error in editor).
- Live update: re-evaluate on `library://changed`, debounce 300 ms.

## PL-08 Starter smartlists & rule chips
- "New smartlist" offers templates besides an empty one: *Best of a genre tag* (custom tag + rating 5),
  *Mixes with a key* (harmonically compatible), *Recently added* (last 30 days), *Most played* (top 50 by plays).
- Each smartlist in the sidebar shows its rules as short chips (e.g. `BPM 120–128` `+` `Key ≈ 8A`); the chips
  are text, not color alone.

## PL-03 Smartlist Generator
Wizard: pick dimension A (e.g. genre values present in library) × optional B (BPM buckets, energy, key, custom tag category) → preview list of N smartlists → create in a folder. Re-run updates existing ones.

## PL-04 Tools
Merge (union, dedupe), Intersect, Difference, Split by (genre/BPM range/N tracks), Shuffle, Sort by field permanently, Print/Export.

## PL-05/07 (P2)
Harmonic sort: greedy path minimizing key distance (Camelot wheel) + BPM delta + energy curve preference (warm-up/peak/cool-down shape). Suggest next: score candidates (key compatible, BPM ±6 %, energy ±1, shared tags, not recently played).

## Decisions made while building E07
> NOTE (E07): rules are stored as `{ match, rules: [{ kind: "rule", field, op, values[] } | { kind: "group", match, rules }], limit }` — values are text and parsed per field in Rust. Tag and list rules store **ids**, not names, so renames don't break smartlists.
> NOTE (E07): a smartlist with no rules is empty (matches Lexicon); an empty nested group matches everything.
> NOTE (E07): `matches` (regex) is case-insensitive, linear-time (`regex` crate), pattern ≤ 500 chars; there is no `/…/i` flag syntax.
> NOTE (E07): "Save search as smartlist" stores one `search` rule with the query text (same parser as the search box) instead of converting each filter to a rule — nothing is lost; inside a list it adds `in <that list>`.
> NOTE (E07): a folder shows the tracks of the playlists inside it (not smartlists); a smartlist can reference playlists, folders and other smartlists; cycles are refused when saving.
> NOTE (E07): smartlists are evaluated live in SQL on every query (no 30 s cache).
> NOTE (E07): reorder in a playlist only in manual order (no sort, no search): Alt+↑/↓ or the Move buttons. Dragging rows inside the grid to reorder is not built yet; dragging rows onto a playlist in the tree is.
> NOTE (E07): native right-click context menus, the selection-count badges and the recency filter on the tree, and favorite playlists are deferred (see `docs/research/lexicon-screens.md`).
> NOTE (E07): `dragDropEnabled: false` on the main window — with Tauri's native file-drop handler on, Windows' WebView2 never delivers HTML5 drag events, so in-app drags (rows → playlists, tree reorder) wouldn't work there. Dropping files from Finder/Explorer (LIB-01) must then use HTML5 drop events; revisit when that ships (it needs real paths, which HTML5 drops don't give).
> NOTE (E07): keyboard reorder of lists = "Move up / Move down" in each list's menu, plus React Aria's keyboard drag through each row's drag handle; entries in a playlist = Alt+↑/↓ or the header buttons. Delete/Alt+arrows are grid-scoped keys, not yet in the shortcut editor registry (SYS-05).
