// Handle failures from the Mac's MCP origin.
//
// Explain gateway and tunnel failures that appear as timeouts to claude.ai.
//
// Preserve origin 400 and 404 responses for client recovery.

/** Classify failures for Worker logs. */
export type OriginFailure =
  | 'tunnel_down'
  | 'origin_down'
  | 'timeout'
  | 'origin_auth'
  | 'origin_forbidden'
  | 'access_redirect'
  | 'network'
  | 'mac_offline'
  | 'relay_error'
  | 'too_large';

/** Write explanations in English for MCP clients. */
export const FAILURE_MESSAGES: Record<OriginFailure, string> = {
  tunnel_down:
    "mojiroku cannot reach the user's Mac: the Cloudflare Tunnel from the Mac is not connected. " +
    'The Mac may be asleep or offline, cloudflared may not be running, or the network the Mac is on ' +
    'may block outbound port 7844 (some school and office Wi-Fi do). Wake the Mac or move it to ' +
    'another network, such as a phone hotspot, then try again.',
  origin_down:
    "The user's Mac is online, but the mojiroku-mcp server on it is not answering. Check that the " +
    'mojiroku-mcp launchd agent is loaded and running (see its log), then try again.',
  timeout:
    "The user's Mac did not answer in time. It may be busy or have just gone to sleep. Try again in " +
    'a minute.',
  origin_auth:
    'The gateway and the Mac disagree on the origin token: ORIGIN_TOKEN on the gateway must equal ' +
    'MOJIROKU_MCP_TOKEN in the mojiroku-mcp launchd agent on the Mac.',
  origin_forbidden:
    'The origin refused the gateway (HTTP 403). Either Cloudflare Access rejected the service token ' +
    '(CF_ACCESS_CLIENT_ID / CF_ACCESS_CLIENT_SECRET expired or were rotated), or mojiroku-mcp on the ' +
    'Mac was started without --allowed-host for the origin host name.',
  access_redirect:
    'Cloudflare Access sent the gateway to a sign-in page, so its service token was not accepted. ' +
    'Check CF_ACCESS_CLIENT_ID / CF_ACCESS_CLIENT_SECRET on the gateway and the Access policy.',
  network: 'The gateway could not connect to the origin because of a network error. Try again shortly.',
  mac_offline:
    "mojiroku cannot reach the user's Mac: the Mac is not connected to the mojiroku relay. It may be " +
    'asleep or offline, or mojiroku-mcp may not be running on it. Wake the Mac, check its internet ' +
    'connection, then try again in a minute.',
  relay_error:
    'The mojiroku relay failed before it got an answer. The Mac itself may be fine. Try again shortly.',
  too_large:
    "The answer from the user's Mac is too large to send. Ask for less at once, for example a meeting " +
    'without its full transcript.',
};

/**
 * Return null for responses that should pass through.
 *
 * 530 means no tunnel (1033). 502/503 indicate an unreachable local service. 504/524 mean timeout. Replace origin 401 so clients do not restart OAuth. 403 may indicate Access or Host validation. Access login redirects indicate rejected service credentials.
 */
export function classifyOriginResponse(status: number, headers: Headers): OriginFailure | null {
  if (status === 530) return 'tunnel_down';
  if (status === 502 || status === 503) return 'origin_down';
  if (status === 504 || status === 524) return 'timeout';
  if (status === 401) return 'origin_auth';
  if (status === 403) return 'origin_forbidden';
  if (status >= 300 && status < 400) {
    const location = headers.get('location') ?? '';
    if (/^https:\/\/[^/]*\.cloudflareaccess\.com\//.test(location)) return 'access_redirect';
  }
  return null;
}

/** Generic server error in the reserved JSON-RPC range. */
const JSONRPC_SERVER_ERROR = -32000;

type JsonRpcId = string | number;

/** Extract request IDs only from valid JSON-RPC requests. */
function requestIds(body: string | undefined): JsonRpcId[] {
  if (!body) return [];
  let parsed: unknown;
  try {
    parsed = JSON.parse(body);
  } catch {
    return [];
  }
  const messages = Array.isArray(parsed) ? parsed : [parsed];
  return messages.flatMap((m) => {
    const id = (m as { id?: unknown } | null)?.id;
    return typeof id === 'string' || typeof id === 'number' ? [id] : [];
  });
}

/**
 * Convert transport failures to MCP responses.
 *
 * Return HTTP 200 with a matching JSON-RPC error ID for requests. Use HTTP 503 with the same explanation for notifications, GET streams and DELETE.
 */
export function failureResponse(failure: OriginFailure, requestBody: string | undefined): Response {
  const message = FAILURE_MESSAGES[failure];
  const data = { cause: failure };
  const ids = requestIds(requestBody);
  const headers = { 'content-type': 'application/json', 'cache-control': 'no-store' };
  if (ids.length === 0) {
    return new Response(JSON.stringify({ error: failure, error_description: message }), {
      status: 503,
      headers: { ...headers, 'retry-after': '60' },
    });
  }
  const errors = ids.map((id) => ({
    jsonrpc: '2.0',
    id,
    error: { code: JSONRPC_SERVER_ERROR, message, data },
  }));
  const single = !requestBody!.trimStart().startsWith('[');
  return new Response(JSON.stringify(single ? errors[0] : errors), { status: 200, headers });
}
