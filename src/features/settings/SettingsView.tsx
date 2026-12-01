import { useQueryClient } from '@tanstack/react-query';
import { type ReactNode, useCallback, useEffect, useState } from 'react';
import { Button } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import {
  type AppSettings_Serialize as AppSettings,
  commands,
  type DateFormat,
  type DjApp,
  type KeyNotation,
  type Mixing,
  type ShortcutOverride,
  type StartScreen,
} from '../../bindings';
import { LANGUAGES, type LanguageCode } from '../../lib/i18n';
import { SETTINGS_KEY, useSaveSettings, useSettings } from '../../lib/settings';
import { useSaveDiagnostics } from '../backups/api';
import type { PaletteAction } from '../shell/CommandPalette';
import { errorText } from '../sync/api';
import { saveDismissedHints } from '../sync/store';
import { btn, GuardButton, Pick } from '../sync/ui';
import { ShortcutsSection } from './ShortcutsSection';

const APPS = ['rekordbox', 'traktor', 'apple_music'] as const satisfies readonly DjApp[];
const START: StartScreen[] = ['home', 'library', 'lastUsed'];
const DATES: DateFormat[] = ['system', 'iso', 'dayMonthYear', 'monthDayYear'];
const KEYS: KeyNotation[] = ['camelot', 'openKey', 'musical'];
const MIXING: Mixing[] = ['harmonic', 'fuzzy'];

