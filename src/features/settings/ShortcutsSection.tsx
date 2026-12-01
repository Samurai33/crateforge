import { Fragment, useState } from 'react';
import { Button, Input, Label, SearchField, TextField } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import type { ShortcutOverride } from '../../bindings';
import { effectiveKeys, RESERVED_KEYS } from '../../lib/settings';
import { comboFromEvent, comboProblem, formatShortcut } from '../../lib/shortcuts';
import type { PaletteAction } from '../shell/CommandPalette';
import { btn, field, GuardButton, Shell } from '../sync/ui';

interface Props {
  /** Palette actions with their built-in shortcut (`shortcut`). */
  actions: PaletteAction[];
  overrides: readonly ShortcutOverride[];
  /** Saves a new override list; resolves to whether it stuck. */
  onChange: (next: ShortcutOverride[]) => Promise<boolean>;
}

/** The overrides after setting one action's keys; an override equal to the default is dropped. */
function withKeys(
  overrides: readonly ShortcutOverride[],
  action: PaletteAction,
  keys: string[],
): ShortcutOverride[] {
  const rest = overrides.filter((o) => o.action !== action.id);
  const isDefault = action.shortcut ? keys.length === 1 && keys[0] === action.shortcut : keys.length === 0;
  return isDefault ? rest : [...rest, { action: action.id, keys }];
}

/** Keyboard shortcuts (SYS-05): every palette action, rebindable with conflict detection. */
export function ShortcutsSection({ actions, overrides, onChange }: Props) {
  const { t } = useTranslation();
  const [filter, setFilter] = useState('');
  const [editing, setEditing] = useState<PaletteAction | null>(null);
  const [confirmReset, setConfirmReset] = useState(false);
  const setStatus = useUi((s) => s.setStatus);
  const overridden = new Set(overrides.map((o) => o.action));
  const needle = filter.trim().toLowerCase();
  const shown = needle ? actions.filter((a) => a.label.toLowerCase().includes(needle)) : actions;
  const keysOf = (a: PaletteAction) => effectiveKeys(a.id, a.shortcut, overrides);
  const owner = (combo: string, except: string) =>
    actions.find((a) => a.id !== except && keysOf(a).includes(combo));

  return (
    <>
      <p className="text-fg-muted">{t('settings.shortcuts.intro')}</p>
      <div className="flex flex-wrap items-end gap-2">
        <SearchField
          aria-label={t('settings.shortcuts.filter')}
          value={filter}
          onChange={setFilter}
          className="flex min-w-48 flex-1 flex-col"
        >
          <Input placeholder={t('settings.shortcuts.filterPlaceholder')} className={field} />
        </SearchField>
        <GuardButton className={btn} disabled={overrides.length === 0} onPress={() => setConfirmReset(true)}>
          {t('settings.shortcuts.resetAll')}
        </GuardButton>
      </div>
      <p aria-live="polite" className="sr-only">
        {t('settings.shortcuts.count', { count: shown.length })}
      </p>
      <ul aria-label={t('settings.shortcuts.list')} className="flex flex-col gap-1">
        {shown.map((a) => {
          const keys = keysOf(a);
          return (
            <li
              key={a.id}
              className="flex flex-wrap items-center gap-2 rounded-md border border-border px-3 py-1"
            >
              <span className="min-w-0 flex-1">{a.label}</span>
              <span className="min-w-20 text-end">
                {keys.length > 0 ? (
                  keys.map((k, i) => (
                    <Fragment key={k}>
                      {i > 0 && (
                        <span className="px-1 text-fg-muted text-xs">
                          {t('settings.shortcuts.keySeparator')}
                        </span>
                      )}
                      <kbd className="rounded border border-border-strong px-1 text-xs">
                        {formatShortcut(k)}
                      </kbd>
                    </Fragment>
                  ))
                ) : (
                  <span className="text-fg-muted text-xs">{t('settings.shortcuts.none')}</span>
                )}
              </span>
              <Button
                className={btn}
                aria-label={t('settings.shortcuts.changeLabel', { action: a.label })}
                onPress={() => setEditing(a)}
              >
                {t('settings.shortcuts.change')}
              </Button>
              <GuardButton
                className={btn}
                disabled={keys.length === 0}
                aria-label={t('settings.shortcuts.removeLabel', { action: a.label })}
                onPress={() => void onChange(withKeys(overrides, a, []))}
              >
                {t('settings.shortcuts.remove')}
              </GuardButton>
              <GuardButton
                className={btn}
                disabled={!overridden.has(a.id)}
                aria-label={t('settings.shortcuts.resetLabel', { action: a.label })}
                onPress={() => void onChange(overrides.filter((o) => o.action !== a.id))}
              >
                {t('settings.shortcuts.reset')}
              </GuardButton>
            </li>
          );
        })}
      </ul>
      {shown.length === 0 && <p className="text-fg-muted">{t('settings.shortcuts.noMatch')}</p>}
      <Shell
        open={confirmReset}
        onClose={() => setConfirmReset(false)}
        alert
        title={t('settings.shortcuts.resetAllTitle')}
      >
        <p>{t('settings.shortcuts.resetAllBody', { count: overrides.length })}</p>
        <div className="flex justify-end gap-2">
          <Button autoFocus className={btn} onPress={() => setConfirmReset(false)}>
            {t('common.cancel')}
          </Button>
          <Button
            className={btn}
            onPress={() => {
              void onChange([]).then((ok) => {
                if (ok) {
                  setStatus(t('settings.shortcuts.resetAllDone'));
                }
              });
              setConfirmReset(false);
            }}
          >
            {t('settings.shortcuts.resetAllConfirm', { count: overrides.length })}
          </Button>
        </div>
      </Shell>
      <Recorder
        key={editing?.id ?? ''}
        action={editing}
        owner={owner}
        onClose={() => setEditing(null)}
        onSave={async (action, combo, takeFrom) => {
          let next = withKeys(overrides, action, [combo]);
          if (takeFrom) {
            next = withKeys(
              next,
              takeFrom,
              effectiveKeys(takeFrom.id, takeFrom.shortcut, next).filter((k) => k !== combo),
            );
          }
          if (await onChange(next)) {
            setEditing(null);
          }
        }}
      />
    </>
  );
}

