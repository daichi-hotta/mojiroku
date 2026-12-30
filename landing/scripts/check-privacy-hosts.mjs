// Check privacy disclosures against network destinations in the source.
//
// Catch new destinations missing from the policy before publication.
//
// Run node scripts/check-privacy-hosts.mjs from landing/. Add new destinations to privacy-policy.ts
// first.
//
// Only hostnames are checked. Review payloads separately. On August 29, 2026, the policy mentioned
// update checks but missed OAuth tokens passing through the same host.
import { readFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, "..", "..");

// Explain each exclusion. Browser links can also send data. Earlier chat URLs included transcripts
// and needed disclosure.
const NOT_EGRESS = new Set([
  "tauri.app", // Documentation URL in source comments
  "example.com", // Reserved for examples (RFC 2606), used in tests
  "evil.example.com", // Fake URL validation host
  "relay.example.com", // Test host for --relay. Users supply the actual destination.
  "schema.tauri.app", // Address of the JSON schema in tauri.conf.json, for editors
]);

// Hosts in the test events of the calendar code. The app looks for them in an event and never opens
// them. Anywhere else, such as behind a Join button, they count as destinations.
const CALENDAR_TESTS = "crates/mojiroku-core/src/calendar/";
const CALENDAR_TEST_HOSTS = new Set([
  "meet.google.com",
  "teams.live.com",
  "webex.com",
  "x.Zoom.us",
  "zoom.us",
]);

function die(msg) {
  console.error(msg);
  process.exit(1);
}

/**
 * Collect HTTPS hosts from source.
 *
 * Only grep status 1 means no matches. Propagate errors.
 */
function hostsIn(paths) {
  const out = new Set();
  for (const p of paths) {
    let text = "";
    try {
      text = execFileSync("grep", ["-roHE", "https://[a-zA-Z0-9._/-]+", p], {
        cwd: repo,
        encoding: "utf8",
      });
    } catch (err) {
      if (err && err.status === 1) continue; // No matches.
      die(
        `Failed to scan destinations in ${p}: ${err?.message ?? err}\n` +
          "Stopping the build because the scan did not complete.",
      );
    }
    for (const line of text.split("\n")) {
      const m = /^(.*?):https:\/\/([^/"]+)/.exec(line.trim());
      if (!m) continue;
      if (m[1].startsWith(CALENDAR_TESTS) && CALENDAR_TEST_HOSTS.has(m[2])) continue;
      out.add(m[2]);
    }
  }
  return out;
}

const found = hostsIn(["crates", "src-tauri/src", "src-tauri/tauri.conf.json", "frontend/src"]);
for (const h of NOT_EGRESS) found.delete(h);

// A valid scan always finds hosts. Treat zero as failure.
if (found.size === 0) {
  die(
    "No destinations found. Check the source paths and regular expression.\n" +
      "Stopping the build because the scan did not complete.",
  );
}

const policy = readFileSync(resolve(here, "..", "src/copy/privacy-policy.ts"), "utf8");

/**
 * Read only host fields in each locale.
 *
 * Ignore comments and check each language separately.
 */
function hostsInBlock(startMarker, endMarker) {
  const from = policy.indexOf(startMarker);
  const to = policy.indexOf(endMarker);
  if (from < 0 || to < 0 || to <= from) {
    console.error(`Missing ${startMarker} in privacy-policy.ts`);
    process.exit(1);
  }
  const block = policy.slice(from, to);
  const out = new Set();
  for (const m of block.matchAll(/^\s*host:\s*"([^"]+)"/gm)) {
    // Split multiple hosts in a single row.
    for (const h of m[1].split("/")) out.add(h.trim());
  }
  return out;
}

const inJa = hostsInBlock("export const ja", "export const en");
const inEn = hostsInBlock("export const en", "const dict");

const missing = [...found]
  .map((h) => ({ h, ja: inJa.has(h), en: inEn.has(h) }))
  .filter((r) => !r.ja || !r.en)
  .sort((a, b) => a.h.localeCompare(b.h));

if (missing.length) {
  console.error(
    "The privacy policy is missing these destinations:\n" +
      missing
        .map((r) => `  - ${r.h} (ja=${r.ja ? "listed" : "missing"} / en=${r.en ? "listed" : "missing"})`)
        .join("\n") +
      "\n\nAdd them to egress.rows in both locales in landing/src/copy/privacy-policy.ts." +
      "\nFor non-network references, document an exception in NOT_EGRESS in scripts/check-privacy-hosts.mjs.",
  );
  process.exit(1);
}

console.log(
  `ok  Both locale tables list all ${found.size} destinations` +
    ` (rows: ja=${inJa.size} / en=${inEn.size})`,
);
