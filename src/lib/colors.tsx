import { useTranslation } from 'react-i18next';
import type { TrackColor } from '../bindings';

/** Palette order (cf_core::color::TrackColor::ALL). */
export const TRACK_COLORS: TrackColor[] = [
  'pink',
  'red',
  'orange',
  'yellow',
  'green',
  'aqua',
  'blue',
  'purple',
];

/** Swatch class per color (tokens in tokens.css; Tailwind needs the full class names). */
const SWATCH: Record<TrackColor, string> = {
  pink: 'bg-label-pink',
  red: 'bg-label-red',
  orange: 'bg-label-orange',
  yellow: 'bg-label-yellow',
  green: 'bg-label-green',
  aqua: 'bg-label-aqua',
  blue: 'bg-label-blue',
  purple: 'bg-label-purple',
};

/**
 * A color dot with the color's name next to it: color is never the only signal (WCAG 1.4.1).
 * `showName={false}`: a decorative dot only — the caller's adjacent text says what it means.
 */
export function ColorLabel({ color, showName = true }: { color: TrackColor; showName?: boolean }) {
  const { t } = useTranslation();
  const name = t(`colors.${color}`);
  return (
    <span className="inline-flex min-w-0 items-center gap-1.5">
      <span
        aria-hidden="true"
        className={`h-2.5 w-2.5 shrink-0 rounded-full border border-border-strong ${SWATCH[color]}`}
      />
      {showName && <span className="truncate">{name}</span>}
    </span>
  );
}
