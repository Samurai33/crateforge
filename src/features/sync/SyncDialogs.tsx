import { ExportDialog } from './ExportDialog';
import { ImportDialog } from './ImportDialog';
import { OptionsDialog } from './OptionsDialog';
import { WelcomeGuide } from './WelcomeGuide';

/** All sync dialogs, mounted once in the app shell. */
export function SyncDialogs() {
  return (
    <>
      <ImportDialog />
      <ExportDialog />
      <OptionsDialog />
      <WelcomeGuide />
    </>
  );
}
