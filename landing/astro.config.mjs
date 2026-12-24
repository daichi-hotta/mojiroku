// @ts-check
import { defineConfig } from 'astro/config';
import tailwindcss from '@tailwindcss/vite';

// Static Astro site at mojiroku.com. Only the home page has a client script (src/motion), and it is
// complete without one. The Worker handles downloads, updater routes and the films.
export default defineConfig({
  site: 'https://mojiroku.com',
  i18n: {
    // Keep Japanese routes unprefixed. Shipped apps rely on /download,
    // /updater/latest.json and /oauth/* at the site root.
    locales: ['ja', 'en'],
    defaultLocale: 'ja',
    routing: { prefixDefaultLocale: false },
  },
  vite: {
    plugins: [tailwindcss()],
  },
});