function Recorder({
  action,
  owner,
  onClose,
  onSave,
}: {
  action: PaletteAction | null;
  owner: (combo: string, except: string) => PaletteAction | undefined;
  onClose: () => void;
  onSave: (action: PaletteAction, combo: string, takeFrom: PaletteAction | null) => Promise<void>;
}) {
  const { t } = useTranslation();
  const [combo, setCombo] = useState<string | null>(null);
  const problem = combo === null ? null : comboProblem(combo);
  const reserved = combo !== null && (RESERVED_KEYS as readonly string[]).includes(combo);
  const other = action && combo !== null && !reserved ? owner(combo, action.id) : undefined;
  const message =
    problem === 'grammar'
      ? t('settings.shortcuts.badKey')
      : problem === 'needsModifier'
        ? t('settings.shortcuts.needsModifier')
        : reserved
          ? t('settings.shortcuts.reserved')
          : other
            ? t('settings.shortcuts.conflict', { action: other.label })
            : null;
  const valid = combo !== null && problem === null && !reserved;

  return (
    <Shell
      open={action !== null}
      onClose={onClose}
      title={t('settings.shortcuts.recordTitle', { action: action?.label ?? '' })}
    >
      <p className="text-fg-muted">{t('settings.shortcuts.recordHint')}</p>
      <TextField className="flex flex-col gap-0.5">
        <Label className="text-fg-muted text-xs">{t('settings.shortcuts.recordLabel')}</Label>
        <Input
          autoFocus
          readOnly
          value={combo === null ? '' : formatShortcut(combo)}
          placeholder={t('settings.shortcuts.recordPlaceholder')}
          onKeyDown={(e) => {
            // Tab and Escape keep their meaning so the dialog stays operable by keyboard.
            if (e.key === 'Tab' || e.key === 'Escape') {
              return;
            }
            e.preventDefault();
            const next = comboFromEvent(e.nativeEvent);
            if (next !== null) {
              setCombo(next);
            }
          }}
          className={field}
        />
      </TextField>
      <p role="status" className={message && !other ? 'text-danger' : 'text-fg-muted'}>
        {message}
      </p>
      <div className="flex justify-end gap-2">
        <Button className={btn} onPress={onClose}>
          {t('common.cancel')}
        </Button>
        {other ? (
          <Button
            className={btn}
            onPress={() => action && combo !== null && void onSave(action, combo, other)}
          >
            {t('settings.shortcuts.take', { action: other.label })}
          </Button>
        ) : (
          <GuardButton
            className={btn}
            disabled={!valid}
            onPress={() => action && combo !== null && void onSave(action, combo, null)}
          >
            {t('settings.shortcuts.save')}
          </GuardButton>
        )}
      </div>
    </Shell>
  );
}
