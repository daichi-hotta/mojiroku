// Release delivery and usage counts on mojiroku.com.
//
// Store immutable DMGs and updater archives in mojiroku-releases/v{VERSION}/. Replace latest.json
// last. Use GitHub until CI publishes the first manifest. Count checks and downloads via USAGE in
// mojiroku_usage with only event, version, OS, architecture, bot flag and the name of the link
// (ADR-0075). Never write IP addresses, user agents or identifiers.
//
// Keep delivery independent of the Worker entry point for testing.

/** Minimal R2 interface. */
export interface R2Object {
  size: number;
  httpEtag: string;
}
export interface R2ObjectBody extends R2Object {
  body: ReadableStream;
  text(): Promise<string>;
}
export interface R2Bucket {
  get(key: string): Promise<R2ObjectBody | null>;
  head(key: string): Promise<R2Object | null>;
}
/** Analytics Engine write interface. */
export interface AnalyticsEngineDataset {
  writeDataPoint(point: { blobs?: string[]; doubles?: number[]; indexes?: string[] }): void;
}

export interface ReleaseEnv {
  /** Optional R2 binding with GitHub fallback. */
  RELEASES?: R2Bucket;
  /** Optional mojiroku_usage dataset. */
  USAGE?: AnalyticsEngineDataset;
}

const GITHUB_LATEST = "https://github.com/daichi-hotta/mojiroku-releases/releases/latest/download";
const DMG = "mojiroku-macos-aarch64.dmg";
const UPDATE_ARCHIVE = "mojiroku-macos-aarch64.app.tar.gz";

/** Serve only allowed versioned release files. */
export const RELEASE_FILE =
  /^\/releases\/v(\d+\.\d+\.\d+(?:-[0-9A-Za-z.]+)?)\/(mojiroku-macos-aarch64\.(?:dmg|app\.tar\.gz))$/;

const CONTENT_TYPES: Record<string, string> = {
  [DMG]: "application/x-apple-diskimage",
  [UPDATE_ARCHIVE]: "application/gzip",
};

type Event = "update_check" | "download" | "dmg_file" | "update_file" | "visit";

/**
 * Count requests without identifying users.
 *
 * blobs: [event, version, target, arch, bot, ref]
 */
export function count(
  env: ReleaseEnv,
  event: Event,
  fields: {
    version?: string | null;
    target?: string | null;
    arch?: string | null;
    bot?: boolean;
    ref?: string | null;
  },
): void {
  if (!env.USAGE) return;
  try {
    env.USAGE.writeDataPoint({
      indexes: [event],
      blobs: [
        event,
        label(fields.version),
        label(fields.target),
        label(fields.arch),
        fields.bot ? "1" : "0",
        // Empty without a link, like the data points from before ADR-0075.
        fields.ref ? label(fields.ref).toLowerCase() : "",
      ],
    });
  } catch {
    // Keep serving on analytics failures.
  }
}

/** Limit query fields to short safe values to avoid identifiers. */
function label(value: string | null | undefined): string {
  if (!value) return "unknown";
  return /^[0-9A-Za-z._-]{1,32}$/.test(value) ? value : "other";
}

/**
 * Identify deployment and release probes.
 */
const CI_CHECKS = ["deploy-check", "release-check"];

export function isCiCheck(version: string | null): boolean {
  return version !== null && CI_CHECKS.includes(version);
}

const BOT_UA =
  /bot|crawl|spider|slurp|curl|wget|python|go-http|java\/|okhttp|headless|preview|facebookexternalhit|scan|monitor/i;

/** Infer a bot flag from User-Agent and retain only the flag. */
export function isBot(request: Request): boolean {
  const ua = request.headers.get("user-agent");
  return !ua || BOT_UA.test(ua);
}

/**
 * Count a visit through a link with ?ref=. The page sends this once when it opens (src/lib/ref.ts).
 */
