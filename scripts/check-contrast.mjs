#!/usr/bin/env node
/**
 * `pnpm check:contrast` (UX.md §2, WCAG 2.2 AA): resolves the colour tokens in
 * src/styles/tokens.css for every theme and checks the pairs the components actually draw.
 *
 * Themes: dark (the default `:root` block), light (`:root[data-theme="light"]`, which must match the
 * `prefers-color-scheme: light` block), and both of them under `prefers-contrast: more` (the
 * `@media (prefers-contrast: more)` block overrides tokens with `var()` references to the theme's text).
 *
 * Pair list (derived from the Tailwind utilities used in src/: text-*, bg-*, border-*, outline-*):
 *   text, 4.5:1 (1.4.3)   fg, fg-muted, danger, accent  on bg, surface, surface-raised
 *                         selection-fg on selection, fg-muted on selection (muted text in a selected row),
 *                         accent-contrast on accent (buttons, badges), match-fg on match (<mark>)
 *   UI,   3:1   (1.4.11)  border-strong (control boundaries), danger (error borders), focus (the ring)
 *                         on bg, surface, surface-raised; focus on selection (ring around a selected row);
 *                         accent (primary button fill) against surface and bg
 *
 * `--cf-border` is decorative (dividers, never the only boundary of a control) and `--cf-scrim` is a
 * translucent overlay, so neither is checked. Track label colours are data and always shown with
 * their name (WCAG 1.4.1). Out-of-gamut oklch values are clamped to sRGB, which can differ from a
 * browser's gamut mapping by a hair: the e2e axe run is the cross-check.
 *
 * Exit code 1 when any pair fails.
 */
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const css = readFileSync(join(root, 'src/styles/tokens.css'), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');

/** Body of the first rule whose selector list matches `selector` exactly, optionally inside `@media (query)`. */
function ruleBody(selector, media) {
  const scope = media ? mediaBody(media) : css;
  const at = scope.indexOf(`${selector} {`);
  if (at < 0) {
    throw new Error(`tokens.css: no rule "${selector}"${media ? ` in @media ${media}` : ''}`);
  }
  return scope.slice(scope.indexOf('{', at) + 1, matchingBrace(scope, scope.indexOf('{', at)));
}

function matchingBrace(text, open) {
  let depth = 0;
  for (let i = open; i < text.length; i += 1) {
    if (text[i] === '{') {
      depth += 1;
    } else if (text[i] === '}') {
      depth -= 1;
      if (depth === 0) {
        return i;
      }
    }
  }
  throw new Error('tokens.css: unbalanced braces');
}

function mediaBody(query) {
  const at = css.indexOf(`@media (${query})`);
  if (at < 0) {
    throw new Error(`tokens.css: no @media (${query})`);
  }
  const open = css.indexOf('{', at);
  return css.slice(open + 1, matchingBrace(css, open));
}

function declarations(body) {
  const out = {};
  for (const m of body.matchAll(/(--cf-[\w-]+)\s*:\s*([^;]+);/g)) {
    out[m[1]] = m[2].trim();
  }
  return out;
}

// ---- colour maths -------------------------------------------------------------------------
function oklchToRgb(l, c, hDeg) {
  const h = (hDeg * Math.PI) / 180;
  const a = c * Math.cos(h);
  const b = c * Math.sin(h);
  const l_ = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m_ = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s_ = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
    -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
    -0.0041960863 * l_ - 0.7034186147 * m_ + 1.707614701 * s_,
  ].map((v) => Math.min(1, Math.max(0, v))); // linear sRGB, clamped to the gamut
}

