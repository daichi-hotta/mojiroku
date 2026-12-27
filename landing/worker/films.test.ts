// Test the byte ranges that Safari needs to play the films.
import { test } from "node:test";
import assert from "node:assert/strict";
import worker from "./index.ts";

const FILM = "/_astro/meeting-wide.Ab12Cd34.mp4";
const BYTES = "0123456789";
const ETAG = '"film"';

function env(seen: Request[] = []) {
  return {
    ASSETS: {
      async fetch(request: Request) {
        seen.push(request);
        if (new URL(request.url).pathname !== FILM) return new Response("missing", { status: 404 });
        return new Response(BYTES, { headers: { "content-type": "video/mp4", etag: ETAG } });
      },
    },
    SLACK_CLIENT_ID: "",
    SLACK_CLIENT_SECRET: "",
    NOTION_CLIENT_ID: "",
    NOTION_CLIENT_SECRET: "",
  };
}

const get = (headers: Record<string, string> = {}, path = FILM, method = "GET", seen: Request[] = []) =>
  worker.fetch(new Request(`https://mojiroku.com${path}`, { method, headers }), env(seen) as never);

test("a film without a range is sent whole and may be cached for good", async () => {
  const res = await get();
  assert.equal(res.status, 200);
  assert.equal(await res.text(), BYTES);
  assert.equal(res.headers.get("accept-ranges"), "bytes");
  assert.match(res.headers.get("cache-control") ?? "", /immutable/);
});

for (const [range, body, contentRange] of [
  ["bytes=0-1", "01", "bytes 0-1/10"],
  ["bytes=4-", "456789", "bytes 4-9/10"],
  ["bytes=-3", "789", "bytes 7-9/10"],
  ["bytes=8-99", "89", "bytes 8-9/10"],
  ["bytes=-99", BYTES, "bytes 0-9/10"],
]) {
  test(`${range} is answered with 206`, async () => {
    const res = await get({ range });
    assert.equal(res.status, 206);
    assert.equal(res.headers.get("content-range"), contentRange);
    assert.equal(res.headers.get("content-length"), String(body.length));
    assert.equal(await res.text(), body);
  });
}

test("a range after the end is refused with the size", async () => {
  for (const range of ["bytes=10-", "bytes=-0"]) {
    const res = await get({ range });
    assert.equal(res.status, 416);
    assert.equal(res.headers.get("content-range"), "bytes */10");
  }
});

test("a range that is malformed, turned around or in several parts gets the whole film", async () => {
  for (const range of ["bytes=5-2", "bytes=0-1,4-5", "bytes=-", "lines=0-1"]) {
    const res = await get({ range });
    assert.equal(res.status, 200, range);
    assert.equal(await res.text(), BYTES);
  }
});

test("a range of another version gets the whole film", async () => {
  assert.equal((await get({ range: "bytes=4-", "if-range": '"older"' })).status, 200);
  assert.equal((await get({ range: "bytes=4-", "if-range": ETAG })).status, 206);
});

test("the visitor's own headers do not reach the static assets", async () => {
  const seen: Request[] = [];
  await get({ range: "bytes=0-1", "if-none-match": ETAG }, FILM, "GET", seen);
  assert.equal(seen[0].headers.get("range"), null);
  assert.equal(seen[0].headers.get("if-none-match"), null);
});

test("HEAD has the headers but no body, and other methods are refused", async () => {
  const head = await get({ range: "bytes=0-1" }, FILM, "HEAD");
  assert.equal(head.status, 206);
  assert.equal(head.headers.get("content-length"), "2");
  assert.equal(await head.text(), "");
  assert.equal((await get({}, FILM, "POST")).status, 405);
});

test("a film that does not exist stays a 404", async () => {
  assert.equal((await get({}, "/_astro/other.12345678.mp4")).status, 404);
});
