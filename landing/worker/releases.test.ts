// landing Worker の配布と回数計測のテスト（Issue #211 / #202）。
// 実行: npm --prefix landing run test:worker（Node 22.18 以降は TypeScript をそのまま読む）。
import { afterEach, beforeEach, test } from "node:test";
import assert from "node:assert/strict";
import worker from "./index.ts";

type Point = { blobs?: string[]; doubles?: number[]; indexes?: string[] };

const MANIFEST = JSON.stringify({ version: "0.9.0", platforms: {} });

function bucket(files: Record<string, string>) {
  const obj = (key: string) => {
    const text = files[key];
    if (text === undefined) return null;
    return {
      size: new TextEncoder().encode(text).length,
      httpEtag: `"etag-${key}"`,
      body: new Response(text).body!,
      text: async () => text,
    };
  };
  return {
    gets: [] as string[],
    async get(key: string) {
      this.gets.push(key);
      return obj(key);
    },
    async head(key: string) {
      const o = obj(key);
      return o && { size: o.size, httpEtag: o.httpEtag };
    },
  };
}

function env(files: Record<string, string> | null, points: Point[] = [], usageThrows = false) {
  return {
    ASSETS: { fetch: async () => new Response("asset", { status: 404 }) },
    RELEASES: files ? bucket(files) : undefined,
    USAGE: {
      writeDataPoint(p: Point) {
        if (usageThrows) throw new Error("analytics down");
        points.push(p);
      },
    },
    SLACK_CLIENT_ID: "",
    SLACK_CLIENT_SECRET: "",
    NOTION_CLIENT_ID: "",
    NOTION_CLIENT_SECRET: "",
  };
}

const BROWSER_UA =
  "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";

function req(path: string, init: RequestInit = {}) {
  return new Request(`https://mojiroku.com${path}`, {
    ...init,
    headers: {
      "user-agent": BROWSER_UA,
      "cf-connecting-ip": "203.0.113.7",
      ...(init.headers as Record<string, string> | undefined),
    },
  });
}

// GitHub へのフォールバック用 fetch を差し替える。
const realFetch = globalThis.fetch;
let githubCalls: string[] = [];
let githubStatus = 200;
beforeEach(() => {
  githubCalls = [];
  githubStatus = 200;
  globalThis.fetch = (async (input: RequestInfo | URL) => {
    githubCalls.push(String(input));
    return new Response(githubStatus === 200 ? '{"version":"0.8.0"}' : "nope", {
      status: githubStatus,
    });
  }) as typeof fetch;
});
afterEach(() => {
  globalThis.fetch = realFetch;
});

test("release file is streamed from R2 with its headers", async () => {
  const e = env({ "v0.9.0/mojiroku-macos-aarch64.dmg": "DMGDATA" });
  const r = await worker.fetch(req("/releases/v0.9.0/mojiroku-macos-aarch64.dmg"), e);
  assert.equal(r.status, 200);
  assert.equal(await r.text(), "DMGDATA");
  assert.equal(r.headers.get("content-type"), "application/x-apple-diskimage");
  assert.equal(r.headers.get("content-length"), "7");
  assert.equal(r.headers.get("etag"), '"etag-v0.9.0/mojiroku-macos-aarch64.dmg"');
  assert.match(r.headers.get("cache-control")!, /immutable/);
});

test("HEAD answers without a body", async () => {
  const e = env({ "v0.9.0/mojiroku-macos-aarch64.app.tar.gz": "TARDATA1" });
  const r = await worker.fetch(
    req("/releases/v0.9.0/mojiroku-macos-aarch64.app.tar.gz", { method: "HEAD" }),
    e,
  );
  assert.equal(r.status, 200);
  assert.equal(r.headers.get("content-type"), "application/gzip");
  assert.equal(r.headers.get("content-length"), "8");
  assert.equal(r.body, null);
});

test("unknown names and missing versions are 404, with no listing", async () => {
  const e = env({ "v0.9.0/mojiroku-macos-aarch64.dmg": "DMGDATA", "latest.json": MANIFEST });
  for (const path of [
    "/releases/v0.9.1/mojiroku-macos-aarch64.dmg", // 版が無い
    "/releases/v0.9.0/other.zip", // 許可していない名前
    "/releases/latest.json", // バケット直下は見せない
    "/releases/v0.9.0/",
    "/releases/",
  ]) {
    const r = await worker.fetch(req(path), e);
    assert.equal(r.status, 404, path);
  }
});

test("/download redirects to the R2 copy of the latest .dmg", async () => {
  const e = env({ "latest.json": MANIFEST, "v0.9.0/mojiroku-macos-aarch64.dmg": "DMGDATA" });
  const r = await worker.fetch(req("/download"), e);
  assert.equal(r.status, 302);
  assert.equal(
    r.headers.get("location"),
    "https://mojiroku.com/releases/v0.9.0/mojiroku-macos-aarch64.dmg",
  );
  assert.equal(githubCalls.length, 0);
});

