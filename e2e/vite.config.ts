import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig, type Plugin } from 'vite';

/** Puts the fake IPC layer first in <head>, so it exists before `src/main.tsx` runs. */
function injectMock(): Plugin {
  return {
    name: 'e2e-inject-mock',
    apply: 'serve',
    transformIndexHtml: () => [
      { tag: 'script', attrs: { type: 'module', src: '/e2e/mock/install.ts' }, injectTo: 'head-prepend' },
    ],
  };
}

// Dev server for the Playwright smoke test (`pnpm e2e`): the real UI over a mocked backend.
export default defineConfig({
  plugins: [react(), tailwindcss(), injectMock()],
  clearScreen: false,
  server: { port: 1421, strictPort: true },
  envPrefix: ['VITE_'],
  // The mock is injected into the HTML by a plugin, so the dependency scan can't see its imports:
  // without this entry Vite discovers them on the first page load and reloads it mid-test.
  optimizeDeps: { entries: ['index.html', 'e2e/mock/install.ts'] },
});
