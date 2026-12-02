import type { ReactNode } from 'react';

/** Stable empty list: "no terms" costs nothing and keeps memoized cells stable. */
export const NO_TERMS: readonly string[] = [];

/** `field:value`, `rating>=4`, `is:missing` … — structured terms, never highlighted. */
const FIELD_TERM = /^[A-Za-z_]+(?::|>=|<=|>|<|=)/;

/** Lowercase, NFD, combining marks removed: the form terms and text are compared in. */
function fold(s: string): string {
  return s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
}

/**
 * Free-text terms of a search string, mirroring the query syntax (LIB-13): whitespace separates
 * terms, `"quoted phrases"` are one term, `-term` negates (not highlighted) and `field:value`
 * terms are skipped. Returned folded (case and diacritics removed), longest first, deduplicated.
 */
export function freeTextTerms(search: string): readonly string[] {
  if (search.trim() === '') {
    return NO_TERMS;
  }
  const out = new Set<string>();
  const re = /(-?)(?:"([^"]*)"?|(\S+))/g;
  for (let m = re.exec(search); m !== null; m = re.exec(search)) {
    const negated = m[1] === '-';
    const phrase = m[2];
    const word = m[3];
    if (negated) {
      continue;
    }
    if (phrase !== undefined) {
      const folded = fold(phrase.trim());
      if (folded !== '') {
        out.add(folded);
      }
    } else if (word !== undefined && !FIELD_TERM.test(word)) {
      const folded = fold(word);
      if (folded !== '') {
        out.add(folded);
      }
    }
  }
  return out.size === 0 ? NO_TERMS : [...out].sort((a, b) => b.length - a.length);
}

/**
 * `text` with every occurrence of the terms wrapped in `<mark>` (styled by tokens, underlined).
 * Matching ignores case and diacritics, but the original characters are what gets marked.
 */
export function highlight(text: string | null | undefined, terms: readonly string[]): ReactNode {
  if (!text || terms.length === 0) {
    return text;
  }
  // Folded text plus, for each folded UTF-16 unit, the original character it came from.
  let folded = '';
  const origin: number[] = [];
  const ends: number[] = [];
  let pos = 0;
  for (const ch of text) {
    const f = fold(ch);
    for (let i = 0; i < f.length; i++) {
      origin.push(pos);
      ends.push(pos + ch.length);
    }
    folded += f;
    pos += ch.length;
  }
  const ranges: [number, number][] = [];
  for (const term of terms) {
    for (let at = folded.indexOf(term); at !== -1; at = folded.indexOf(term, at + term.length)) {
      const start = origin[at];
      const end = ends[at + term.length - 1];
      if (start !== undefined && end !== undefined) {
        ranges.push([start, end]);
      }
    }
  }
  if (ranges.length === 0) {
    return text;
  }
  ranges.sort((a, b) => a[0] - b[0]);
  const parts: ReactNode[] = [];
  let cursor = 0;
  for (const [start, end] of ranges) {
    if (end <= cursor) {
      continue;
    }
    const from = Math.max(start, cursor);
    if (from > cursor) {
      parts.push(text.slice(cursor, from));
    }
    parts.push(
      <mark
        key={from}
        className="rounded-sm bg-match text-match-fg underline decoration-1 underline-offset-2"
      >
        {text.slice(from, end)}
      </mark>,
    );
    cursor = end;
  }
  if (cursor < text.length) {
    parts.push(text.slice(cursor));
  }
  return parts;
}