export function arrival(request: Request, env: ReleaseEnv, ref: string | null): Response {
  if (request.method !== "POST") {
    return new Response("method not allowed", { status: 405, headers: { allow: "POST" } });
  }
  if (!ref) return new Response("bad request", { status: 400 });
  count(env, "visit", { ref, bot: isBot(request) });
  return new Response(null, { status: 204 });
}

/** Validate latest.json from R2. */
async function r2Manifest(env: ReleaseEnv): Promise<{ text: string; version: string } | null> {
  if (!env.RELEASES) return null;
  try {
    const obj = await env.RELEASES.get("latest.json");
    if (!obj) return null;
    const text = await obj.text();
    const version = (JSON.parse(text) as { version?: unknown }).version;
    if (typeof version !== "string" || !/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.]+)?$/.test(version)) {
      return null;
    }
    return { text, version };
  } catch {
    return null;
  }
}

/**
 * Serve the Tauri v2 manifest from R2 or proxy GitHub latest.
 *
 * Return 503 if both fail. The app treats errors as no update. Cache for five minutes to handle startup traffic.
 */
export async function updaterManifest(env: ReleaseEnv): Promise<Response> {
  const headers = {
    "content-type": "application/json",
    "cache-control": "public, max-age=300",
  };
  const r2 = await r2Manifest(env);
  if (r2) return new Response(r2.text, { status: 200, headers });

  let r: Response;
  try {
    // Extend RequestInit locally for Worker subrequest caching.
    const init = {
      cf: { cacheTtl: 300, cacheEverything: true },
    } as RequestInit & { cf: { cacheTtl: number; cacheEverything: boolean } };
    r = await fetch(`${GITHUB_LATEST}/latest.json`, init);
  } catch {
    return new Response("manifest fetch failed", { status: 503 });
  }
  if (!r.ok) {
    // Never serve stale success if the latest release or asset is missing.
    return new Response("manifest unavailable", { status: 503 });
  }
  return new Response(r.body, { status: 200, headers });
}

/**
 * Redirect to the latest DMG.
 */
export async function download(url: URL, env: ReleaseEnv): Promise<Response> {
  const r2 = await r2Manifest(env);
  if (r2 && env.RELEASES) {
    const key = `v${r2.version}/${DMG}`;
    try {
      if (await env.RELEASES.head(key)) {
        return redirect(new URL(`/releases/${key}`, url).toString());
      }
    } catch {
      // Fall back to GitHub if R2 fails.
    }
  }
  return redirect(`${GITHUB_LATEST}/${DMG}`);
}

/** Disable redirect caching to reflect releases immediately. */
function redirect(location: string): Response {
  return new Response(null, {
    status: 302,
    headers: { location, "cache-control": "no-store" },
  });
}

/**
 * Serve versioned release assets.
 */
export async function releaseFile(
  request: Request,
  env: ReleaseEnv,
  version: string,
  name: string,
): Promise<Response> {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return new Response("method not allowed", { status: 405, headers: { allow: "GET, HEAD" } });
  }
  if (!env.RELEASES) return notFound();
  const key = `v${version}/${name}`;
  let obj: R2ObjectBody | R2Object | null;
  try {
    obj = request.method === "HEAD" ? await env.RELEASES.head(key) : await env.RELEASES.get(key);
  } catch {
    return new Response("storage unavailable", { status: 503 });
  }
  if (!obj) return notFound();

  const headers = new Headers({
    "content-type": CONTENT_TYPES[name],
    "content-length": String(obj.size),
    etag: obj.httpEtag,
    "cache-control": "public, max-age=31536000, immutable",
  });
  if (name === DMG) headers.set("content-disposition", `attachment; filename="${DMG}"`);
  if (!("body" in obj)) return new Response(null, { status: 200, headers });

  if (name === DMG) count(env, "dmg_file", { version, bot: isBot(request) });
  else count(env, "update_file", { version });
  return new Response(obj.body, { status: 200, headers });
}

function notFound(): Response {
  return new Response("not found", { status: 404 });
}
