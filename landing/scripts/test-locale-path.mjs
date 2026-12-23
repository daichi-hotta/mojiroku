// Check locale paths against sitemap and hreflang.
import { localePaths, counterpartPath } from "../src/lib/locale-path.js";
import { readFileSync } from "node:fs";

let bad = 0;
const eq = (got, want, why) => {
  const ok = JSON.stringify(got) === JSON.stringify(want);
  if (!ok) bad++;
  console.log(`  ${ok ? "ok  " : "FAIL"} ${why}\n       got=${JSON.stringify(got)}`);
};

eq(localePaths("/"), { ja: "/", en: "/en/" }, "Japanese home");
eq(localePaths("/en/"), { ja: "/", en: "/en/" }, "English home");
eq(localePaths("/privacy"), { ja: "/privacy", en: "/en/privacy" }, "Japanese subpage");
eq(localePaths("/en/privacy"), { ja: "/privacy", en: "/en/privacy" }, "English subpage");
eq(localePaths("/english-notes"), { ja: "/english-notes", en: "/en/english-notes" },
   "rejects longer words starting with /en as locale prefixes");
eq(counterpartPath("/privacy", "en"), "/en/privacy", "switch ja→en");
eq(counterpartPath("/en/privacy", "ja"), "/privacy", "switch en→ja");

// Verify sitemap pairs match the helper.
const src = readFileSync(new URL("../src/pages/sitemap.xml.ts", import.meta.url), "utf8");
const pairs = [...src.matchAll(/ja:\s*"([^"]+)",\s*\n?\s*en:\s*"([^"]+)"/g)];
if (!pairs.length) {
  console.log("  FAIL cannot read sitemap PAGE_PAIRS");
  bad++;
}
for (const [, ja, en] of pairs) {
  const got = localePaths(ja);
  const ok = got.ja === ja && got.en === en;
  if (!ok) bad++;
  console.log(`  ${ok ? "ok  " : "FAIL"} sitemap pair ${ja} ⇔ ${en}`);
}

process.exit(bad ? 1 : 0);
