/**
 * Installs the fake Tauri IPC before the app boots. Only the e2e dev server injects this file
 * (see e2e/vite.config.ts); the production bundle never imports anything from e2e/.
 */
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';

import { Backend } from './backend';

declare global {
  interface Window {
    __E2E__: { calls: { cmd: string; args: unknown }[]; backend: Backend };
  }
}

const backend = new Backend((event, payload) => {
  const internals = (
    window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a: unknown) => unknown } }
  ).__TAURI_INTERNALS__;
  void internals.invoke('plugin:event|emit', { event, payload });
});
const calls: { cmd: string; args: unknown }[] = [];
window.__E2E__ = { calls, backend };

mockWindows('main');
mockIPC(
  (cmd, args) => {
    calls.push({ cmd, args });
    return backend.handle(cmd, (args ?? {}) as Record<string, unknown>);
  },
  { shouldMockEvents: true },
);
