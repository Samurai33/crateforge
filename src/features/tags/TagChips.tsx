import type { TagChip_Serialize as TagChip } from '../../bindings';
import { ColorLabel } from '../../lib/colors';

/** A track's tags as compact chips: name always visible, the category color as a dot. */
export function TagChips({ tags }: { tags: TagChip[] }) {
  return (
    <span className="flex min-w-0 items-center gap-1 overflow-hidden">
      {tags.map((tag) => (
        <span
          key={tag.id}
          className="inline-flex min-w-0 shrink-0 items-center gap-1 rounded-sm border border-border px-1 text-xs"
        >
          {tag.color && <ColorLabel color={tag.color} showName={false} />}
          <span className="truncate">{tag.name}</span>
        </span>
      ))}
    </span>
  );
}
