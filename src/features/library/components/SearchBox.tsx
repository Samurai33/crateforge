import { Search, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button, ComboBox, Input, ListBox, ListBoxItem, Popover } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../../app/store';
import { commands, type Suggestion } from '../../../bindings';

const SEARCH_DEBOUNCE_MS = 50; // UX.md §7: never more than 50 ms

/**
 * Library search with query syntax (LIB-03/13): free text plus `artist:daft bpm:120-128 key:8A
 * is:missing …`. Suggestions come from Rust (field names, flags, keys, common values) and complete
 * the last word; anything typed is accepted as is.
 */
export function SearchBox({ inputRef }: { inputRef: React.RefObject<HTMLInputElement | null> }) {
  const { t } = useTranslation();
  const setSearch = useUi((s) => s.setSearch);
  const [text, setText] = useState('');
  const [suggestions, setSuggestions] = useState<Suggestion[]>([]);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const latest = useRef('');
  const storeSearch = useUi((s) => s.search);

  // A saved view (or anything else) set the search: show it in the box.
  useEffect(() => {
    if (storeSearch !== latest.current) {
      latest.current = storeSearch;
      setText(storeSearch);
    }
  }, [storeSearch]);

  useEffect(() => {
    clearTimeout(timer.current);
    timer.current = setTimeout(() => {
      setSearch(text);
      latest.current = text;
      commands.librarySuggest(text).then(
        (list) => {
          if (latest.current === text) {
            setSuggestions(list);
          }
        },
        () => setSuggestions([]),
      );
    }, SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(timer.current);
  }, [text, setSearch]);

  return (
    <div className="flex min-h-7 min-w-48 max-w-xl flex-1 items-center gap-1.5 rounded-md border border-border-strong bg-bg px-2 focus-within:outline-2 focus-within:outline-focus">
      <Search aria-hidden="true" size={14} className="shrink-0 text-fg-muted" />
      <ComboBox
        aria-label={t('search.label')}
        allowsCustomValue
        allowsEmptyCollection={false}
        menuTrigger="input"
        inputValue={text}
        onInputChange={setText}
        items={suggestions}
        // Rust already filtered; keep every suggestion.
        defaultFilter={() => true}
        selectedKey={null}
        onSelectionChange={(key) => {
          if (typeof key === 'string') {
            setText(key);
          }
        }}
        className="min-w-0 flex-1"
      >
        <Input
          ref={inputRef}
          data-search-input=""
          // Escape with the suggestions closed clears the query (as the plain search field did);
          // with them open, the ComboBox closes them first.
          onKeyDown={(e) => {
            if (
              e.key === 'Escape' &&
              e.currentTarget.getAttribute('aria-expanded') !== 'true' &&
              text !== ''
            ) {
              setText('');
            }
          }}
          placeholder={t('search.placeholder')}
          className="w-full min-w-0 bg-transparent outline-none"
        />
        <Popover className="min-w-(--trigger-width) rounded-md border border-border-strong bg-surface-raised p-1 shadow-lg">
          <ListBox<Suggestion> className="max-h-72 overflow-auto outline-none">
            {(s) => (
              <ListBoxItem
                id={s.query}
                textValue={s.label}
                className="cursor-default rounded px-2 py-1 outline-none data-[focused]:bg-selection data-[focused]:text-selection-fg"
              >
                {s.isField ? <span className="font-mono">{s.label}</span> : s.label}
              </ListBoxItem>
            )}
          </ListBox>
        </Popover>
      </ComboBox>
      {text !== '' && (
        <Button
          aria-label={t('search.clear')}
          onPress={() => {
            setText('');
            inputRef.current?.focus();
          }}
          className="flex min-h-6 min-w-6 shrink-0 items-center justify-center rounded text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
        >
          <X aria-hidden="true" size={14} />
        </Button>
      )}
    </div>
  );
}
