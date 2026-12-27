// Generate sitemap.xml at build time.
//
// Replace the manually maintained public sitemap.
//
// Preserve URLs, hreflang, priority and change frequency.
import type { APIRoute } from "astro";

/** Use build date because deployments follow content changes. */
const LASTMOD = new Date().toISOString().slice(0, 10);

/**
 * Match the routes in astro.config.mjs.
 */
const PAGE_PAIRS = [
  { ja: "/", en: "/en/", priority: "1.0", enPriority: "0.9", changefreq: "weekly" },
  {
    ja: "/use-cases/",
    en: "/en/use-cases/",
    priority: "0.6",
    enPriority: "0.6",
    changefreq: "monthly",
  },
  {
    ja: "/use-cases/seminar/",
    en: "/en/use-cases/seminar/",
    priority: "0.8",
    enPriority: "0.8",
    changefreq: "monthly",
  },
  {
    ja: "/use-cases/interview/",
    en: "/en/use-cases/interview/",
    priority: "0.8",
    enPriority: "0.8",
    changefreq: "monthly",
  },
  {
    ja: "/use-cases/lecture/",
    en: "/en/use-cases/lecture/",
    priority: "0.8",
    enPriority: "0.8",
    changefreq: "monthly",
  },
  {
    ja: "/open-source/",
    en: "/en/open-source/",
    priority: "0.6",
    enPriority: "0.6",
    changefreq: "monthly",
  },
  {
    ja: "/changelog/",
    en: "/en/changelog/",
    priority: "0.5",
    enPriority: "0.5",
    changefreq: "weekly",
  },
  {
    ja: "/privacy/",
    en: "/en/privacy/",
    priority: "0.3",
    enPriority: "0.3",
    changefreq: "yearly",
  },
] as const;

const FALLBACK_ORIGIN = "https://mojiroku.com";

export const GET: APIRoute = ({ site }) => {
  const origin = (site ?? new URL(FALLBACK_ORIGIN)).origin;

  // Emit ja, en and x-default for each pair.
  const alternatesFor = (pair: (typeof PAGE_PAIRS)[number]) =>
    [
      `<xhtml:link rel="alternate" hreflang="ja" href="${origin}${pair.ja}"/>`,
      `<xhtml:link rel="alternate" hreflang="en" href="${origin}${pair.en}"/>`,
      `<xhtml:link rel="alternate" hreflang="x-default" href="${origin}${pair.ja}"/>`,
    ]
      .map((l) => `    ${l}`)
      .join("\n");

  const entry = (path: string, priority: string, pair: (typeof PAGE_PAIRS)[number]) =>
    `  <url>
    <loc>${origin}${path}</loc>
    <lastmod>${LASTMOD}</lastmod>
    <changefreq>${pair.changefreq}</changefreq>
    <priority>${priority}</priority>
${alternatesFor(pair)}
  </url>`;

  const urls = PAGE_PAIRS.flatMap((p) => [
    entry(p.ja, p.priority, p),
    entry(p.en, p.enPriority, p),
  ]).join("\n");

  const xml = `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"
        xmlns:xhtml="http://www.w3.org/1999/xhtml">
${urls}
</urlset>
`;

  return new Response(xml, {
    headers: { "Content-Type": "application/xml; charset=utf-8" },
  });
};
