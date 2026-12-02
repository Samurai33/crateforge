import { useQuery } from '@tanstack/react-query';
import { X, Zap } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Button } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../../app/store';
import { commands } from '../../../bindings';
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
  // Chips describe `debounced`; once the search moved on, removing a chip would edit stale text.
  const list = active && debounced === search ? (terms.data ?? []) : [];
  if (list.length === 0) {
    return null;
  }
  return (
    <fieldset className="m-0 flex min-w-0 flex-wrap items-center gap-1.5 border-0 px-3 pt-0 pb-2">
      <legend className="sr-only">{t('filters.label')}</legend>
      {list.map((term, i) => (
        <Button
          // The same text can appear twice; position keeps the chips distinct.
          // biome-ignore lint/suspicious/noArrayIndexKey: terms are a fixed snapshot of the query
          key={`${i}-${term.raw}`}
          aria-label={t('filters.remove', { term: term.raw })}
          onPress={() => setSearch(withoutTerm(search, term.raw))}
          className={chipBtn}
        >
          <span className={`truncate ${term.freeText ? '' : 'font-mono'}`}>{term.raw}</span>
          <X aria-hidden="true" size={12} className="shrink-0" />
        </Button>
      ))}
      <Button onPress={() => setSearch('')} className={textBtn}>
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