test("/download falls back to GitHub Releases until R2 has the release", async () => {
  for (const files of [null, {}, { "latest.json": MANIFEST }]) {
    const r = await worker.fetch(req("/download"), env(files));
    assert.equal(r.status, 302);
    assert.equal(
      r.headers.get("location"),
      "https://github.com/daichi-hotta/mojiroku-releases/releases/latest/download/mojiroku-macos-aarch64.dmg",
    );
  }
});

test("update manifest comes from R2 when it is there", async () => {
  const r = await worker.fetch(req("/updater/latest.json"), env({ "latest.json": MANIFEST }));
  assert.equal(r.status, 200);
  assert.equal(await r.text(), MANIFEST);
  assert.equal(r.headers.get("cache-control"), "public, max-age=300");
  assert.equal(githubCalls.length, 0);
});

test("update manifest falls back to GitHub, and is 503 when neither has it", async () => {
  const ok = await worker.fetch(req("/updater/latest.json"), env({}));
  assert.equal(ok.status, 200);
  assert.equal(await ok.text(), '{"version":"0.8.0"}');
  assert.equal(githubCalls.length, 1);

  // 壊れた latest.json は使わない。
  const bad = await worker.fetch(req("/updater/latest.json"), env({ "latest.json": "{oops" }));
  assert.equal(bad.status, 200);

  githubStatus = 404;
  const missing = await worker.fetch(req("/updater/latest.json"), env({}));
  assert.equal(missing.status, 503);
});

test("each request writes one data point with no IP, user agent or ID", async () => {
  const points: Point[] = [];
  const e = env(
    { "latest.json": MANIFEST, "v0.9.0/mojiroku-macos-aarch64.dmg": "DMGDATA" },
    points,
  );
  await worker.fetch(
    req("/updater/latest.json?v=0.9.0&target=darwin&arch=aarch64", {
      headers: { "user-agent": "tauri-plugin-updater/2" },
    }),
    e,
  );
  await worker.fetch(req("/updater/latest.json"), e); // 旧版（クエリなし）
  await worker.fetch(req("/updater/latest.json?v=" + "x".repeat(40)), e); // 識別子の持ち込み
  await worker.fetch(req("/download"), e);
  await worker.fetch(req("/download", { headers: { "user-agent": "curl/8.7.1" } }), e);
  await worker.fetch(req("/releases/v0.9.0/mojiroku-macos-aarch64.dmg"), e);
  await worker.fetch(req("/releases/v0.9.0/mojiroku-macos-aarch64.dmg", { method: "HEAD" }), e);

  assert.deepEqual(
    points.map((p) => p.blobs),
    [
      ["update_check", "0.9.0", "darwin", "aarch64", "0"],
      ["update_check", "unknown", "unknown", "unknown", "0"],
      ["update_check", "other", "unknown", "unknown", "0"],
      ["download", "unknown", "unknown", "unknown", "0"],
      ["download", "unknown", "unknown", "unknown", "1"],
      ["dmg_file", "0.9.0", "unknown", "unknown", "0"],
    ],
  );
  const written = JSON.stringify(points);
  assert.ok(!written.includes("203.0.113.7"));
  assert.ok(!written.includes("Mozilla"));
  assert.ok(!written.includes("curl"));
  assert.ok(points.every((p) => p.doubles === undefined));
});

test("the workflows' own manifest checks are answered but not counted", async () => {
  const points: Point[] = [];
  const e = env({ "latest.json": MANIFEST }, points);
  for (const v of ["deploy-check", "release-check"]) {
    const r = await worker.fetch(req(`/updater/latest.json?v=${v}`), e);
    assert.equal(r.status, 200);
    assert.equal(await r.text(), MANIFEST);
  }
  assert.deepEqual(points, []);
});

test("a failed write does not change any response", async () => {
  const files = { "latest.json": MANIFEST, "v0.9.0/mojiroku-macos-aarch64.dmg": "DMGDATA" };
  const manifest = await worker.fetch(req("/updater/latest.json"), env(files, [], true));
  assert.equal(manifest.status, 200);
  assert.equal(await manifest.text(), MANIFEST);
  const dl = await worker.fetch(req("/download"), env(files, [], true));
  assert.equal(dl.status, 302);
  const file = await worker.fetch(
    req("/releases/v0.9.0/mojiroku-macos-aarch64.dmg"),
    env(files, [], true),
  );
  assert.equal(file.status, 200);
  assert.equal(await file.text(), "DMGDATA");
});

test("other paths still go to the static assets", async () => {
  const r = await worker.fetch(req("/privacy/"), env({}));
  assert.equal(await r.text(), "asset");
});
