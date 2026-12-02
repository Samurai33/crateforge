import { useQueryClient } from '@tanstack/react-query';
import { useEffect, useState } from 'react';
import { Button, Input, Label, TextField } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands } from '../../bindings';
import { errorText } from './api';
import { useSyncUi } from './store';
import type { ExportApp, SyncOptions } from './types';
import { btn, field, MOD_ENTER, Pick, PrimaryLabel, primary, Shell, Tick, useModEnter } from './ui';

const CONFIRM_WORD = 'MIRROR';

const CUE: SyncOptions['cuePolicy'][] = ['never', 'ifTargetEmpty', 'mergeSlots', 'overwrite'];
const OVERFLOW: SyncOptions['overflow'][] = ['drop', 'freeHotSlots', 'toMemory'];
const KEYS: SyncOptions['keyFormat'][] = ['camelot', 'camelotPadded', 'openKey', 'musical'];
const TAGS: SyncOptions['tagsTo'][] = ['none', 'comment', 'grouping'];

/** Per-target sync options (SYNC-08/11/16, ANA-08, SAFE-01). Mirror mode needs a typed confirmation. */
export function OptionsDialog() {
  const app = useSyncUi((s) => s.options);
  const setOptions = useSyncUi((s) => s.setOptions);
  const { t } = useTranslation();
  return (
    <Shell
      open={app !== null}
      onClose={() => setOptions(null)}
      title={t('sync.options.title', { app: app ? t(`sync.apps.${app}`) : '' })}
    >
      {app && <OptionsBody app={app} onClose={() => setOptions(null)} />}
    </Shell>
  );
}

function OptionsBody({ app, onClose }: { app: ExportApp; onClose: () => void }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [saved, setSaved] = useState<SyncOptions | null>(null);
  const [draft, setDraft] = useState<SyncOptions | null>(null);
  const [confirm, setConfirm] = useState('');
  const [error, setError] = useState<string | undefined>(undefined);

  const [attempt, setAttempt] = useState(0);

  // biome-ignore lint/correctness/useExhaustiveDependencies: load once per open (and per retry)
  useEffect(() => {
    commands.syncOptionsGet(app).then(
      (o) => {
        setError(undefined);
        setSaved(o);
        setDraft(o);
      },
      (e) => setError(errorText(t, e)),
    );
  }, [app, attempt]);

  const turningMirrorOn = draft?.mirror === true && saved?.mirror !== true;
  const canSave = draft !== null && (!turningMirrorOn || confirm === CONFIRM_WORD);
  const save = () => {
    if (!draft || !canSave) {
      return;
    }
    commands.syncOptionsSet(app, draft).then(
      () => {
        void queryClient.invalidateQueries({ queryKey: ['sync', 'options'] });
        useUi.getState().setStatus(t('sync.options.saved'));
        onClose();
      },
      (e) => setError(errorText(t, e)),
    );
  };
  const set = (p: Partial<SyncOptions>) => setDraft((d) => (d ? { ...d, ...p } : d));

  useModEnter(save, canSave);

  return (
    <div className="flex flex-col gap-3">
      {draft ? (
        <>
          <div className="flex flex-wrap gap-3">
            <Pick
              label={t('sync.options.cuePolicy')}
              value={draft.cuePolicy}
              options={CUE.map((id) => ({ id, label: t(`sync.options.cue.${id}`) }))}
              onChange={(v) => set({ cuePolicy: v })}
            />
            <Pick
              label={t('sync.options.overflow')}
              value={draft.overflow}
              options={OVERFLOW.map((id) => ({ id, label: t(`sync.options.overflowValue.${id}`) }))}
              onChange={(v) => set({ overflow: v })}
            />
            <Pick
              label={t('sync.options.keyFormat')}
              value={draft.keyFormat}
              options={KEYS.map((id) => ({ id, label: t(`sync.options.key.${id}`) }))}
              onChange={(v) => set({ keyFormat: v })}
            />
            <Pick
              label={t('sync.options.tagsTo')}
              value={draft.tagsTo}
              options={TAGS.map((id) => ({ id, label: t(`sync.options.tags.${id}`) }))}
              onChange={(v) => set({ tagsTo: v })}
            />
          </div>
          <Tick selected={draft.protectGrids} onChange={(v) => set({ protectGrids: v })}>
            {t('sync.options.protectGrids')}
          </Tick>
          <TextField
            value={draft.excludePrefix}
            onChange={(v) => set({ excludePrefix: v })}
            className="flex max-w-sm flex-col gap-0.5"
          >
            <Label className="text-fg-muted text-xs">{t('sync.options.excludePrefix')}</Label>
            <Input className={field} maxLength={64} />
          </TextField>
          <p className="-mt-2 text-fg-muted text-xs">{t('sync.options.excludeHint')}</p>
          {/* Serato export is merge-only (nothing is ever deleted), so Mirror does not apply. */}
          <fieldset
            hidden={app === 'serato'}
            className="flex flex-col gap-1 rounded-md border border-border p-2"
          >
            <legend className="px-1 font-semibold">{t('sync.options.dangerZone')}</legend>
            <Tick selected={draft.mirror} onChange={(v) => set({ mirror: v })}>
              {t('sync.options.mirror')}
            </Tick>
            <p className="text-fg-muted text-xs">{t('sync.options.mirrorWarn')}</p>
            {turningMirrorOn && (
              <TextField value={confirm} onChange={setConfirm} className="flex max-w-xs flex-col gap-0.5">
                <Label className="text-xs">{t('sync.options.mirrorConfirm', { word: CONFIRM_WORD })}</Label>
                <Input className={field} autoComplete="off" spellCheck={false} />
              </TextField>
            )}
          </fieldset>
        </>
      ) : (
        !error && (
          <p role="status" className="text-fg-muted">
            {t('app.loading')}
          </p>
        )
      )}
      {error && (
        <div className="flex flex-wrap items-center gap-2">
          <p role="alert" className="min-w-0 flex-1 text-danger">
            {error}
          </p>
          {draft === null && (
            <Button
              className={btn}
              onPress={() => {
                setError(undefined);
                setAttempt((k) => k + 1);
              }}
            >
              {t('sync.options.retry')}
            </Button>
          )}
        </div>
      )}
      <div className="flex justify-end gap-2">
        <Button className={btn} onPress={onClose}>
          {t('common.cancel')}
        </Button>
        <Button className={primary} isDisabled={!canSave} onPress={save} aria-keyshortcuts={MOD_ENTER}>
          <PrimaryLabel>{t('sync.options.save')}</PrimaryLabel>
        </Button>
      </div>
    </div>
  );
}
