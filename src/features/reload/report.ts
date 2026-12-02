import type { TFunction } from 'i18next';
import { commands } from '../../bindings';
import { formatCount } from '../../lib/format';

/** Sentence for a finished "Reload tags from file" job: changed · locked skipped · missing files. */
export async function reloadDoneText(t: TFunction, locale: string): Promise<string> {
  const report = await commands.tracksReloadResult().catch(() => null);
  if (report === null) {
    return t('reload.done');
  }
  const n = (count: number) => ({ count, formatted: formatCount(count, locale) });
  return [
    t('reload.changed', n(report.changedFields)),
    report.lockedSkipped > 0 ? t('reload.locked', n(report.lockedSkipped)) : '',
    report.missing > 0 ? t('reload.missing', n(report.missing)) : '',
  ]
    .filter((s) => s !== '')
    .join(' ');
}
