import { useQuery } from '@tanstack/react-query';
import type { TFunction } from 'i18next';
import { AlertTriangle, CheckCircle2, ClipboardCopy } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button, Radio, RadioGroup } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands } from '../../bindings';
import { formatCount } from '../../lib/format';
import { buildTree, filterTree, type TreeNode, useLists } from '../playlists/api';
import { errorText, jobErrorText, useJobWatch } from './api';
import { useSyncUi } from './store';
import type { ExportApp, ExportPreview, ExportReport, TargetInfo } from './types';
import { btn, Facts, formatDateTime, PrimaryLabel, primary, Shell, Tick, useModEnter } from './ui';

type Phase = 'setup' | 'exporting' | 'done';

/** `key` or `key:count` → localized text; unknown strings are shown as they are. */
function keyed(t: TFunction, prefix: string, raw: string): string {
  const cut = raw.lastIndexOf(':');
  const hasCount = cut > 0 && /^\d+$/.test(raw.slice(cut + 1));
  const key = hasCount ? raw.slice(0, cut) : raw;
  const full = key.startsWith('sync.') ? key : `${prefix}.${key}`;
  return t(full, { n: hasCount ? raw.slice(cut + 1) : '', defaultValue: raw });
}

/** Flat, depth-annotated list of the tree for the playlist chooser. */
function flatten(nodes: TreeNode[], depth = 0): { node: TreeNode; depth: number }[] {
  return nodes.flatMap((n) => [{ node: n, depth }, ...flatten(n.children, depth + 1)]);
}

/**
 * Export / sync to a DJ app. Choose what (whole library or chosen playlists) and where (resolved
 * target, version, last modified — SAFE-09), preview the plan and its blockers (SAFE-04/07), then
 * run the pipeline: running check → backup → write → verify → auto-rollback (SAFE-01/02).
 */
export function ExportDialog() {
  const app = useSyncUi((s) => s.exporting);
  const setExporting = useSyncUi((s) => s.setExporting);
  const { t } = useTranslation();
  return (
    <Shell
      open={app !== null}
      onClose={() => setExporting(null)}
      title={t('sync.export.title', { app: app ? t(`sync.apps.${app}`) : '' })}
      wide
    >
      {app && <ExportBody app={app} onClose={() => setExporting(null)} />}
    </Shell>
  );
}

