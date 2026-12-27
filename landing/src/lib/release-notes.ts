// Release notes for the changelog pages.
//
// The English text is docs/release-notes/v*.md, the same files that become the body of the GitHub
// release. The Japanese text and the release date are in docs/release-notes/ja/. The build fails when
// a version misses its Japanese file or its date, so a release cannot ship half a changelog.
import type { MarkdownInstance } from "astro";
import type { Locale } from "../copy";

export interface Release {
  /** "0.13.0" */
  version: string;
  /** "2026-12-27" */
  date: string;
  html: string;
}

type Notes = MarkdownInstance<{ date?: unknown }>;

const english = import.meta.glob<Notes>("../../../docs/release-notes/v*.md", { eager: true });
const japanese = import.meta.glob<Notes>("../../../docs/release-notes/ja/v*.md", { eager: true });

function byVersion(files: Record<string, Notes>): Map<string, Notes> {
  return new Map(
    Object.entries(files).map(([path, notes]) => {
      const version = path.match(/\/v(\d+\.\d+\.\d+)\.md$/)?.[1];
      if (!version) throw new Error(`Release notes need a name like v1.2.3.md: ${path}`);
      return [version, notes];
    }),
  );
}

/** Newest version first. */
function compareVersions(a: string, b: string): number {
  const [x, y] = [a, b].map((v) => v.split(".").map(Number));
  return y[0] - x[0] || y[1] - x[1] || y[2] - x[2];
}

/** YAML reads an unquoted date as midnight UTC, and Astro hands it over as "2026-12-27T00:00:00.000Z". */
function isoDate(value: unknown, version: string): string {
  const text = value instanceof Date ? value.toISOString() : String(value ?? "");
  const date = text.replace(/T00:00:00(\.000)?Z$/, "");
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) {
    throw new Error(`docs/release-notes/ja/v${version}.md needs a date such as 2026-12-27`);
  }
  return date;
}

export async function getReleases(locale: Locale): Promise<Release[]> {
  const en = byVersion(english);
  const ja = byVersion(japanese);
  if (en.size === 0) throw new Error("No release notes found in docs/release-notes");
  for (const version of ja.keys()) {
    if (!en.has(version)) throw new Error(`docs/release-notes/v${version}.md is missing`);
  }

  return Promise.all(
    [...en.keys()].sort(compareVersions).map(async (version) => {
      const translated = ja.get(version);
      if (!translated) throw new Error(`docs/release-notes/ja/v${version}.md is missing`);
      const source = locale === "en" ? en.get(version)! : translated;
      // The page has its own heading for each version.
      const html = (await source.compiledContent()).replace(/<h1[^>]*>.*?<\/h1>/s, "");
      return { version, date: isoDate(translated.frontmatter.date, version), html };
    }),
  );
}

/** "2026年12月27日" or "December 27, 2026". */
export function formatDate(date: string, locale: Locale): string {
  return new Intl.DateTimeFormat(locale === "en" ? "en-US" : "ja-JP", {
    dateStyle: "long",
    timeZone: "UTC",
  }).format(new Date(`${date}T00:00:00Z`));
}
