import { defineConfig } from 'vite';
import path from 'path';

export default defineConfig({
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
