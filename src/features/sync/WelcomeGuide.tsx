import { useEffect, useRef } from 'react';
import { Button } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { LANGUAGES, type LanguageCode } from '../../lib/i18n';
import { useHealth } from '../health/HealthView';
import { useSyncActions } from './api';
import { dismissGuide, guideDismissed, useSyncUi } from './store';
import { btn, Pick, Shell } from './ui';

type Choice = 'rekordbox' | 'traktor' | 'apple_music' | 'folder';
const CHOICES: Choice[] = ['rekordbox', 'traktor', 'apple_music', 'folder'];

/**
 * First-run guide (SYS-08): shown while the library is empty and the guide wasn't dismissed.
 * No account; language, then "which DJ app do you come from?" opens the matching import.
 */
export function WelcomeGuide() {
  const { t, i18n } = useTranslation();
  const open = useSyncUi((s) => s.guide);
  const setGuide = useSyncUi((s) => s.setGuide);
  const actions = useSyncActions();
  const health = useHealth();
  const shown = useRef(false);
  const firstRef = useRef<HTMLButtonElement>(null);

  // Auto-open once per launch for an empty library.
  const tracks = health.data?.tracks;
  useEffect(() => {
    if (!shown.current && tracks === 0 && !guideDismissed()) {
      shown.current = true;
      setGuide(true);
    }
  }, [tracks, setGuide]);

  const close = () => {
    dismissGuide();
    setGuide(false);
  };
  const choose = (c: Choice) => {
    close();
    // Let the guide's modal release focus before the native picker / import dialog takes over.
    requestAnimationFrame(() => {
      if (c === 'folder') {
        void actions.importFolder();
      } else {
        void actions.startImport(c);
      }
    });
  };
  const lang = LANGUAGES.find((l) => l.code === i18n.resolvedLanguage)?.code ?? 'en';

  return (
    <Shell open={open} onClose={close} title={t('welcome.title')}>
      <p className="text-fg-muted">{t('welcome.intro')}</p>
      <Pick<LanguageCode>
        label={t('welcome.language')}
        value={lang}
        options={LANGUAGES.map((l) => ({ id: l.code, label: l.label }))}
        onChange={(code) => void i18n.changeLanguage(code)}
      />
      <section aria-labelledby="welcome-q" className="flex flex-col gap-2">
        <h3 id="welcome-q" className="font-semibold">
          {t('welcome.question')}
        </h3>
        <ul className="flex flex-col gap-2">
          {CHOICES.map((c, i) => (
            <li key={c}>
              <Button
                ref={i === 0 ? firstRef : undefined}
                autoFocus={i === 0}
                className={`${btn} w-full flex-col items-start gap-0 py-1.5 text-start`}
                onPress={() => choose(c)}
              >
                <span className="font-semibold">{t(`welcome.choices.${c}.label`)}</span>
                <span className="font-normal text-fg-muted text-xs">{t(`welcome.choices.${c}.hint`)}</span>
              </Button>
            </li>
          ))}
        </ul>
      </section>
      <p className="text-fg-muted text-xs">{t('welcome.reopen')}</p>
      <div className="flex justify-end">
        <Button className={btn} onPress={close}>
          {t('welcome.skip')}
        </Button>
      </div>
    </Shell>
  );
}