function hexToLinear(hex) {
  const n = Number.parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((v) => {
    const s = v / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
}

/** Linear-sRGB triple of a token value (`oklch(...)` or `#rrggbb`); alpha is ignored by callers. */
function parseColor(value) {
  const ok = /^oklch\(\s*([\d.]+)\s+([\d.]+)\s+([\d.]+)\s*(?:\/\s*[\d.]+)?\)$/.exec(value);
  if (ok) {
    return oklchToRgb(Number(ok[1]), Number(ok[2]), Number(ok[3]));
  }
  if (/^#[0-9a-f]{6}$/i.test(value)) {
    return hexToLinear(value);
  }
  throw new Error(`unsupported colour "${value}"`);
}

const luminance = ([r, g, b]) => 0.2126 * r + 0.7152 * g + 0.0722 * b;
function ratio(fg, bg) {
  const [hi, lo] = [luminance(fg), luminance(bg)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

// ---- themes -------------------------------------------------------------------------------
/** Every top-level `:root {` block (the label colours and the dark theme are separate blocks). */
function rootBlocks() {
  const out = {};
  for (const m of css.matchAll(/^:root {/gm)) {
    const open = css.indexOf('{', m.index);
    Object.assign(out, declarations(css.slice(open + 1, matchingBrace(css, open))));
  }
  return out;
}
const dark = rootBlocks();
const light = declarations(ruleBody(':root[data-theme="light"]'));
const lightMedia = declarations(ruleBody(':root:not([data-theme="dark"])', 'prefers-color-scheme: light'));
const contrastOverride = declarations(
  ruleBody(':root,\n  :root:not([data-theme="dark"])', 'prefers-contrast: more'),
);

let failed = false;
for (const key of new Set([...Object.keys(light), ...Object.keys(lightMedia)])) {
  if (light[key] !== lightMedia[key]) {
    console.error(
      `FAIL light theme: ${key} differs between [data-theme="light"] and the prefers-color-scheme block`,
    );
    failed = true;
  }
}

/** Resolves `var(--cf-x)` references against `tokens`. */
function resolve(tokens) {
  const out = {};
  const get = (name, depth = 0) => {
    const raw = tokens[name];
    if (raw === undefined || depth > 8) {
      throw new Error(`token ${name} is not defined`);
    }
    const ref = /^var\((--cf-[\w-]+)\)$/.exec(raw);
    return ref ? get(ref[1], depth + 1) : raw;
  };
  for (const name of Object.keys(tokens)) {
    out[name] = get(name);
  }
  return out;
}

const THEMES = [
  ['dark', { ...dark }],
  ['light', { ...dark, ...light }],
  ['dark + high contrast', { ...dark, ...contrastOverride }],
  ['light + high contrast', { ...dark, ...light, ...contrastOverride }],
].map(([name, tokens]) => [name, resolve(tokens)]);

const SURFACES = ['bg', 'surface', 'surface-raised'];
const PAIRS = [
  // [foreground, background, minimum ratio, what]
  ...SURFACES.flatMap((s) => [
    ['text', s, 4.5, 'body text'],
    ['text-muted', s, 4.5, 'secondary text'],
    ['danger', s, 4.5, 'error text'],
    ['accent', s, 4.5, 'accent text'],
    ['border-strong', s, 3, 'control boundary'],
    ['danger', s, 3, 'error border'],
    ['focus', s, 3, 'focus ring'],
  ]),
  ['selection-fg', 'selection', 4.5, 'selected row text'],
  ['text-muted', 'selection', 4.5, 'muted text in a selected row'],
  ['accent-contrast', 'accent', 4.5, 'button / badge text'],
  ['match-fg', 'match', 4.5, 'search match'],
  ['focus', 'selection', 3, 'focus ring on a selected row'],
  ['accent', 'surface', 3, 'primary button fill'],
  ['accent', 'bg', 3, 'primary button fill'],
];

const rows = [];
for (const [theme, tokens] of THEMES) {
  for (const [fg, bg, min, what] of PAIRS) {
    const r = ratio(parseColor(tokens[`--cf-${fg}`]), parseColor(tokens[`--cf-${bg}`]));
    const pass = r >= min;
    failed ||= !pass;
    rows.push({
      theme,
      pair: `${fg} on ${bg}`,
      what,
      min: `${min}:1`,
      ratio: `${r.toFixed(2)}:1`,
      result: pass ? 'ok' : 'FAIL',
    });
  }
}
console.table(rows);
const bad = rows.filter((r) => r.result === 'FAIL');
if (failed) {
  for (const r of bad) {
    console.error(`FAIL [${r.theme}] ${r.pair} (${r.what}): ${r.ratio}, needs ${r.min}`);
  }
  process.exit(1);
}
console.log(`contrast: ${rows.length} pairs across ${THEMES.length} themes pass`);
