import { defineConfig } from 'vite';
import path from 'path';

export default defineConfig({
  build: {
    rollupOptions: {
      input: {
        main: path.resolve(import.meta.dirname, 'index.html'),
        fractal: path.resolve(import.meta.dirname, 'fractal.html'),
      },
    },
  },
  server: {
    fs: {
      // Allow serving files from the pkg directory which is outside the project root
      allow: [
        '.',
        '../../pkg'
      ]
    }
  }
});
