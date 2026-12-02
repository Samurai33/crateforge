import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Check } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import {
  Autocomplete,
  Dialog,
  Input,
  Menu,
  MenuItem,
  Modal,
  ModalOverlay,
  SearchField,
  useFilter,
} from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands, type TrackColor } from '../../bindings';
import { toApiError } from '../../lib/api';
import { ColorLabel } from '../../lib/colors';
import { formatCount } from '../../lib/format';
import { targetIds } from '../edit/shared';
import { announceBatch } from '../notifications/api';

interface Entry {
  id: number;
  name: string;
  category: string;
  color: TrackColor | null;
}

/**
 * Type-to-filter tag popup (TAG-12, key T). Typing filters tags of every category; the first nine
 * results are numbered, 1–9 or Enter toggles the tag on the selection (one undo step each).
 * Same semantics as the inspector: "on" = the first selected track has the tag; toggling adds the
 * tag to all selected tracks, or removes it when that track has it.
 */
export function TagPicker() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const open = useUi((s) => s.dialog === 'tagPicker');
  const setDialog = useUi((s) => s.setDialog);
  const queryClient = useQueryClient();
  const { contains } = useFilter({ sensitivity: 'base' });
  const [query, setQuery] = useState('');
  const [ids, setIds] = useState<number[]>([]);
  const [message, setMessage] = useState('');

  const tags = useQuery({ queryKey: ['tags'], queryFn: () => commands.tagsList(), enabled: open });
  const firstId = ids[0] ?? null;
  const details = useQuery({
    queryKey: ['track', firstId],
    queryFn: () => (firstId === null ? null : commands.trackDetails(firstId)),
    enabled: open && firstId !== null,
  });
  const has = useMemo(() => new Set((details.data?.tags ?? []).map((g) => g.id)), [details.data]);

  // The selection is resolved once per opening, so toggling keeps acting on the same tracks.
  useEffect(() => {
    if (!open) {
      setQuery('');
      setIds([]);
      setMessage('');
      return;
    }
    let live = true;
    void targetIds(false).then((found) => {
      if (live) {
        setIds(found);
      }
    });
    return () => {
      live = false;
    };
  }, [open]);

  const entries = useMemo<Entry[]>(
    () =>
      (tags.data ?? []).flatMap((c) =>
        c.tags.flatMap((g) =>
          g.id === null ? [] : [{ id: g.id, name: g.name, category: c.name, color: c.color }],
        ),
      ),
    [tags.data],
  );
  const shown = useMemo(() => {
    const q = query.trim();
    return q === '' ? entries : entries.filter((e) => contains(e.name, q) || contains(e.category, q));
  }, [entries, query, contains]);

  const toggle = async (entry: Entry) => {
    if (ids.length === 0) {
      return;
    }
    const on = !has.has(entry.id);
    try {
      await commands.tracksSetTag(ids, entry.id, on);
      void queryClient.invalidateQueries({ queryKey: ['track'] });
      void queryClient.invalidateQueries({ queryKey: ['tags'] });
      useUi.getState().bumpLibrary();
      const text = t(on ? 'tags.added' : 'tags.removed', {
        tag: entry.name,
        count: ids.length,
        formatted: formatCount(ids.length, locale),
      });
      setMessage(text);
      void announceBatch(text);
    } catch (e) {
      setMessage(t(`errors.${toApiError(e).code}`));
    }
  };

  // Plain 1–9 toggle the numbered result while focus is in the results or the search box is empty
  // (so "90s" can be typed); Alt+1–9 toggles from anywhere in the picker.
  const onKeyDownCapture = (e: React.KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.shiftKey) {
      return;
    }
    let digit: string | null = null;
    if (e.altKey) {
      digit = /^(?:Digit|Numpad)([1-9])$/.exec(e.code)?.[1] ?? null;
    } else if (/^[1-9]$/.test(e.key)) {
      const inResults = e.target instanceof Element && e.target.closest('[role="menu"]') !== null;
      digit = inResults || query === '' ? e.key : null;
    }
    if (digit === null) {
      return;
    }
    const entry = shown[Number(digit) - 1];
    e.preventDefault();
    e.stopPropagation();
    if (entry) {
      void toggle(entry);
    }
  };

  return (
    <ModalOverlay
      isOpen={open}
      onOpenChange={(o) => !o && setDialog(null)}
      isDismissable
      className="fixed inset-0 z-50 flex justify-center bg-scrim pt-[15vh]"
    >
      <Modal className="h-fit w-full max-w-lg rounded-lg border border-border-strong bg-surface-raised shadow-xl">
        <Dialog aria-label={t('tags.picker.title')} className="outline-none">
          <div onKeyDownCapture={onKeyDownCapture}>
            <Autocomplete inputValue={query} onInputChange={setQuery}>
              <SearchField
                aria-label={t('tags.picker.search')}
                autoFocus
                className="border-border border-b p-2"
              >
                <Input
                  placeholder={t('tags.picker.placeholder')}
                  className="w-full bg-transparent px-1 py-1 outline-none"
                />
              </SearchField>
              <Menu
                aria-label={t('tags.picker.results')}
                items={shown}
                onAction={(key) => {
                  const entry = shown.find((e) => e.id === key);
                  if (entry) {
                    void toggle(entry);
                  }
                }}
                renderEmptyState={() => (
                  <p className="p-3 text-fg-muted">
                    {entries.length === 0 ? t('tags.empty') : t('tags.picker.empty')}
                  </p>
                )}
                className="max-h-80 overflow-auto p-1 outline-none"
              >
                {(e) => {
                  const index = shown.indexOf(e);
                  const on = has.has(e.id);
                  return (
                    <MenuItem
                      id={e.id}
                      textValue={`${e.category} ${e.name}`}
                      aria-keyshortcuts={index < 9 ? String(index + 1) : undefined}
                      className="flex cursor-default items-center gap-2 rounded-md px-2 py-1.5 outline-none data-[focused]:bg-selection data-[focused]:text-selection-fg data-[focused]:outline-2 data-[focused]:outline-focus data-[focused]:-outline-offset-2"
                    >
                      <span aria-hidden="true" className="w-4 shrink-0 text-center text-xs opacity-70">
                        {index < 9 ? index + 1 : ''}
                      </span>
                      <span className="min-w-0 flex-1 truncate">{e.name}</span>
                      <span className="flex shrink-0 items-center gap-1 text-xs opacity-80">
                        {e.color && <ColorLabel color={e.color} showName={false} />}
                        {e.category}
                      </span>
                      {on && (
                        <>
                          <Check aria-hidden="true" size={14} />
                          <span className="sr-only">{t('tags.picker.applied')}</span>
                        </>
                      )}
                    </MenuItem>
                  );
                }}
              </Menu>
            </Autocomplete>
          </div>
          <p className="border-border border-t px-3 py-2 text-fg-muted text-xs">{t('tags.picker.hint')}</p>
          <p aria-live="polite" className="px-3 pb-2 text-xs empty:hidden">
            {message}
          </p>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}
