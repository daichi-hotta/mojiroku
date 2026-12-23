// OAuth gateway for remote mojiroku MCP.
//
// Delegate OAuth validation and token handling to the provider.

import { DurableObject } from 'cloudflare:workers';
import { OAuthProvider, type OAuthHelpers } from '@cloudflare/workers-oauth-provider';
import { connectDevice, deviceRelay, relayDeviceId, type RelayEnv, type RelayResult } from './device-relay';
import { classifyOriginResponse, failureResponse, type OriginFailure } from './origin-errors';
import { requestHeaders, responseHeaders } from './relay-protocol';

export { DeviceRelay } from './device-relay';

interface Env extends RelayEnv {
  OAUTH_KV: KVNamespace;
  OAUTH_PROVIDER: OAuthHelpers;
  /** Global passphrase attempt counter. */
  AUTHORIZE_GUARD: DurableObjectNamespace<AuthorizeGuard>;
  /** Consent passphrase for /authorize. */
  GATEWAY_PASSPHRASE: string;
  /** Origin bearer token for mojiroku-mcp --http. */
  ORIGIN_TOKEN: string;
  /**
   * Optional Cloudflare Access credentials.
   */
  CF_ACCESS_CLIENT_ID?: string;
  CF_ACCESS_CLIENT_SECRET?: string;
  /**
   * Tunnel origin URL.
   */
  ORIGIN_URL?: string;
}

/**
 * Accept only the listed callback URLs on claude.ai and claude.com.
 */
const ALLOWED_REDIRECT_URIS: ReadonlySet<string> = new Set([
  'https://claude.ai/api/mcp/auth_callback',
  'https://claude.com/api/mcp/auth_callback',
]);

/**
 * Limit passphrase attempts globally across IPs.
 */
const MAX_ATTEMPTS_PER_WINDOW = 10;
const ATTEMPT_WINDOW_MS = 60 * 60 * 1000;

interface GuardState {
  windowStart: number;
  attempts: number;
}

/**
 * Count each /authorize attempt before comparing passphrases so concurrent
 * requests cannot bypass the limit.
 */
export class AuthorizeGuard extends DurableObject<Env> {
  /** Reserve one attempt if the window allows it. */
  async tryAttempt(): Promise<boolean> {
    const now = Date.now();
    let state = await this.ctx.storage.get<GuardState>('state');
    if (!state || now - state.windowStart >= ATTEMPT_WINDOW_MS) {
      state = { windowStart: now, attempts: 0 };
    }
    if (state.attempts >= MAX_ATTEMPTS_PER_WINDOW) return false;
    await this.ctx.storage.put('state', { ...state, attempts: state.attempts + 1 });
    return true;
  }

  async reset(): Promise<void> {
    await this.ctx.storage.delete('state');
  }
}

/** Compare passphrases without revealing prefix matches through timing. */
function constantTimeEq(a: string, b: string): boolean {
  const ab = new TextEncoder().encode(a);
  const bb = new TextEncoder().encode(b);
  if (ab.length !== bb.length) return false;
  let diff = 0;
  for (let i = 0; i < ab.length; i++) diff |= ab[i] ^ bb[i];
  return diff === 0;
}

/**
 * Serve a script-free consent page. A form-action restriction can block
 * the 302 redirect back to Claude after consent.
 */
function html(body: string, status = 200): Response {
  return new Response(body, {
    status,
    headers: {
      'content-type': 'text/html; charset=utf-8',
      'content-security-policy': "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'",
      'x-frame-options': 'DENY',
      'referrer-policy': 'no-referrer',
      'cache-control': 'no-store',
    },
  });
}

