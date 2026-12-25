// Cloudflare Worker for mojiroku.com.
//
// Broker Slack and Notion OAuth. Both require confidential clients. Slack bot scopes also require
// web redirects. Hold client credentials here, exchange codes and redirect the Slack webhook or
// Notion token to the app's loopback port via HTTP 302.
//
// Serve other paths from Astro's static output.
//
// Set SLACK_CLIENT_ID, SLACK_CLIENT_SECRET, NOTION_CLIENT_ID and NOTION_CLIENT_SECRET with wrangler
// secret put. Register https://mojiroku.com/oauth/<service>/callback with each provider.
//
// Serve releases via R2 RELEASES with GitHub fallback until latest.json exists (ADR-0055, #211).
// Count downloads, checks and visits through ?ref= links via USAGE without identifiers or IPs (#202,
// ADR-0075).

import { FILM_FILE, filmFile } from "./films.ts";
import {
  arrival,
  count,
  download,
  isBot,
  isCiCheck,
  RELEASE_FILE,
  releaseFile,
  updaterManifest,
  type ReleaseEnv,
} from "./releases.ts";

interface Env extends ReleaseEnv {
  ASSETS: { fetch: (request: Request) => Promise<Response> };
  SLACK_CLIENT_ID: string;
  SLACK_CLIENT_SECRET: string;
  NOTION_CLIENT_ID: string;
  NOTION_CLIENT_SECRET: string;
}

// Match BROKER_REDIRECT_PORTS in oauth.rs to prevent arbitrary loopback redirects for both services.
const ALLOWED_PORTS = new Set(["8765", "8766", "8767"]);
const SLACK_REDIRECT = "https://mojiroku.com/oauth/slack/callback";
const SLACK_AUTHORIZE = "https://slack.com/oauth/v2/authorize";
const SLACK_TOKEN = "https://slack.com/api/oauth.v2.access";
const SLACK_SCOPE = "incoming-webhook";
const NOTION_REDIRECT = "https://mojiroku.com/oauth/notion/callback";
const NOTION_AUTHORIZE = "https://api.notion.com/v1/oauth/authorize";
const NOTION_TOKEN = "https://api.notion.com/v1/oauth/token";

/** Search Console ownership verification path. */
const GSC_VERIFICATION_PATH = "/google6705194712d0362d.html";

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (url.pathname === "/oauth/slack/start") return slackStart(url, env);
    if (url.pathname === "/oauth/slack/callback") return slackCallback(url, env);
    if (url.pathname === "/oauth/notion/start") return notionStart(url, env);
    if (url.pathname === "/oauth/notion/callback") return notionCallback(url, env);
    // Keep the updater endpoint embedded in installed apps pointed at the latest published manifest.
    if (url.pathname === "/updater/latest.json") {
      const version = url.searchParams.get("v");
      if (!isCiCheck(version)) {
        count(env, "update_check", {
          version,
          target: url.searchParams.get("target"),
          arch: url.searchParams.get("arch"),
        });
      }
      return updaterManifest(env);
    }
    // Stable download link for the site and external references (ADR-0011).
    if (url.pathname === "/download") {
      count(env, "download", { bot: isBot(request), ref: url.searchParams.get("ref") });
      return download(url, env);
    }
    if (url.pathname === "/arrival") return arrival(request, env, url.searchParams.get("ref"));
    const file = RELEASE_FILE.exec(url.pathname);
    if (file) return releaseFile(request, env, file[1], file[2]);
    if (FILM_FILE.test(url.pathname)) return filmFile(request, env);
    // Serve Search Console verification.
    if (url.pathname === GSC_VERIFICATION_PATH) {
      return new Response(`google-site-verification: ${GSC_VERIFICATION_PATH.slice(1)}\n`, {
        headers: { "content-type": "text/html; charset=utf-8" },
      });
    }
    // Fall back to static assets.
    return env.ASSETS.fetch(request);
  },
};

/** Receive the app's loopback port and state. */
function slackStart(url: URL, env: Env): Response {
  const port = url.searchParams.get("port") ?? "";
  const state = url.searchParams.get("state") ?? "";
  if (!ALLOWED_PORTS.has(port) || !state) {
    return new Response("bad request", { status: 400 });
  }
  if (!env.SLACK_CLIENT_ID) {
    return new Response("SLACK_CLIENT_ID not configured", { status: 500 });
  }
  // Encode the port in state for the callback.
  const packed = `${port}.${state}`;
  const authorize = new URL(SLACK_AUTHORIZE);
  authorize.searchParams.set("client_id", env.SLACK_CLIENT_ID);
  authorize.searchParams.set("scope", SLACK_SCOPE);
  authorize.searchParams.set("redirect_uri", SLACK_REDIRECT);
  authorize.searchParams.set("state", packed);
  return Response.redirect(authorize.toString(), 302);
}

