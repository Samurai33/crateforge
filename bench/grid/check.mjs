// Reads the shell's stdout log, writes the report JSON next to it and fails when the ADR-0004 bar
// isn't met. Thresholds come from the environment (set at the top of grid-perf.yml).
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs';

const logPath = process.argv[2] ?? 'out.log';
const min = (name, fallback) => Number(process.env[name] ?? fallback);
const bar = {
  fps: min('MIN_FPS', 58),
  p95: min('MAX_P95_MS', 20),
  fling: min('MIN_FLING_FPS', 45),
};

const line = readFileSync(logPath, 'utf8')
  .split(/\r?\n/)
  .reverse()
  .find((l) => l.startsWith('BENCH_REPORT '));
const label = process.env.BENCH_LABEL ?? process.platform;
const summary = process.env.GITHUB_STEP_SUMMARY;
const out = (text) => {
  console.log(text);
  if (summary) {
    appendFileSync(summary, `${text}\n`);
  }
};

if (line === undefined) {
  out(`### Grid perf (${label})\n\nNo report: the benchmark shell exited without BENCH_REPORT.`);
  process.exit(1);
}
const report = JSON.parse(line.slice('BENCH_REPORT '.length));
writeFileSync(`${logPath}.json`, `${JSON.stringify(report, null, 2)}\n`);
if (report.error !== undefined) {
  out(`### Grid perf (${label})\n\nBenchmark failed: \`${report.error}\``);
  process.exit(1);
}

const checks = [
  ['steady scroll fps', report.fps, `>= ${bar.fps}`, report.fps >= bar.fps],
  ['steady scroll p95 frame (ms)', report.p95_ms, `<= ${bar.p95}`, report.p95_ms <= bar.p95],
  ['fling fps', report.fling_fps, `>= ${bar.fling}`, report.fling_fps >= bar.fling],
];
const rows = checks.map(([n, v, b, ok]) => `| ${n} | ${v} | ${b} | ${ok ? 'pass' : 'FAIL'} |`);
out(
  [
    `### Grid perf (${label})`,
    '',
    '| metric | value | bar | result |',
    '|---|---|---|---|',
    ...rows,
    '',
    `Info: DOM nodes max ${report.dom_nodes_max}; fling p95 ${report.fling_p95_ms} ms; keyboard PageDown run ${report.keyboard_fps} fps, p95 ${report.keyboard_p95_ms} ms; ${report.rows} rows; viewport ${report.viewport} @${report.dpr}x.`,
    '',
    '```json',
    JSON.stringify(report),
    '```',
  ].join('\n'),
);
// Report-only runners (BENCH_ENFORCE=0) still fail when the bench itself breaks (above).
const enforce = process.env.BENCH_ENFORCE !== '0';
if (!enforce && !checks.every((c) => c[3])) {
  out(`
Report only on ${label}: the bar is not enforced on this runner (ADR-0004).`);
}
process.exit(!enforce || checks.every((c) => c[3]) ? 0 : 1);
