# Zero-warning build policy

**A build with any warning is a failed build** — locally (`/next` step 4) and in CI.

## Rust — root `Cargo.toml`
```toml
[workspace.package]
edition = "2024"
rust-version = "1.85"          # bump deliberately; pinned in rust-toolchain.toml

[workspace.lints.rust]
unsafe_code = "forbid"
unused_must_use = "deny"
unreachable_pub = "warn"
missing_debug_implementations = "warn"

[workspace.lints.clippy]
all = { level = "warn", priority = -1 }
pedantic = { level = "warn", priority = -1 }
# pedantic noise we accept:
module_name_repetitions = "allow"
must_use_candidate = "allow"
missing_errors_doc = "allow"
missing_panics_doc = "allow"
cast_precision_loss = "allow"   # DSP math
# hard bans:
unwrap_used = "deny"
expect_used = "warn"
panic = "deny"
dbg_macro = "deny"
todo = "deny"
print_stdout = "deny"           # use tracing
```
Each crate: `[lints] workspace = true`. Tests may `#[allow(clippy::unwrap_used)]`.
`rust-toolchain.toml` pins stable + `clippy`, `rustfmt`. `rustfmt.toml`: `max_width = 100`, `imports_granularity = "Crate"`.

Check command (what "clean" means):
```bash
cargo fmt --all --check && RUSTFLAGS="-D warnings" cargo clippy --workspace --all-targets --locked -- -D warnings
```

## TypeScript — `tsconfig.json`
`strict`, `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes`, `noImplicitOverride`, `noFallthroughCasesInSwitch`,
`verbatimModuleSyntax`, `isolatedModules`, `moduleResolution: "bundler"`, `target: "ES2022"`, `skipLibCheck: true` (only for node_modules).

## Lint/format — Biome 2 (one fast tool for lint + format + import sort)
`biome.json`: recommended + `a11y` all on, `suspicious.noExplicitAny: error`, `security.noDangerouslySetInnerHtml: error`, `correctness.useExhaustiveDependencies: error`.
```bash
pnpm typecheck   # tsc --noEmit
pnpm lint        # biome ci --error-on-warnings .
```
Vite build must print no warnings (chunk size limit raised deliberately in config, not ignored).

## Dependencies
- `cargo deny check` (advisories, bans duplicates where feasible, licenses per ADR-0003, sources = crates.io only).
- `pnpm audit --prod --audit-level=moderate`.
- New dependency = justify in commit body (why, size, maintenance, license). Prefer std / existing deps.

## CI (GitHub Actions) — every PR
matrix {macos-15, windows-2022, ubuntu-24.04} (macos-14 runners are retired): fmt check → clippy -D warnings → `cargo deny` → typecheck → biome ci → `tauri build --debug` (catches platform-specific warnings).
