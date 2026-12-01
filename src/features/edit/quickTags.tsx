import { useQueryClient } from '@tanstack/react-query';
import { Check, ChevronDown, Star } from 'lucide-react';
import { useCallback, useMemo } from 'react';
import {
  Button,
  Label,
  ListBox,
  ListBoxItem,
  Popover,
  Radio,
  RadioGroup,
  Select,
  SelectValue,
} from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands, type TrackColor } from '../../bindings';
import { toApiError } from '../../lib/api';
import { ColorLabel, TRACK_COLORS } from '../../lib/colors';
import { formatCount } from '../../lib/format';
import { targetIds } from './shared';

export interface QuickTags {
  /** Sets the rating (0–5) of the selected tracks. */
  rate: (stars: number) => void;
  /** Sets (or with `null` removes) the color of the selected tracks. */
  color: (color: TrackColor | null) => void;
}

/** Rating and color for the grid selection (Alt+0–5, Alt+Shift+0–8, palette). One undo step each. */
export function useQuickTags(onEdited: () => void): QuickTags {
  const { t, i18n } = useTranslation();
  const setStatus = useUi((s) => s.setStatus);
  const setError = useUi((s) => s.setError);
  const queryClient = useQueryClient();
  const run = useCallback(
    async (field: 'rating' | 'color', value: string | null, message: (count: string) => string) => {
      try {
        const ids = await targetIds(false);
        if (ids.length === 0) {
          setError(t('edit.noSelection'));
          return;
        }
        await commands.trackEdit(ids, field, value);
        onEdited();
        void queryClient.invalidateQueries({ queryKey: ['track'] });
        setStatus(message(formatCount(ids.length, i18n.resolvedLanguage ?? 'en')));
      } catch (e) {
        setError(t(`errors.${toApiError(e).code}`));
      }
    },
    [i18n, onEdited, queryClient, setError, setStatus, t],
  );
  return useMemo(
    () => ({
      rate: (stars) =>
        void run('rating', stars === 0 ? null : String(stars), (formatted) =>
          stars === 0 ? t('edit.unrated', { formatted }) : t('edit.rated', { count: stars, formatted }),
        ),
      color: (color) =>
        void run('color', color, (formatted) =>
          color
            ? t('edit.colored', { color: t(`colors.${color}`), formatted })
            : t('edit.uncolored', { formatted }),
        ),
    }),
    [run, t],
  );
}

/** Rating as a 0–5 radio group with stars (the number is the accessible name of each option). */
export function RatingPicker({ value, onChange }: { value: number; onChange: (stars: number) => void }) {
  const { t } = useTranslation();
  return (
    <RadioGroup
      value={String(value)}
      onChange={(v) => onChange(Number(v))}
      orientation="horizontal"
      className="flex flex-col gap-1"
    >
      <Label className="text-fg-muted text-xs">{t('columns.rating')}</Label>
      <div className="flex items-center gap-0.5">
        {[0, 1, 2, 3, 4, 5].map((n) => (
          <Radio
            key={n}
            value={String(n)}
            aria-label={n === 0 ? t('rating.none') : t('rating.stars', { count: n })}
            className="flex min-h-6 min-w-6 items-center justify-center rounded text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[selected]:text-fg"
          >
            {n === 0 ? (
              <span className="text-xs">{t('rating.noneShort')}</span>
            ) : (
              <Star aria-hidden="true" size={14} className={n <= value ? 'fill-current text-fg' : ''} />
            )}
          </Radio>
        ))}
      </div>
    </RadioGroup>
  );
}

/** Color as a select of named swatches (plus "No color"). */
export function ColorPicker({
  value,
  onChange,
}: {
  value: TrackColor | null;
  onChange: (color: TrackColor | null) => void;
}) {
  const { t } = useTranslation();
  const items = ['none', ...TRACK_COLORS] as const;
  return (
    <Select
      selectedKey={value ?? 'none'}
      onSelectionChange={(k) => onChange(k === 'none' ? null : (k as TrackColor))}
      className="flex flex-col gap-1"
    >
      <Label className="text-fg-muted text-xs">{t('columns.color')}</Label>
      <Button className="flex min-h-8 items-center justify-between gap-2 rounded-md border border-border-strong bg-bg px-2 outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus">
        <SelectValue>
          {({ selectedItem }) => {
            const key = (selectedItem as { id: string } | null)?.id ?? 'none';
            return key === 'none' ? t('colors.none') : <ColorLabel color={key as TrackColor} />;
          }}
        </SelectValue>
        <ChevronDown aria-hidden="true" size={14} />
      </Button>
      <Popover className="min-w-(--trigger-width) rounded-md border border-border-strong bg-surface-raised p-1 shadow-lg">
        <ListBox items={items.map((id) => ({ id }))} className="outline-none">
          {(item) => (
            <ListBoxItem
              id={item.id}
              textValue={item.id === 'none' ? t('colors.none') : t(`colors.${item.id}`)}
              className="flex cursor-default items-center justify-between gap-2 rounded px-2 py-1 outline-none data-[focused]:bg-selection data-[focused]:text-selection-fg"
            >
              {({ isSelected }) => (
                <>
                  {item.id === 'none' ? t('colors.none') : <ColorLabel color={item.id} />}
                  {isSelected && <Check aria-hidden="true" size={14} />}
                </>
              )}
            </ListBoxItem>
          )}
        </ListBox>
      </Popover>
    </Select>
  );
}
