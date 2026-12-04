import { defineConfig, devices } from '@playwright/test';

const PORT = 1421;

// Release gate steps 5, 7 and 8 (docs/TESTING.md): the real UI over a mocked Tauri backend, in
// Chromium and in WebKit (the engine WKWebView and WebKitGTK ship).
export default defineConfig({
  testDir: 'e2e',
  fullyParallel: false,
  workers: 1,
  // The first page load after a cold Vite cache waits for dependency pre-bundling.
  timeout: 90_000,
  retries: 0,
  reporter: [['list']],
  use: {
    baseURL: `http://localhost:${PORT}`,
    trace: 'retain-on-failure',
    // Locators use English accessible names.
    locale: 'en-US',
  },
  projects: [
    { name: 'chromium', use: { ...devices['Desktop Chrome'] } },
    { name: 'webkit', use: { ...devices['Desktop Safari'] } },
  ],
  webServer: {
    command: `pnpm exec vite --mode e2e --config e2e/vite.config.ts --port ${PORT} --strictPort`,
    url: `http://localhost:${PORT}`,
    reuseExistingServer: false,
    timeout: 60_000,
  },
});
