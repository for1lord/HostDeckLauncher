import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    // Превью в облаке открывается через внешний хост, поэтому не режем его по host-заголовку.
    allowedHosts: true,
    watch: {
      ignored: ['**/src-tauri/**'],
    },
  },
});
