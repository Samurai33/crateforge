# cf-bench

PERF-01 harness (docs/TESTING.md step 4, PRD section 5). Dev tool, never shipped.

```bash
# Generate a synthetic library (and optionally tiny WAV files for the import budget)
cargo run -p cf-bench --release -- gen 100000 [--dir <path>] [--files 50000]

# Measure the budgets (generates the library/files first when missing)
cargo run -p cf-bench --release -- run [--n 100000] [--files 50000] [--dir <path>] \
    [--json out.json] [--baseline baseline.json]
```

- Default `--dir` is `<temp>/cf-bench-data`; `--files` defaults to 5000 for `run`.
- Exit code: 0 all budgets pass, 1 a budget failed or a metric regressed more than 10 % against
  `--baseline` (a JSON written earlier with `--json`; differences under 0.5 units are noise), 2 error.
- Import budget is 60 s per 50k files, scaled linearly when fewer files are used. Use `--files 50000`
  at the release gate.
- Measured: library open + first page, search keystroke latency (p50/p95 over prefixes of typed
  words and query syntax, cold), exact dupe scan with cached hashes, fuzzy tag scan, process RSS
  with all rows held by a scan, folder import of tag-only WAV files.
- Not measured (printed as n/a): cold start to a usable table (UI), per-track analysis (Beta 2).
