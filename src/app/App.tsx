import { useQuery } from '@tanstack/react-query';
import { Check } from 'lucide-react';
import { ToggleButton, ToggleButtonGroup } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { commands } from '../bindings';
import { toApiError } from '../lib/api';
import { LANGUAGES, type LanguageCode } from '../lib/i18n';

/** E01 placeholder screen: proves IPC, i18n, tokens and RAC end-to-end. The real shell lands in E04. */
export function App() {
  const { t, i18n } = useTranslation();
  const info = useQuery({ queryKey: ['app_info'], queryFn: () => commands.appInfo() });
  const current = (i18n.resolvedLanguage ?? 'en') as LanguageCode;

  return (
    <main className="flex h-full flex-col items-center justify-center gap-4 bg-bg p-8 text-fg">
      <h1 className="font-semibold text-2xl">{t('app.name')}</h1>
      <p className="text-fg-muted">{t('app.tagline')}</p>
      <p className="text-fg-muted" aria-live="polite">
        {info.isPending && t('app.loading')}
        {info.isError && t(`errors.${toApiError(info.error).code}`)}
        {info.data && t('app.versionLine', info.data)}
      </p>
      <ToggleButtonGroup
        aria-label={t('app.language')}
        selectionMode="single"
        disallowEmptySelection
        selectedKeys={[current]}
        onSelectionChange={(keys) => {
          const [code] = [...keys];
          if (typeof code === 'string') {
            void i18n.changeLanguage(code);
          }
        }}
        className="flex gap-2"
      >
        {LANGUAGES.map((l) => (
          <ToggleButton
            key={l.code}
            id={l.code}
            lang={l.code}
            className="flex min-h-6 items-center gap-1.5 rounded-md border border-border-strong bg-surface px-3 py-1 text-fg data-[hovered]:bg-surface-raised data-[selected]:border-2 data-[selected]:border-accent data-[selected]:font-semibold"
          >
            {({ isSelected }) => (
              <>
                {isSelected && <Check aria-hidden="true" size={14} />}
                {l.label}
              </>
            )}
          </ToggleButton>
        ))}
      </ToggleButtonGroup>
    </main>
  );
}