/** Post consent back to /authorize with the original query. */
function consentPage(clientName: string, redirectHost: string, action: string, error?: string): string {
  return `<!doctype html>
<html lang="ja"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>mojiroku MCP 接続の承認</title>
<style>
  body { font-family: -apple-system, sans-serif; background: #111; color: #eee;
         display: grid; place-items: center; min-height: 100dvh; margin: 0; }
  form { background: #1c1c1e; padding: 2rem; border-radius: 12px; max-width: 22rem; width: 90%; }
  h1 { font-size: 1.1rem; margin: 0 0 .5rem; }
  p { font-size: .85rem; color: #aaa; margin: 0 0 1rem; }
  input { width: 100%; box-sizing: border-box; padding: .6rem; border-radius: 8px;
          border: 1px solid #444; background: #111; color: #eee; margin-bottom: 1rem; }
  button { width: 100%; padding: .6rem; border: 0; border-radius: 8px;
           background: #e8590c; color: #fff; font-weight: 600; cursor: pointer; }
  .err { color: #ff6b6b; font-size: .85rem; margin-bottom: 1rem; }
</style></head><body>
<form method="post" action="${action}">
  <h1>mojiroku の議事録への接続を承認</h1>
  <p>クライアント: <strong>${clientName}</strong><br>
     承認後の送り先: <strong>${redirectHost}</strong><br>
     承認すると、このクライアントはローカル Mac の議事録を検索・閲覧できます（読み取り専用）。</p>
  ${error ? `<div class="err">${error}</div>` : ''}
  <input type="password" name="passphrase" placeholder="パスフレーズ" autofocus required>
  <button type="submit">承認する</button>
</form></body></html>`;
}

/** Escape values embedded in HTML text and attributes. */
function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) =>
    ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!,
  );
}

const defaultHandler = {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);

    if (url.pathname === '/relay/connect') return connectDevice(request, env);

    if (url.pathname === '/authorize') {
      let oauthReqInfo;
      try {
        oauthReqInfo = await env.OAUTH_PROVIDER.parseAuthRequest(request);
      } catch {
        // Do not disclose registration or redirect validation details.
        return new Response('Invalid authorization request', { status: 400 });
      }
      // Recheck redirects for clients registered before the allowlist.
      if (!ALLOWED_REDIRECT_URIS.has(oauthReqInfo.redirectUri)) {
        return new Response('Redirect URI not allowed', { status: 400 });
      }
      const client = await env.OAUTH_PROVIDER.lookupClient(oauthReqInfo.clientId);
      const clientName = escapeHtml(client?.clientName ?? oauthReqInfo.clientId);
      const redirectHost = escapeHtml(new URL(oauthReqInfo.redirectUri).host);
      // Preserve the original query on form submission.
      const action = escapeHtml(url.pathname + url.search);

      if (request.method === 'GET') {
        return html(consentPage(clientName, redirectHost, action));
      }
      if (request.method === 'POST') {
        const guard = env.AUTHORIZE_GUARD.get(env.AUTHORIZE_GUARD.idFromName('global'));
        if (!(await guard.tryAttempt())) {
          return html(
            consentPage(clientName, redirectHost, action, '試行回数の上限に達しました。1 時間ほど待ってから再度お試しください'),
            429,
          );
        }
        const form = await request.formData();
        const passphrase = String(form.get('passphrase') ?? '');
        if (!constantTimeEq(passphrase, env.GATEWAY_PASSPHRASE)) {
          await new Promise((r) => setTimeout(r, 1000));
          return html(consentPage(clientName, redirectHost, action, 'パスフレーズが違います'), 401);
        }
        await guard.reset();
        const { redirectTo } = await env.OAUTH_PROVIDER.completeAuthorization({
          request: oauthReqInfo,
          userId: 'owner',
          metadata: { approvedAt: new Date().toISOString() },
          scope: oauthReqInfo.scope,
          props: {},
        });
        return Response.redirect(redirectTo, 302);
      }
      return new Response('Method not allowed', { status: 405 });
    }

    return new Response('mojiroku MCP gateway', { status: 404 });
  },
};