/** Exchange Slack codes and return the webhook. */
async function slackCallback(url: URL, env: Env): Promise<Response> {
  const packed = url.searchParams.get("state") ?? "";
  const dot = packed.indexOf(".");
  const port = dot >= 0 ? packed.slice(0, dot) : "";
  const state = dot >= 0 ? packed.slice(dot + 1) : "";
  if (!ALLOWED_PORTS.has(port)) {
    return new Response("bad state", { status: 400 });
  }

  const oauthErr = url.searchParams.get("error");
  if (oauthErr) return bounce(port, { error: oauthErr, state });

  const code = url.searchParams.get("code");
  if (!code) return bounce(port, { error: "no_code", state });

  // Provide the confidential client's secret.
  const body = new URLSearchParams({
    client_id: env.SLACK_CLIENT_ID,
    client_secret: env.SLACK_CLIENT_SECRET,
    code,
    redirect_uri: SLACK_REDIRECT,
  });
  let data: { ok?: boolean; error?: string; incoming_webhook?: { url?: string } };
  try {
    const resp = await fetch(SLACK_TOKEN, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body,
    });
    data = await resp.json();
  } catch (e) {
    return bounce(port, { error: `exchange_request_failed: ${String(e)}`, state });
  }

  if (!data.ok) return bounce(port, { error: data.error ?? "exchange_failed", state });
  const webhook = data.incoming_webhook?.url;
  if (!webhook) return bounce(port, { error: "no_webhook", state });
  return bounce(port, { webhook, state });
}

/** Receive the app's loopback port and state. */
function notionStart(url: URL, env: Env): Response {
  const port = url.searchParams.get("port") ?? "";
  const state = url.searchParams.get("state") ?? "";
  if (!ALLOWED_PORTS.has(port) || !state) {
    return new Response("bad request", { status: 400 });
  }
  if (!env.NOTION_CLIENT_ID) {
    return new Response("NOTION_CLIENT_ID not configured", { status: 500 });
  }
  // Encode the port in state for the callback.
  const packed = `${port}.${state}`;
  const authorize = new URL(NOTION_AUTHORIZE);
  authorize.searchParams.set("client_id", env.NOTION_CLIENT_ID);
  authorize.searchParams.set("response_type", "code");
  authorize.searchParams.set("owner", "user");
  authorize.searchParams.set("redirect_uri", NOTION_REDIRECT);
  authorize.searchParams.set("state", packed);
  return Response.redirect(authorize.toString(), 302);
}

/** Exchange Notion codes using HTTP Basic. */
async function notionCallback(url: URL, env: Env): Promise<Response> {
  const packed = url.searchParams.get("state") ?? "";
  const dot = packed.indexOf(".");
  const port = dot >= 0 ? packed.slice(0, dot) : "";
  const state = dot >= 0 ? packed.slice(dot + 1) : "";
  if (!ALLOWED_PORTS.has(port)) {
    return new Response("bad state", { status: 400 });
  }

  const oauthErr = url.searchParams.get("error");
  if (oauthErr) return bounce(port, { error: oauthErr, state });

  const code = url.searchParams.get("code");
  if (!code) return bounce(port, { error: "no_code", state });

  // Notion requires HTTP Basic at the token endpoint.
  const basic = btoa(`${env.NOTION_CLIENT_ID}:${env.NOTION_CLIENT_SECRET}`);
  let data: { access_token?: string; error?: string };
  try {
    const resp = await fetch(NOTION_TOKEN, {
      method: "POST",
      headers: {
        Authorization: `Basic ${basic}`,
        "Content-Type": "application/json",
        // Include Notion-Version on token requests too.
        "Notion-Version": "2022-06-28",
      },
      body: JSON.stringify({
        grant_type: "authorization_code",
        code,
        redirect_uri: NOTION_REDIRECT,
      }),
    });
    data = await resp.json();
  } catch (e) {
    return bounce(port, { error: `exchange_request_failed: ${String(e)}`, state });
  }

  const token = data.access_token;
  if (!token) return bounce(port, { error: data.error ?? "exchange_failed", state });
  return bounce(port, { notion: token, state });
}

/** Redirect results to the app's loopback endpoint. */
function bounce(port: string, params: Record<string, string>): Response {
  const q = new URLSearchParams(params).toString();
  return Response.redirect(`http://127.0.0.1:${port}/?${q}`, 302);
}
