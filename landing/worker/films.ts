// Answer byte ranges for the films on the home page.
//
// Static assets answer every request with the whole file and status 200. Safari asks for the first
// two bytes of a video and does not play it without a 206 response, so the films pass through here.
interface Assets {
  ASSETS: { fetch: (request: Request) => Promise<Response> };
}

/** Films carry a hash of their content in the name, like every file of the Astro build. */
export const FILM_FILE = /^\/_astro\/[^/]+\.mp4$/;

type Range = { start: number; end: number };

/** Parse a single range. Null means that the whole file is the right answer. */
function parseRange(header: string | null, size: number): Range | "unsatisfiable" | null {
  const match = /^bytes=(\d*)-(\d*)$/.exec(header?.trim() ?? "");
  if (!match || (!match[1] && !match[2])) return null;
  if (!match[1]) {
    const last = Number(match[2]);
    return last === 0 ? "unsatisfiable" : { start: Math.max(0, size - last), end: size - 1 };
  }
  const start = Number(match[1]);
  const end = match[2] ? Math.min(Number(match[2]), size - 1) : size - 1;
  if (start >= size) return "unsatisfiable";
  return end < start ? null : { start, end };
}

export async function filmFile(request: Request, env: Assets): Promise<Response> {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return new Response("method not allowed", { status: 405, headers: { allow: "GET, HEAD" } });
  }
  // Ask for the plain file. With the visitor's own headers this could be a 304 without a body.
  const asset = await env.ASSETS.fetch(new Request(request.url));
  if (asset.status !== 200) return asset;

  // The films are a few MB at most, so one fits in memory.
  const file = await asset.arrayBuffer();
  const headers = new Headers({
    "accept-ranges": "bytes",
    "cache-control": "public, max-age=31536000, immutable",
    "content-type": "video/mp4",
  });
  const etag = asset.headers.get("etag");
  if (etag) headers.set("etag", etag);

  const answer = (status: number, body: ArrayBuffer) => {
    headers.set("content-length", String(body.byteLength));
    return new Response(request.method === "HEAD" ? null : body, { status, headers });
  };
  // A range of an older version must not be joined with this one.
  const ifRange = request.headers.get("if-range");
  const range = ifRange && ifRange !== etag ? null : parseRange(request.headers.get("range"), file.byteLength);
  if (range === "unsatisfiable") {
    return new Response(null, { status: 416, headers: { "content-range": `bytes */${file.byteLength}` } });
  }
  if (!range) return answer(200, file);
  headers.set("content-range", `bytes ${range.start}-${range.end}/${file.byteLength}`);
  return answer(206, file.slice(range.start, range.end + 1));
}
