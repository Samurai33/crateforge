import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Check, Settings2 } from 'lucide-react';
import { Button, ToggleButton } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands, type TagChip_Serialize as TagChip } from '../../bindings';
import { toApiError } from '../../lib/api';
import { ColorLabel } from '../../lib/colors';
import { formatCount } from '../../lib/format';
import { targetIds } from '../edit/shared';

/**
 * Tag toggles (TAG-03) in the inspector. Pressed = the focused track has the tag; pressing adds it
 * to every selected track (or removes it, when the focused one has it). While focus is inside the
 * panel, number keys 1–9 toggle the first nine tags.
 */
export function TagPanel({
  trackId,
  trackTags,
  onEdited,
}: {
  trackId: number | null;
  trackTags: TagChip[];
  onEdited: () => void;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const queryClient = useQueryClient();
  const setStatus = useUi((s) => s.setStatus);
  const setDialog = useUi((s) => s.setDialog);
  const tags = useQuery({ queryKey: ['tags'], queryFn: () => commands.tagsList() });
  const categories = tags.data ?? [];
  const flat = categories.flatMap((c) => c.tags);
  const has = new Set(trackTags.map((g) => g.id));

  const toggle = async (tagId: number | null, name: string) => {
    if (tagId === null || trackId === null) {
      return;
    }
    const on = !has.has(tagId);
    try {
      const selected = await targetIds(false);
      const ids = selected.length > 0 ? selected : [trackId];
      await commands.tracksSetTag(ids, tagId, on);
      void queryClient.invalidateQueries({ queryKey: ['track'] });
      void queryClient.invalidateQueries({ queryKey: ['tags'] });
      onEdited();
      const formatted = formatCount(ids.length, locale);
      setStatus(t(on ? 'tags.added' : 'tags.removed', { tag: name, count: ids.length, formatted }));
    } catch (e) {
      useUi.getState().setError(t(`errors.${toApiError(e).code}`));
    }
  };

  // 1–9 toggle the first nine tags while a tag button has focus.
  const onDigit = (e: React.KeyboardEvent) => {
    const n = Number(e.key);
    const tag = Number.isInteger(n) && n >= 1 && n <= 9 ? flat[n - 1] : undefined;
    if (tag && !e.altKey && !e.ctrlKey && !e.metaKey) {
      e.preventDefault();
      void toggle(tag.id, tag.name);
    }
  };

  return (
    <section
      aria-labelledby="inspector-tags"
      aria-describedby="inspector-tags-hint"
      className="mt-4 flex flex-col gap-2"
    >
      <div className="flex items-center justify-between">
        <h3 id="inspector-tags" className="font-semibold">
          {t('tags.title')}
        </h3>
        <Button
          onPress={() => setDialog('manageTags')}
          aria-label={t('tags.manage')}
          className="flex min-h-6 min-w-6 items-center justify-center rounded text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
        >
          <Settings2 aria-hidden="true" size={14} />
        </Button>
      </div>
      <p id="inspector-tags-hint" className="text-fg-muted text-xs">
        {flat.length === 0 ? t('tags.empty') : t('tags.hint')}
      </p>
      {categories.map((c) =>
        c.tags.length === 0 ? null : (
          <fieldset key={c.id} className="m-0 flex min-w-0 flex-col gap-1 border-0 p-0">
            <legend className="mb-1 flex items-center gap-1.5 p-0 text-fg-muted text-xs">
              {c.color && <ColorLabel color={c.color} showName={false} />}
              {c.name}
            </legend>
            <div className="flex flex-wrap gap-1">
              {c.tags.map((tag) => {
                const index = flat.indexOf(tag);
                return (
                  <ToggleButton
                    key={tag.id}
                    isSelected={tag.id !== null && has.has(tag.id)}
                    onChange={() => void toggle(tag.id, tag.name)}
                    onKeyDown={onDigit}
                    aria-keyshortcuts={index < 9 ? String(index + 1) : undefined}
                    className="flex min-h-7 items-center gap-1 rounded-md border border-border-strong px-2 outline-none data-[hovered]:bg-surface-raised data-[selected]:bg-selection data-[selected]:text-selection-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
                  >
                    {index < 9 && (
                      <span aria-hidden="true" className="text-xs opacity-70">
                        {index + 1}
                      </span>
                    )}
                    {tag.name}
                    {tag.id !== null && has.has(tag.id) && <Check aria-hidden="true" size={12} />}
                  </ToggleButton>
                );
              })}
            </div>
          </fieldset>
        ),
      )}
    </section>
  );
}
