import type { DjApp } from '../../bindings';

export type {
  Blocker,
  DjApp,
  ExportPreview_Serialize as ExportPreview,
  ExportReport,
  ImportOptions,
  ImportReport,
  OpenedSource_Serialize as OpenedSource,
  PlanSummary,
  SourceKind,
  Support,
  SyncOptions,
  TargetInfo_Serialize as TargetInfo,
  VerifyReport,
} from '../../bindings';

/** Apps CrateForge can write to. */
export type ExportApp = Extract<DjApp, 'rekordbox' | 'traktor' | 'serato'>;
/** What a card or palette entry imports: a DJ app or a playlist file (UI-only id for M3U). */
export type ImportApp = Extract<DjApp, 'rekordbox' | 'traktor' | 'serato' | 'apple_music'> | 'm3u';
