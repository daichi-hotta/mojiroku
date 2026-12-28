// @ts-check
import { defineConfig } from 'astro/config';
import tailwindcss from '@tailwindcss/vite';

// Static Astro site at mojiroku.com. Every page is complete without its client scripts: the films and
// movement of the home page (src/motion) and the count of ?ref= links (src/lib/ref.ts). The Worker
// handles downloads, updater routes, the films and the counts.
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
    // The changelog reads docs/release-notes, outside landing/. Only the dev server needs this.
    server: { fs: { allow: [".."] } },
  },
});
