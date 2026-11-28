import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  // RAC + React in one chunk is ~600 kB; deliberate limit for the spike, not an ignored warning.
  build: { target: 'es2022', chunkSizeWarningLimit: 900 },
});
