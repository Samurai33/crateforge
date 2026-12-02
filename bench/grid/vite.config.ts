import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

// The grid lives in ../../src and resolves react from the root node_modules; dedupe guarantees
// a single React copy next to the bench's own.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: { port: 1421, strictPort: true, fs: { allow: ['../..'] } },
  resolve: { dedupe: ['react', 'react-dom'] },
  // Same targets as the app (WKWebView on macOS 11 is Safari 14-class).
  build: { target: ['es2022', 'safari15'], sourcemap: false, chunkSizeWarningLimit: 900 },
});
