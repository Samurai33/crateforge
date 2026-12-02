/** Locale-aware formatters (UX.md §4: numbers via Intl, durations m:ss, BPM ≤ 2 decimals). */

export function formatDuration(ms: number | null): string {
  if (ms === null || !Number.isFinite(ms) || ms < 0) {
    return '';
  }
  const total = Math.round(ms / 1000);
  const m = Math.floor(total / 60);
  const s = total % 60;
  return `${m}:${String(s).padStart(2, '0')}`;
}

/** Total time of a list: `m:ss` under an hour, `Xh Ym` above (status bar, LIB-18). */
export function formatTotalDuration(ms: number | null, locale: string): string {
  if (ms === null || !Number.isFinite(ms) || ms < 0) {
    return '';
  }
  const minutes = Math.round(ms / 60_000);
  if (minutes < 60) {
    return formatDuration(ms);
  }
  const unit = (value: number, u: 'hour' | 'minute') =>
    new Intl.NumberFormat(locale, { style: 'unit', unit: u, unitDisplay: 'narrow' }).format(value);
  return `${unit(Math.floor(minutes / 60), 'hour')} ${unit(minutes % 60, 'minute')}`;
}

export function formatBpm(bpm: number | null, locale: string): string {
  if (bpm === null) {
    return '';
  }
  return new Intl.NumberFormat(locale, { minimumFractionDigits: 0, maximumFractionDigits: 2 }).format(bpm);
}

export function formatCount(n: number, locale: string): string {
  return new Intl.NumberFormat(locale).format(n);
}

/** The user's date style (Settings → General); `system` follows the UI language. */
export type DateStyle = 'system' | 'iso' | 'dayMonthYear' | 'monthDayYear';
let dateStyle: DateStyle = 'system';

/** Sets the style `formatDate` / `formatDateTime` use. Returns whether it changed. */
export function setDateStyle(style: DateStyle): boolean {
  const changed = style !== dateStyle;
  dateStyle = style;
  return changed;
}

const pad = (n: number) => String(n).padStart(2, '0');

function explicitDate(d: Date): string | null {
  const [y, m, day] = [d.getFullYear(), pad(d.getMonth() + 1), pad(d.getDate())];
  switch (dateStyle) {
    case 'iso':
      return `${y}-${m}-${day}`;
    case 'dayMonthYear':
      return `${day}/${m}/${y}`;
    case 'monthDayYear':
      return `${m}/${day}/${y}`;
    default:
      return null;
  }
}

export function formatDate(ms: number | null, locale: string): string {
  if (ms === null) {
    return '';
  }
  return explicitDate(new Date(ms)) ?? new Intl.DateTimeFormat(locale, { dateStyle: 'medium' }).format(ms);
}

/** Date and time (`HH:mm` in the locale's clock) for timestamps such as backups. */
export function formatDateTime(ms: number | null, locale: string): string {
  if (ms === null) {
    return '';
  }
  const date = explicitDate(new Date(ms));
  if (date === null) {
    return new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' }).format(ms);
  }
  return `${date} ${new Intl.DateTimeFormat(locale, { timeStyle: 'short' }).format(ms)}`;
}

/** "3 days ago" / "in 2 hours": coarse age of a past instant. */
export function formatAge(ms: number, now: number, locale: string): string {
  const rtf = new Intl.RelativeTimeFormat(locale, { numeric: 'auto' });
  const diff = Math.max(0, now - ms);
  const minutes = Math.floor(diff / 60_000);
  if (minutes < 60) {
    return rtf.format(-minutes, 'minute');
  }
  const hours = Math.floor(minutes / 60);
  if (hours < 24) {
    return rtf.format(-hours, 'hour');
  }
  return rtf.format(-Math.floor(hours / 24), 'day');
}

/** Bytes as KB / MB / GB, locale-formatted. */
export function formatBytes(n: number, locale: string): string {
  const f = (v: number, unit: 'kilobyte' | 'megabyte' | 'gigabyte') =>
    new Intl.NumberFormat(locale, { style: 'unit', unit, maximumFractionDigits: 1 }).format(v);
  const mb = n / (1024 * 1024);
  return mb >= 1024 ? f(mb / 1024, 'gigabyte') : mb >= 1 ? f(mb, 'megabyte') : f(n / 1024, 'kilobyte');
}
