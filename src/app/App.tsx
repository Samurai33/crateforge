import { useQuery } from '@tanstack/react-query';
import { Button } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { commands } from '../bindings';
import { toApiError } from '../lib/api';
import { LANGUAGES } from '../lib/i18n';

/** E01 placeholder screen: proves IPC, i18n, tokens and RAC end-to-end. The real shell lands in E04. */
export function App() {
  const { t, i18n } = useTranslation();
  const info = useQuery({ queryKey: ['app_info'], queryFn: () => commands.appInfo() });

  return (
    <main className="flex h-full flex-col items-center justify-center gap-4 bg-bg p-8 text-fg">
      <h1 className="font-semibold text-2xl">{t('app.name')}</h1>
      <p className="text-fg-muted">{t('app.tagline')}</p>
      <p className="text-fg-muted" aria-live="polite">
        {info.isPending && t('app.loading')}
        {info.isError && t(`errors.${toApiError(info.error).code}`)}
        {info.data && t('app.versionLine', info.data)}
      </p>
      <fieldset className="flex gap-2 border-0 p-0">
        <legend className="sr-only">{t('app.language')}</legend>
        {LANGUAGES.map((l) => (
          <Button
            key={l.code}
            onPress={() => void i18n.changeLanguage(l.code)}
            aria-pressed={i18n.resolvedLanguage === l.code}
            className="min-h-6 rounded-md border border-border bg-surface px-3 py-1 text-fg data-[hovered]:bg-surface-raised aria-pressed:border-accent"
          >
            {l.label}
          </Button>
        ))}
      </fieldset>
    </main>
  );
}
