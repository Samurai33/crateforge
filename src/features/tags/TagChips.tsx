import { useTranslation } from 'react-i18next';
import type { TagChip_Serialize as TagChip } from '../../bindings';
import { ColorLabel } from '../../lib/colors';

/**
 * A track's tags as compact chips: name always visible, the category color as a dot. The category
 * name is in the chip's text (hidden visually) and tooltip, so the dot's color is never the only
 * way to tell categories apart (1.4.1).
 */
export function TagChips({ tags }: { tags: TagChip[] }) {
  const { t } = useTranslation();
  return (
    <span className="flex min-w-0 items-center gap-1 overflow-hidden">
      {tags.map((tag) => (
        <span
          key={tag.id}
          title={t('tags.chip', { category: tag.category, name: tag.name })}
          className="inline-flex min-w-0 shrink-0 items-center gap-1 rounded-sm border border-border px-1 text-xs"
        >
          {tag.color && <ColorLabel color={tag.color} showName={false} />}
          <span className="sr-only">{t('tags.chipCategory', { category: tag.category })}</span>
          <span className="truncate">{tag.name}</span>
        </span>
      ))}
    </span>
  );
}
