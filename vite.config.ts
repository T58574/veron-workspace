import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';

// https://vitejs.dev/config/
export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: '0.0.0.0', // Allow local network access
  },
  build: {
    target: 'esnext',
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.includes('@xterm')) {
            return 'xterm';
          }
          if (id.includes('@codemirror') || id.includes('@lezer')) {
            return 'codemirror';
          }
          if (id.includes('react') || id.includes('lucide-react')) {
            return 'vendor';
          }
        },
      },
    },
  },
  test: {
    // The unit tests target the pure helpers, which need no DOM.
    environment: 'node',
    include: ['src/**/*.test.ts', 'src/**/*.test.tsx'],
  },
});
