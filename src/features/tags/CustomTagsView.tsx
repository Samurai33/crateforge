import { useQuery } from '@tanstack/react-query';
import { Check } from 'lucide-react';
import { useState } from 'react';
import { Button, Label, type Selection, Tag, TagGroup, TagList } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands } from '../../bindings';
import { ColorLabel } from '../../lib/colors';
import { formatCount } from '../../lib/format';

/** Names the query syntax cannot carry inside `tag:a,b` (comma separates, quote delimits). */
const UNSAFE_NAME = /[,"]/;

function quoted(name: string): string {
  return /\s/.test(name) ? `"${name}"` : name;
}

/** `tag:a,b tag:c`: OR within a category, AND across categories. */
export function tagSearch(groups: string[][]): string {
  return groups
    .filter((g) => g.length > 0)
    .map((g) => `tag:${g.map(quoted).join(',')}`)
    .join(' ');
}

/** Custom Tags page (TAG-12): pick tags per category, then show the matching tracks. */
export function CustomTagsView() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const tags = useQuery({ queryKey: ['tags'], queryFn: () => commands.tagsList() });
  // Picked tag ids per category id.
  const [picked, setPicked] = useState<Record<number, Set<number>>>({});
  const categories = (tags.data ?? []).filter((c) => c.tags.length > 0);

  const groups = categories.map((c) =>
    c.tags.filter((g) => g.id !== null && picked[c.id ?? -1]?.has(g.id)).map((g) => g.name),
  );
  const total = groups.reduce((n, g) => n + g.length, 0);

  const showTracks = () => {
    const ui = useUi.getState();
    ui.setView('library');
    ui.setSearch(tagSearch(groups));
    ui.setStatus(t('tags.page.showing', { count: total, formatted: formatCount(total, locale) }));
  };

  return (
    <section aria-labelledby="custom-tags-title" className="flex h-full flex-col gap-4 overflow-auto p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 id="custom-tags-title" className="font-semibold text-base">
            {t('tags.page.title')}
          </h2>
          <p className="text-fg-muted">{t('tags.page.intro')}</p>
        </div>
        <div className="flex gap-2">
          <Button
            isDisabled={total === 0}
            onPress={() => setPicked({})}
            className="flex min-h-8 items-center rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface-raised data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50"
          >
            {t('tags.page.clear')}
          </Button>
          <Button
            isDisabled={total === 0}
            onPress={showTracks}
            className="flex min-h-8 items-center rounded-md border border-border-strong bg-selection px-3 text-selection-fg outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50"
          >
            {t('tags.page.show')}
          </Button>
        </div>
      </div>
      {categories.length === 0 && <p className="text-fg-muted">{t('tags.empty')}</p>}
      {categories.map((c) => {
        const key = c.id ?? -1;
        const selected = picked[key] ?? new Set<number>();
        const onChange = (sel: Selection) => {
          const next = sel === 'all' ? new Set(c.tags.flatMap((g) => (g.id === null ? [] : [g.id]))) : sel;
          setPicked((p) => ({ ...p, [key]: new Set([...next].map(Number)) }));
        };
        return (
          <TagGroup
            key={key}
            selectionMode="multiple"
            selectedKeys={selected}
            onSelectionChange={onChange}
            className="flex flex-col gap-1"
          >
            <Label elementType="span" className="flex items-center gap-1.5 text-fg-muted text-xs">
              {c.color && <ColorLabel color={c.color} showName={false} />}
              {c.name}
            </Label>
            <TagList className="flex flex-wrap gap-1">
              {c.tags.map((g) =>
                g.id === null ? null : (
                  <Tag
                    key={g.id}
                    id={g.id}
                    textValue={g.name}
                    isDisabled={UNSAFE_NAME.test(g.name)}
                    {...(UNSAFE_NAME.test(g.name)
                      ? { 'aria-description': t('tags.page.unsupportedName') }
                      : {})}
                    className="flex min-h-7 cursor-default items-center gap-1 rounded-md border border-border-strong px-2 outline-none data-[disabled]:opacity-50 data-[hovered]:bg-surface-raised data-[selected]:bg-selection data-[selected]:text-selection-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
                  >
                    {({ isSelected }) => (
                      <>
                        <span title={UNSAFE_NAME.test(g.name) ? t('tags.page.unsupportedName') : undefined}>
                          {g.name}
                        </span>
                        <span className="text-xs opacity-70">{formatCount(g.count, locale)}</span>
                        {isSelected && <Check aria-hidden="true" size={12} />}
                        {UNSAFE_NAME.test(g.name) && (
                          <span className="sr-only">{t('tags.page.unsupportedName')}</span>
                        )}
                      </>
                    )}
                  </Tag>
                ),
              )}
            </TagList>
          </TagGroup>
        );
      })}
    </section>
  );
}
