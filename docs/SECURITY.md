# Security by design

## 1. Threat model (STRIDE-lite)
| Asset | Threat | Entry point | Control |
|---|---|---|---|
| User's audio files & DJ libraries | Corruption / loss | Our own bugs, sync, fixes | SAFE-01..04 (backup → diff → atomic apply → verify → rollback), undo logs |
| App process | RCE / memory corruption | **Malicious audio file / tags / art / DJ DB / XML / NML** (downloaded music is untrusted input) | Rust only, `#![forbid(unsafe_code)]` in every crate we own; size limits; fuzzing; parse in worker with timeout |
| Webview | XSS → IPC abuse | Tag text rendered in UI (titles can contain HTML/JS), online lookup responses | React escaping only (no `dangerouslySetInnerHTML`), strict CSP, Tauri capabilities least privilege, isolation pattern |
| Filesystem | Path traversal / writes outside library | Paths from DJ DBs, playlists, rename templates | All FS ops through `cf-scan::fs_guard`: canonicalize, must be under a user-approved root, reject `..`, NUL, reserved Windows names |
| Local API (SYS-03) | Drive-by from browser (CSRF, DNS rebinding) | `127.0.0.1:<port>` | Off by default; bearer token (256-bit, OS keychain); strict `Host` header allowlist; no CORS; JSON only |
| Secrets (Discogs/Spotify tokens) | Leakage | Settings, logs, backups | OS keychain via `keyring` crate; never in SQLite, logs or crash reports |
| Updates | Malicious update | Updater | Tauri updater signature (minisign) mandatory + HTTPS; pinned public key in binary |
| Supply chain | Malicious dependency | Cargo / npm | Lockfiles committed, `cargo deny` (advisories, licenses, sources, bans), `cargo audit`, `pnpm audit --prod`, Renovate with 3-day minimum release age, no install scripts (`pnpm` `onlyBuiltDependencies` allowlist) |
| Privacy | Library data exfiltration | Online lookups, telemetry | No telemetry by default; online lookups send only artist/title/duration; opt-in crash reports with paths redacted |

## 2. Tauri hardening (enforced in `src-tauri/tauri.conf.json` + `capabilities/`)
- **No** `shell`, generic `fs`, `http` or `opener`-everything plugins exposed to JS. Every native action is one of our typed commands with validated input.
- Capabilities: one file per window (`main.json`, `player.json`), never `"windows": ["*"]`, list only our command permissions,
  auto-generated as `allow-<command>` from the `COMMANDS` list in `src-tauri/build.rs` (`AppManifest::commands`). Unlisted commands are rejected at runtime.
- Events: when a command/event needs `listen`, grant only `core:event:allow-listen` / `allow-unlisten` — never `core:default`.
- CI actions pinned by commit SHA (Renovate bumps them, 3-day minimum release age); `persist-credentials: false`.
- CSP (production): `default-src 'self'; img-src 'self' cfart: data:; media-src 'none'; connect-src ipc: http://ipc.localhost; script-src 'self'; style-src 'self'; style-src-attr 'unsafe-inline'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'`. Never `null`. `devCsp` = production CSP + Vite dev needs only: `ws://localhost:1420` (HMR) and
  `'unsafe-inline'` in `style-src` (Vite injects CSS as `<style>` in dev). **Dev-only — never copy into `csp`.**
  `style-src-attr 'unsafe-inline'` is required because virtualization positions rows with inline `style` attributes (found in T000); it does not allow `<style>` elements or inline scripts. Never add `'unsafe-inline'` to `style-src`/`script-src`.
- `app.security.pattern = "isolation"` — `isolation/index.html` (inline script; external files don't load in the iframe on
  Windows). Its hook is a second gate after the ACL: it only passes snake_case command names, `plugin:event|listen|unlisten` and
  `plugin:__TAURI_CHANNEL__|fetch`. A blocked call **hangs** (never reaches Rust) instead of rejecting — so every command
  name must be snake_case (also the IPC naming convention in CLAUDE.md). Verified with a negative test in E02.
