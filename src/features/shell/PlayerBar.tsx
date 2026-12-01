import { Play } from 'lucide-react';
import { Button } from 'react-aria-components';
import { useTranslation } from 'react-i18next';

/** Bottom player bar. Playback (Rust audio engine) arrives in E05. */
export function PlayerBar() {
  const { t } = useTranslation();
  return (
    <section
      aria-label={t('player.label')}
      className="flex items-center gap-3 border-border border-t bg-surface px-3"
    >
      <Button
        isDisabled
        aria-label={t('player.play')}
        className="rounded-full border border-border-strong p-1.5 text-fg-muted"
      >
        <Play aria-hidden="true" size={14} />
      </Button>
      <span className="text-fg-muted">{t('player.idle')}</span>
    </section>
  );
}