function ExportBody({ app, onClose }: { app: ExportApp; onClose: () => void }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const n = (v: number) => formatCount(v, locale);
  const appName = t(`sync.apps.${app}`);
  const lists = useLists();
  const flat = flatten(filterTree(buildTree(lists.data ?? []), ''));
  const [mode, setMode] = useState<'all' | 'some'>('all');
  const [chosen, setChosen] = useState<ReadonlySet<number>>(new Set());
  const [target, setTarget] = useState<TargetInfo | null>(null);
  const [preview, setPreview] = useState<ExportPreview | null>(null);
  const [phase, setPhase] = useState<Phase>('setup');
  const [job, setJob] = useState<number | null>(null);
  const [report, setReport] = useState<ExportReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | undefined>(undefined);
  const [copied, setCopied] = useState(false);
  const chooseRef = useRef<HTMLButtonElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  const options = useQuery({
    queryKey: ['sync', 'options', app],
    queryFn: () => commands.syncOptionsGet(app),
  });

  const selection = mode === 'all' ? null : [...chosen];
  const listsReady = mode === 'all' || chosen.size > 0;
  const stale = () => {
    setPreview(null);
    setError(undefined);
  };

  useEffect(() => {
    chooseRef.current?.focus();
  }, []);

  const finish = (failed: string | undefined) => {
    commands.syncLastReport().then(
      (r) => {
        setReport(r);
      },
      () => undefined,
    );
    if (failed) {
      setError(failed);
    }
    setPhase('done');
    useUi.getState().bumpLibrary();
    requestAnimationFrame(() => closeRef.current?.focus());
  };
  useJobWatch(phase === 'exporting' ? job : null, (j) =>
    finish(
      j.state === 'done' ? undefined : j.state === 'failed' ? jobErrorText(t, j) : t('errors.cancelled'),
    ),
  );

  const chooseTarget = () => {
    commands.syncChooseTarget(app).then(
      (tg) => {
        if (tg !== null) {
          setTarget(tg);
          stale();
        }
      },
      (e) => setError(errorText(t, e)),
    );
  };
  const recheck = () => {
    commands.syncIsRunning(app).then(
      (running) => {
        setTarget((tg) => (tg ? { ...tg, running } : tg));
        useUi
          .getState()
          .setStatus(t(running ? 'sync.export.stillRunning' : 'sync.export.notRunning', { app: appName }));
      },
      (e) => setError(errorText(t, e)),
    );
  };
  const runPreview = () => {
    setBusy(true);
    setError(undefined);
    commands
      .syncExportPreview(app, selection)
      .then(
        (p) => {
          setPreview(p);
          setTarget(p.target);
        },
        (e) => setError(errorText(t, e)),
      )
      .finally(() => setBusy(false));
  };

  const readOnly = target?.support === 'unknown';
  const blocked = (preview?.blockers.length ?? 0) > 0;
  const canExport =
    phase === 'setup' &&
    target !== null &&
    preview !== null &&
    !blocked &&
    !target.running &&
    !readOnly &&
    listsReady;
  const run = () => {
    if (!canExport) {
      return;
    }
    setError(undefined);
    commands.syncExport(app, selection).then(
      (id) => {
        setJob(id);
        setPhase('exporting');
      },
      (e) => setError(errorText(t, e)),
    );
  };
  const copyRemoval = () => {
    const text = (report?.removeInRekordbox ?? []).join('\n');
    navigator.clipboard.writeText(text).then(
      () => {
        setCopied(true);
        useUi.getState().setStatus(t('sync.export.copied'));
      },
      () => useUi.getState().setError(t('sync.export.copyFailed')),
    );
  };

  const plan = preview?.plan;
  const planRows: [string, number][] = plan
    ? [
        ['tracksAdded', plan.tracksAdded],
        ['tracksUpdated', plan.tracksUpdated],
        ['tracksRemoved', plan.tracksRemoved],
        ['playlistsAdded', plan.playlistsAdded],
        ['playlistsUpdated', plan.playlistsUpdated],
        ['playlistsRemoved', plan.playlistsRemoved],
        ['cuesWritten', plan.cuesWritten],
      ]
    : [];
  const changes = planRows.reduce((a, [, v]) => a + v, 0);

  useModEnter(run, canExport);

  return (
    <div className="flex flex-col gap-3">
      <p className="text-fg-muted">{t('sync.export.intro', { app: appName })}</p>

      {phase === 'setup' && (
        <>
          <fieldset className="flex flex-col gap-1 border-0 p-0">
            <legend className="mb-1 font-semibold">{t('sync.export.what')}</legend>
            <RadioGroup
              value={mode}
              onChange={(v) => {
                setMode(v === 'some' ? 'some' : 'all');
                stale();
              }}
              aria-label={t('sync.export.what')}
              className="flex flex-col gap-1"
            >
              <Radio
                value="all"
                className="flex min-h-6 items-center gap-2 data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
              >
                {t('sync.export.wholeLibrary')}
              </Radio>
              <Radio
                value="some"
                className="flex min-h-6 items-center gap-2 data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
              >
                {t('sync.export.selectedLists')}
              </Radio>
            </RadioGroup>
            {mode === 'some' &&
              (flat.length === 0 ? (
                <p className="text-fg-muted">{t('sync.export.noLists')}</p>
              ) : (
                <ul
                  aria-label={t('sync.export.selectedLists')}
                  className="max-h-48 overflow-auto rounded-md border border-border p-1"
                >
                  {flat.map(({ node, depth }) => (
                    <li key={node.id} style={{ paddingInlineStart: `${depth * 16}px` }}>
                      <Tick
                        selected={chosen.has(node.id)}
                        onChange={(on) => {
                          const next = new Set(chosen);
                          if (on) {
                            next.add(node.id);
                          } else {
                            next.delete(node.id);
                          }
                          setChosen(next);
                          stale();
                        }}
                      >
                        {node.name}
                      </Tick>
                    </li>
                  ))}
                </ul>
              ))}
            {!listsReady && <p className="text-fg-muted">{t('sync.export.pickLists')}</p>}
          </fieldset>

          <section aria-labelledby="sync-target" className="flex flex-col gap-2">
            <h3 id="sync-target" className="font-semibold">
              {t('sync.export.target')}
            </h3>
            {target ? (
              <>
                <Facts
                  rows={[
                    [t('sync.facts.file'), target.fileName],
                    [t('sync.facts.folder'), target.folder],
                    [
                      t('sync.facts.modified'),
                      target.exists
                        ? formatDateTime(target.modified, locale) || t('sync.facts.unknown')
                        : t('sync.export.targetNew'),
                    ],
                    [t('sync.facts.version'), target.version ?? t('sync.facts.unknown')],
                  ]}
                />
                {target.exists && <p className="text-fg-muted text-xs">{t('sync.export.targetExists')}</p>}
                {readOnly && (
                  <p
                    role="alert"
                    className="flex items-start gap-2 rounded-md border border-danger px-2 py-1.5"
                  >
                    <AlertTriangle aria-hidden="true" size={14} className="mt-1 shrink-0 text-danger" />
                    <span>{t('sync.export.unknownVersion', { app: appName })}</span>
                  </p>
                )}
                {target.running && (
                  <div className="flex flex-wrap items-center gap-2 rounded-md border border-danger px-2 py-1.5">
                    <AlertTriangle aria-hidden="true" size={14} className="shrink-0 text-danger" />
                    <p role="alert" className="min-w-0 flex-1">
                      {t('sync.export.running', { app: appName })}
                    </p>
                    <Button className={btn} onPress={recheck}>
                      {t('sync.export.recheck')}
                    </Button>
                  </div>
                )}
              </>
            ) : (
              <p className="text-fg-muted">{t('sync.export.noTarget')}</p>
            )}
            <div>
              <Button ref={chooseRef} className={btn} onPress={chooseTarget}>
                {target ? t('sync.export.changeTarget') : t('sync.export.chooseTarget')}
              </Button>
            </div>
          </section>

          {preview && plan && (
            <section aria-labelledby="sync-plan" className="flex flex-col gap-2">
              <h3 id="sync-plan" className="font-semibold">
                {changes === 0 ? t('sync.export.nothing') : t('sync.export.plan')}
              </h3>
              <details open={changes > 0}>
                <summary className="min-h-6 cursor-default outline-none focus-visible:outline-2 focus-visible:outline-focus">
                  {t('sync.export.planDetails')}
                </summary>
                <Facts rows={planRows.map(([k, v]) => [t(`sync.plan.${k}`), n(v)])} />
              </details>
              {plan.cueWarnings.length > 0 && (
                <section aria-labelledby="sync-cue-warn">
                  <h4 id="sync-cue-warn" className="font-semibold">
                    {t('sync.export.cueWarnings')}
                  </h4>
                  <ul className="list-disc ps-5">
                    {plan.cueWarnings.map((w) => (
                      <li key={w}>{keyed(t, 'sync.cueWarnings', w)}</li>
                    ))}
                  </ul>
                </section>
              )}
              {plan.fieldsLost.length > 0 && (
                <section aria-labelledby="sync-lost">
                  <h4 id="sync-lost" className="font-semibold">
                    {t('sync.export.fieldsLost', { app: appName })}
                  </h4>
                  <ul className="list-disc ps-5">
                    {plan.fieldsLost.map((f) => (
                      <li key={f}>{keyed(t, 'sync.fieldsLost', f)}</li>
                    ))}
                  </ul>
                </section>
              )}
              {blocked && (
                <section aria-labelledby="sync-blockers" className="rounded-md border border-danger p-2">
                  <h4 id="sync-blockers" className="flex items-center gap-2 font-semibold text-danger">
                    <AlertTriangle aria-hidden="true" size={14} />
                    {t('sync.export.blockers', {
                      count: preview.blockers.length,
                      formatted: n(preview.blockers.length),
                    })}
                  </h4>
                  <p>{t('sync.export.blockedHint')}</p>
                  <ul className="mt-1 max-h-40 list-disc overflow-auto ps-5">
                    {preview.blockers.slice(0, 200).map((b) => (
                      <li key={`${b.track}|${b.reason}`}>
                        {t('sync.blockerRow', {
                          track: b.track,
                          reason: keyed(t, 'sync.blockers', b.reason),
                        })}
                      </li>
                    ))}
                  </ul>
                  {preview.blockers.length > 200 && (
                    <p className="text-fg-muted text-xs">
                      {t('sync.export.moreBlockers', { n: n(preview.blockers.length - 200) })}
                    </p>
                  )}
                </section>
              )}
            </section>
          )}
          {options.data?.mirror && <p className="text-fg-muted text-xs">{t('sync.export.mirrorOn')}</p>}
          <p className="text-fg-muted text-xs">{t('sync.export.backupNote')}</p>
        </>
      )}

      {phase === 'exporting' && (
        <p role="status" className="text-fg-muted">
          {t('sync.export.exporting')}
        </p>
      )}

      {phase === 'done' && (
        <section aria-labelledby="sync-result" className="flex flex-col gap-2">
          <h3 id="sync-result" className="font-semibold">
            {t('sync.export.result')}
          </h3>
          {report ? (
            <>
              <p role="status" className="flex items-start gap-2">
                {report.rolledBack ? (
                  <AlertTriangle aria-hidden="true" size={14} className="mt-1 shrink-0 text-danger" />
                ) : (
                  <CheckCircle2 aria-hidden="true" size={14} className="mt-1 shrink-0" />
                )}
                <span>
                  {report.rolledBack
                    ? t('sync.export.rolledBack')
                    : report.verify.ok
                      ? t('sync.export.verified')
                      : t('sync.export.notVerified')}
                </span>
              </p>
              {report.verify.mismatches.length > 0 && (
                <ul className="list-disc ps-5">
                  {report.verify.mismatches.map((m) => (
                    <li key={m}>{keyed(t, 'sync.verify', m)}</li>
                  ))}
                </ul>
              )}
              <p className="break-words text-fg-muted">
                {t('sync.export.backupFile', { file: report.backupFile })}
              </p>
              {app === 'rekordbox' && !report.rolledBack && (
                <section aria-labelledby="sync-rb-steps">
                  <h4 id="sync-rb-steps" className="font-semibold">
                    {t('sync.export.rbHeading')}
                  </h4>
                  <ol className="list-decimal ps-5">
                    <li>{t('sync.export.rbStep1')}</li>
                    <li>{t('sync.export.rbStep2')}</li>
                  </ol>
                </section>
              )}
              {report.removeInRekordbox.length > 0 && (
                <section aria-labelledby="sync-rb-remove" className="flex flex-col gap-1">
                  <h4 id="sync-rb-remove" className="font-semibold">
                    {t('sync.export.removeHeading')}
                  </h4>
                  <p>{t('sync.export.removeHint', { n: n(report.removeInRekordbox.length) })}</p>
                  <ul className="max-h-40 list-disc overflow-auto ps-5">
                    {report.removeInRekordbox.map((title, i) => (
                      // biome-ignore lint/suspicious/noArrayIndexKey: titles may repeat; the list is a fixed snapshot
                      <li key={i}>{title}</li>
                    ))}
                  </ul>
                  <div>
                    <Button className={btn} onPress={copyRemoval}>
                      <ClipboardCopy aria-hidden="true" size={14} />
                      {copied ? t('sync.export.copied') : t('sync.export.copy')}
                    </Button>
                  </div>
                </section>
              )}
            </>
          ) : (
            !error && <p role="status">{t('sync.export.done')}</p>
          )}
        </section>
      )}

      {error && (
        <p role="alert" className="flex items-start gap-2 text-danger">
          <AlertTriangle aria-hidden="true" size={14} className="mt-1 shrink-0" />
          <span>{error}</span>
        </p>
      )}

      <div className="flex flex-wrap justify-end gap-2">
        {phase === 'done' ? (
          <Button ref={closeRef} className={primary} onPress={onClose}>
            {t('common.close')}
          </Button>
        ) : (
          <>
            <Button className={btn} onPress={onClose}>
              {t('common.cancel')}
            </Button>
            <Button
              className={btn}
              isDisabled={phase !== 'setup' || target === null || !listsReady || busy}
              onPress={runPreview}
            >
              {busy ? t('sync.import.checking') : t('sync.import.previewButton')}
            </Button>
            <Button
              className={primary}
              isDisabled={!canExport}
              onPress={run}
              aria-keyshortcuts="Control+Enter Meta+Enter"
            >
              <PrimaryLabel>{t('sync.export.run')}</PrimaryLabel>
            </Button>
          </>
        )}
      </div>
    </div>
  );
}