function Section({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return (
    <section aria-labelledby={`settings-${id}`} className="flex flex-col gap-3">
      <h2
        id={`settings-${id}`}
        tabIndex={-1}
        className="border-border border-b pb-1 font-semibold outline-none focus-visible:outline-2 focus-visible:outline-focus"
      >
        {title}
      </h2>
      {children}
    </section>
  );
}

/** Settings (SYS-05 / SYS-11): general, DJ-app paths, shortcuts, hints and diagnostics. */
export function SettingsView({ actions }: { actions: PaletteAction[] }) {
  const { t, i18n } = useTranslation();
  const queryClient = useQueryClient();
  const settings = useSettings();
  const setStatus = useUi((s) => s.setStatus);
  const section = useUi((s) => s.settingsSection);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const onError = useCallback((e: unknown) => setError(errorText(t, e)), [t]);
  const save = useSaveSettings(onError);
  const saveDiagnostics = useSaveDiagnostics();
  const s = settings.data;

  // "Keyboard shortcuts" from the palette / Help menu lands on that section.
  // The sections render once the settings arrive: wait for the heading, then clear the request.
  const loaded = s !== undefined;
  useEffect(() => {
    if (section === null || !loaded) {
      return;
    }
    const heading = document.getElementById(`settings-${section}`);
    if (!heading) {
      return;
    }
    heading.scrollIntoView({ block: 'start' });
    heading.focus();
    useUi.setState({ settingsSection: null });
  }, [section, loaded]);

  const change = async (patch: Parameters<typeof save>[0]) => {
    setError(null);
    await save(patch);
  };

  const setPath = (next: AppSettings | null) => {
    if (next) {
      queryClient.setQueryData(SETTINGS_KEY, next);
    }
  };
  const pick = (app: DjApp) => {
    setError(null);
    commands.settingsPickAppPath(app).then(setPath, (e: unknown) => setError(errorText(t, e)));
  };
  const clear = (app: DjApp) => {
    setError(null);
    commands.settingsClearAppPath(app).then(setPath, (e: unknown) => setError(errorText(t, e)));
  };

  const resetHints = async () => {
    setError(null);
    try {
      saveDismissedHints([]);
      await commands.healthReset();
      await queryClient.invalidateQueries({ queryKey: ['health'] });
      setStatus(t('settings.hints.done'));
    } catch (e) {
      setError(errorText(t, e));
    }
  };

  const diagnostics = async () => {
    setSaved(null);
    const file = await saveDiagnostics();
    if (file !== null) {
      setSaved(t('settings.diagnostics.saved', { file }));
    }
  };

  const lang = LANGUAGES.find((l) => l.code === i18n.resolvedLanguage)?.code ?? 'en';

  return (
    <div className="h-full overflow-auto">
      <div className="mx-auto flex max-w-3xl flex-col gap-8 p-6">
        <h1
          tabIndex={-1}
          className="font-semibold text-lg outline-none focus-visible:outline-2 focus-visible:outline-focus"
        >
          {t('settings.title')}
        </h1>
        {error !== null && (
          <p role="alert" className="text-danger">
            {error}
          </p>
        )}
        {settings.isError && <p className="text-danger">{t('settings.loadFailed')}</p>}
        {s && (
          <>
            <Section id="general" title={t('settings.general.title')}>
              <div className="flex flex-wrap gap-4">
                <Pick<StartScreen>
                  label={t('settings.general.startScreen')}
                  value={s.startScreen}
                  options={START.map((id) => ({ id, label: t(`settings.start.${id}`) }))}
                  onChange={(startScreen) => void change({ startScreen })}
                />
                <Pick<DateFormat>
                  label={t('settings.general.dateFormat')}
                  value={s.dateFormat}
                  options={DATES.map((id) => ({ id, label: t(`settings.date.${id}`) }))}
                  onChange={(dateFormat) => void change({ dateFormat })}
                />
                <Pick<KeyNotation>
                  label={t('settings.general.keyNotation')}
                  value={s.keyNotation}
                  options={KEYS.map((id) => ({ id, label: t(`settings.keys.${id}`) }))}
                  onChange={(keyNotation) => void change({ keyNotation })}
                />
                <Pick<Mixing>
                  label={t('settings.general.mixing')}
                  value={s.mixing}
                  options={MIXING.map((id) => ({ id, label: t(`settings.mixingKind.${id}`) }))}
                  onChange={(mixing) => void change({ mixing })}
                />
                <Pick<LanguageCode>
                  label={t('settings.general.language')}
                  value={lang}
                  options={LANGUAGES.map((l) => ({ id: l.code, label: l.label, lang: l.code }))}
                  onChange={(code) => void i18n.changeLanguage(code)}
                />
              </div>
            </Section>
            <Section id="apps" title={t('settings.apps.title')}>
              <p className="text-fg-muted">{t('settings.apps.intro')}</p>
              <ul className="flex flex-col gap-2">
                {APPS.map((app) => {
                  const path = s.appPaths.find((p) => p.app === app)?.path;
                  const name = t(`sync.apps.${app}`);
                  return (
                    <li
                      key={app}
                      className="flex flex-wrap items-center gap-2 rounded-md border border-border px-3 py-2"
                    >
                      <div className="min-w-0 flex-1">
                        <p className="font-semibold">{name}</p>
                        <p className={`break-all text-xs ${path ? '' : 'text-fg-muted'}`}>
                          {path ?? t('settings.apps.notSet')}
                        </p>
                      </div>
                      <Button
                        className={btn}
                        aria-label={t('settings.apps.chooseLabel', { app: name })}
                        onPress={() => pick(app)}
                      >
                        {t('settings.apps.choose')}
                      </Button>
                      <GuardButton
                        className={btn}
                        disabled={!path}
                        aria-label={t('settings.apps.clearLabel', { app: name })}
                        onPress={() => clear(app)}
                      >
                        {t('settings.apps.clear')}
                      </GuardButton>
                    </li>
                  );
                })}
              </ul>
            </Section>
            <Section id="shortcuts" title={t('settings.shortcuts.title')}>
              <ShortcutsSection
                actions={actions}
                overrides={s.shortcuts}
                onChange={async (next: ShortcutOverride[]) => {
                  setError(null);
                  return save({ shortcuts: next });
                }}
              />
            </Section>
            <Section id="hints" title={t('settings.hints.title')}>
              <p className="text-fg-muted">{t('settings.hints.text')}</p>
              <div>
                <Button className={btn} onPress={() => void resetHints()}>
                  {t('settings.hints.reset')}
                </Button>
              </div>
            </Section>
            <Section id="diagnostics" title={t('settings.diagnostics.title')}>
              <p className="text-fg-muted">{t('settings.diagnostics.text')}</p>
              <div className="flex flex-wrap items-center gap-3">
                <Button className={btn} onPress={() => void diagnostics()}>
                  {t('settings.diagnostics.save')}
                </Button>
                {saved !== null && <p>{saved}</p>}
              </div>
            </Section>
          </>
        )}
      </div>
    </div>
  );
}
