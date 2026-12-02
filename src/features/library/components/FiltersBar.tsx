import { useQuery } from '@tanstack/react-query';
import { X, Zap } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../../app/store';
import { commands, type QueryTerm_Serialize as QueryTerm } from '../../../bindings';
import { searchRules } from '../../playlists/api';
import { useListUi } from '../../playlists/store';

const EXPLAIN_DEBOUNCE_MS = 150;

const chipBtn =
  'inline-flex min-h-6 max-w-full items-center gap-1 rounded-full border border-border-strong bg-surface px-2 outline-none data-[hovered]:bg-surface-raised data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus';
const textBtn =
  'inline-flex min-h-6 items-center gap-1 rounded-md px-2 text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus';

/** Removes one term's text from a search string and collapses the spaces (LIB-18). */
export function withoutTerm(search: string, raw: string): string {
  const at = search.indexOf(raw);
  if (at < 0) {
    return search;
  }
  return `${search.slice(0, at)} ${search.slice(at + raw.length)}`.replace(/\s+/g, ' ').trim();
}

/**
 * Active-filters bar (LIB-18): one removable chip per term the search parser understood (same
 * parser as the query itself), "Clear all" and "Save as smartlist" (PL-11).
 */
export function FiltersBar() {
  const { t } = useTranslation();
  const search = useUi((s) => s.search);
  const listId = useUi((s) => s.listId);
  const setSearch = useUi((s) => s.setSearch);
  const openListDialog = useListUi((s) => s.open);
  const [debounced, setDebounced] = useState(search);
  useEffect(() => {
    const timer = setTimeout(() => setDebounced(search), EXPLAIN_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [search]);
  const active = debounced.trim() !== '';
  const terms = useQuery({
    queryKey: ['library', 'explain', debounced],
    queryFn: () => commands.libraryQueryExplain(debounced),
    enabled: active,
  });
  // Chips describe `debounced`. While a new search is still debouncing, keep the last chips that
  // are still in the text (no flicker, no focus loss); a fresh answer replaces them.
  const fresh = active && debounced === search ? (terms.data ?? null) : null;
  const [last, setLast] = useState<QueryTerm[]>([]);
  useEffect(() => {
    if (fresh !== null) {
      setLast(fresh);
    }
  }, [fresh]);
  const list = fresh ?? last.filter((term) => search.includes(term.raw));
  const bar = useRef<HTMLFieldSetElement>(null);
  /** Where focus goes once the activated chip is gone: next chip, else previous, else the search box. */
  const focusAfter = useRef<number | null>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: runs after each render that removed a chip
  useEffect(() => {
    const at = focusAfter.current;
    if (at === null) {
      return;
    }
    focusAfter.current = null;
    const chips = bar.current?.querySelectorAll<HTMLElement>('[data-chip]') ?? [];
    const target = chips[Math.min(at, chips.length - 1)];
    (target ?? document.querySelector<HTMLElement>('[data-search-input]'))?.focus();
  }, [list.length, search]);
  if (list.length === 0) {
    return null;
  }
  return (
    <fieldset ref={bar} className="m-0 flex min-w-0 flex-wrap items-center gap-1.5 border-0 px-3 pt-0 pb-2">
      <legend className="sr-only">{t('filters.label')}</legend>
      {list.map((term, i) => (
        <Button
          // The same text can appear twice; position keeps the chips distinct.
          // biome-ignore lint/suspicious/noArrayIndexKey: terms are a fixed snapshot of the query
          key={`${i}-${term.raw}`}
          aria-label={t('filters.remove', { term: term.raw })}
          data-chip=""
          onPress={() => {
            const next = withoutTerm(search, term.raw);
            if (next !== search) {
              focusAfter.current = i;
              setSearch(next);
            }
          }}
          className={chipBtn}
        >
          <span className={`truncate ${term.freeText ? '' : 'font-mono'}`}>{term.raw}</span>
          <X aria-hidden="true" size={12} className="shrink-0" />
        </Button>
      ))}
      <Button
        onPress={() => {
          setSearch('');
          requestAnimationFrame(() => document.querySelector<HTMLElement>('[data-search-input]')?.focus());
        }}
        className={textBtn}
      >
        {t('filters.clear')}
      </Button>
      <Button
        onPress={() =>
          openListDialog({
            kind: 'rules',
            id: null,
            name: search.trim().slice(0, 128),
            parent: null,
            rules: searchRules(search, listId),
          })
        }
        className={textBtn}
      >
        <Zap aria-hidden="true" size={12} />
        {t('filters.saveSmartlist')}
      </Button>
    </fieldset>
  );
}
