// origin（Mac 上の mojiroku-mcp）に届かなかったときの応答を、原因を名指しする MCP エラーに
// 置き換える（Issue #198）。
//
// claude.ai は 502 も 530 もタイムアウトも同じ「接続できません」で見せるので、利用者には
// 「待つのか・ネットワークを変えるのか・Mac を直すのか」が分からない。ここでは Cloudflare と
// origin の応答の形から原因を 1 つに絞り、JSON-RPC エラーの message に書いて返す。
//
// origin 自身が返す 400 / 404（未知の Mcp-Session-Id。クライアントはこれで再 initialize する）
// などは素通しする。置き換えるのは「Mac まで届いていない」か「ゲートウェイの設定が Mac と
// ずれている」と分かる応答だけ。

/** 置き換える失敗の種類。Worker のログ（observability）にもこの名前で出す。 */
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

/** 原因ごとの説明。読むのは MCP クライアント（LLM）なので英語にする（ツール説明と同じ）。 */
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
 * origin からの応答を見て、置き換えるべき失敗なら種類を返す。素通ししてよい応答は null。
 *
 * - 530: Cloudflare が「Tunnel に接続している cloudflared が無い」と答えた（error 1033）。
 * - 502 / 503: cloudflared は居るが、その先の 127.0.0.1:8970 が応答しない。
 * - 504 / 524: 応答待ちで時間切れ。
 * - 401: origin の Bearer 検証で落ちた。claude.ai にそのまま返すと、自分の OAuth トークンが
 *   無効になったと受け取って再認可を始めてしまう。
 * - 403: Access のサービストークン拒否か、mojiroku-mcp の Host 検証。
 * - 3xx で Access のログイン画面へ: サービストークンが通っていない。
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

/** JSON-RPC の汎用サーバーエラー。MCP の仕様は -32000〜-32099 を実装側に任せている。 */
const JSONRPC_SERVER_ERROR = -32000;

type JsonRpcId = string | number;

/** 本文が JSON-RPC 要求なら、その id を返す（通知や解釈できない本文は空）。 */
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
 * 失敗を MCP クライアントに返す応答にする。
 *
 * id のある JSON-RPC 要求には、同じ id の JSON-RPC エラーを HTTP 200 で返す（Streamable HTTP では
 * これが「要求に対するエラー応答」で、クライアントは message をそのまま見せる）。通知・GET
 * （SSE の待ち受け）・DELETE には返す相手の id が無いので、同じ説明を 503 の本文で返す。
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
