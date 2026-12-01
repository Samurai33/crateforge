import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

// Tauri expects a fixed port and no screen clearing (so Rust errors stay visible).
export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ['**/src-tauri/**', '**/crates/**'] } },
  envPrefix: ['VITE_'],
  build: {
    // WKWebView on macOS 11 is Safari 14-class; Baseline-widely-available only (UX.md, ADR-0001).
    target: ['es2022', 'safari15'],
    sourcemap: false,
    // Desktop app loading from local disk: one ~600 kB chunk (React + React Aria) costs nothing
    // at runtime, so the default 500 kB web budget is raised deliberately (QUALITY.md).
    chunkSizeWarningLimit: 900,
  },
});