- `freezePrototype: true`. `withGlobalTauri: false`. No remote URLs loaded in any webview; external links open in system browser via our `open_url` command with `https:` allowlist.
- Album art served through custom protocol `cfart://localhost/<sha256>.<jpg|png|webp>` (`http://cfart.localhost/…` on Windows),
  implemented in `src-tauri/src/art_protocol.rs`: strict name pattern, reads only `<app cache>/art/`, 20 MiB cap, `nosniff`.
  `http://cfart.localhost` is allowed only in `tauri.windows.conf.json` (on WebKit it would be a real loopback origin).
  No `file://`, no asset protocol over the whole disk.
- File operations take `cf_scan::GuardedPath`, constructible only through `PathPolicy::check`/`check_new`
  (`crates/cf-scan/src/fs_guard.rs`). Order: lexical rules → **lexical containment in a root before any filesystem
  call** (a hostile UNC/automount path must never be opened: `canonicalize` on `\\host\share` sends NTLM
  credentials) → canonical containment (symlink escapes). Everything outside the roots is `OutsideRoots`, so errors
  don't reveal what exists elsewhere. `check_new` refuses an existing target (file or symlink). Whole drives can't
  be approved as roots; `GuardedPath::is_root()` must be refused by delete/move.
> NOTE (E10): files the user picks in the native dialog (DJ-app import sources and export targets) are an explicit exception to the fs_guard roots: the path comes from the OS dialog opened by Rust (user intent), is checked as a regular file (no symlink) under the size cap, and exports apply via a unique temp file + `sync_all` + rename.
- Remaining TOCTOU gap (by design, a checked path is not a handle): writers open with `create_new(true)` (`O_EXCL`,
  never follows a final symlink) and destructive ops re-check right before acting.
- Secrets: `cf_online::secrets` — closed `SecretKey` enum, `Secret` redacts itself in Debug/Display, printable-ASCII only,
  constant-time `verify`, no `PartialEq`; keyring errors are reduced to data-less `StoreFailure` (keyring's `BadEncoding`
  carries raw secret bytes). OS keychain via `keyring` 4.

## 3. Parser safety rules (cf-tags, cf-formats, cf-audio)
- Max sizes: tag frame 16 MiB, embedded art 20 MiB, XML/NML 512 MiB, any decompressed blob 64 MiB (zip-bomb guard), recursion depth 64.
- XML: `quick-xml` (no DTD/entity expansion → no XXE/billion-laughs). Reject DOCTYPE.
- SQLite targets (Engine, Mixxx, rekordbox): open read-only for import (`?mode=ro&immutable=1` on a copy), never `ATTACH` user paths in our DB.
> NOTE (E10): an Apple plist DOCTYPE is accepted (every Library.xml has one), but an internal subset (`[`) or `<!ENTITY` is rejected and no external DTD is ever fetched.
- Decoders run in rayon tasks with a per-file time budget (30 s) and `catch_unwind`; a bad file marks the track `analysis_error`, never crashes the app.
- Release gate: `cargo fuzz` targets for Serato TLV, Markers2, NML, rekordbox XML, Engine blobs, ANLZ — 10 min each, zero crashes.

## 4. Code rules
- `#![forbid(unsafe_code)]` at the top of every crate's `lib.rs` (exception requires an ADR).
- SQL only with bound parameters; smartlist compiler builds SQL from an enum whitelist of fields/ops.
- No `std::process::Command` except: the custom ffmpeg sidecar (FILE-03, P2) with an argument array (never a shell string), and "Reveal in Finder/Explorer" via `tauri-plugin-opener` `reveal_item_in_dir`.
- Errors shown to users never include raw OS error strings with full paths in logs sent out.

## 5. Platform
Code signing: Apple Developer ID + notarization + hardened runtime (no JIT/unsigned memory entitlements); Windows Authenticode (EV or Azure Trusted Signing). macOS App Sandbox: off (needs arbitrary music folders + DJ app DBs); compensate with fs_guard roots and security-scoped bookmarks later if we ship on the Mac App Store.

## 6. Reporting
`SECURITY.md` at repo root (to add before first public release) with private disclosure address.
