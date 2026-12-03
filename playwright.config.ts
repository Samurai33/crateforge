import { defineConfig, devices } from '@playwright/test';

const PORT = 1421;

// Release gate step 5 (docs/TESTING.md): the real UI in Chromium over a mocked Tauri backend.
export default defineConfig({
  testDir: 'e2e',
  fullyParallel: false,
  workers: 1,
  // The first page load after a cold Vite cache waits for dependency pre-bundling.
  timeout: 90_000,
  retries: 0,
  reporter: [['list']],
  use: {
    ...devices['Desktop Chrome'],
    baseURL: `http://localhost:${PORT}`,
    trace: 'retain-on-failure',
    // Locators use English accessible names.
    locale: 'en-US',
  },
  webServer: {
    command: `pnpm exec vite --mode e2e --config e2e/vite.config.ts --port ${PORT} --strictPort`,
    url: `http://localhost:${PORT}`,
    reuseExistingServer: false,
    timeout: 60_000,
  },
});