const apiHandler = {
  async fetch(request: Request, env: Env): Promise<Response> {
    const deviceId = relayDeviceId(env);
    if (deviceId) return forwardToRelay(request, env, deviceId);
    // The OAuth provider already validated the access token.
    if (!env.ORIGIN_URL) {
      return new Response('Gateway is not configured: set the ORIGIN_URL secret', { status: 500 });
    }
    const url = new URL(request.url);
    const target = new URL(url.pathname + url.search, env.ORIGIN_URL);
    const headers = new Headers(request.headers);
    headers.set('authorization', `Bearer ${env.ORIGIN_TOKEN}`);
    headers.delete('cookie');
    if (env.CF_ACCESS_CLIENT_ID && env.CF_ACCESS_CLIENT_SECRET) {
      headers.set('cf-access-client-id', env.CF_ACCESS_CLIENT_ID);
      headers.set('cf-access-client-secret', env.CF_ACCESS_CLIENT_SECRET);
    }
    // Keep the JSON-RPC ID for failure responses.
    const body = request.method === 'POST' ? await request.text() : undefined;
    let response: Response;
    try {
      response = await fetch(target, {
        method: request.method,
        headers,
        body: request.method === 'GET' || request.method === 'HEAD' ? undefined : (body ?? request.body),
        redirect: 'manual',
      });
    } catch (e) {
      return originFailure('network', body, 0, e);
    }
    const failure = classifyOriginResponse(response.status, response.headers);
    if (failure) {
      // Discard bodies of replaced error responses.
      await response.body?.cancel();
      return originFailure(failure, body, response.status);
    }
    // Return the response directly to preserve SSE streaming.
    return response;
  },
};

/** Forward requests to the connected Mac. Never store or log request or response bodies. */
async function forwardToRelay(request: Request, env: Env, deviceId: string): Promise<Response> {
  const url = new URL(request.url);
  const body = await request.text();
  let result: RelayResult;
  try {
    result = await deviceRelay(env, deviceId).forward({
      type: 'request',
      id: crypto.randomUUID(),
      method: request.method,
      path: url.pathname + url.search,
      headers: requestHeaders(request.headers),
      body,
    });
  } catch (e) {
    // Handle Durable Object restarts and overload.
    return originFailure('relay_error', body, 0, e);
  }
  if (!result.ok) return originFailure(result.cause, body, 0);
  const { status, headers, body: answer } = result.response;
  // The Mac reports oversized replies with 413 and unreadable responses separately.
  if (status === 413) return originFailure('too_large', body, status);
  if (status === 502) return originFailure('relay_error', body, status);
  const empty = status === 204 || status === 205 || status === 304;
  return new Response(empty ? null : answer, { status, headers: responseHeaders(headers) });
}

/** Log one line per cause without request contents. */
function originFailure(failure: OriginFailure, body: string | undefined, status: number, error?: unknown): Response {
  console.warn(
    JSON.stringify({ event: 'origin_failure', cause: failure, status, error: error ? String(error) : undefined }),
  );
  return failureResponse(failure, body);
}

export default new OAuthProvider({
  apiRoute: '/mcp',
  // Adapt the provider's WorkerEntrypoint type.
  apiHandler: apiHandler as any,
  defaultHandler: defaultHandler as any,
  authorizeEndpoint: '/authorize',
  tokenEndpoint: '/token',
  clientRegistrationEndpoint: '/register',
  scopesSupported: ['meetings.read'],
  // Require S256 under OAuth 2.1.
  allowPlainPKCE: false,
  // Apply the same callback allowlist during dynamic registration.
  clientRegistrationCallback: ({ clientMetadata }) => {
    const uris = clientMetadata.redirect_uris;
    const ok =
      Array.isArray(uris) &&
      uris.length > 0 &&
      uris.every((u) => typeof u === 'string' && ALLOWED_REDIRECT_URIS.has(u));
    if (!ok) return { description: 'redirect_uris must be the Claude connector callback' };
  },
});
