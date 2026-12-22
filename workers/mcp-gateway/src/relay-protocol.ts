// The messages between the gateway and a Mac over the relay WebSocket (ADR-0053 part 2, Issue #265).
//
// The Mac side is crates/mojiroku-mcp/src/relay.rs. Both ends must change together; bump
// PROTOCOL_VERSION when a message changes shape, so that an old app gets a clear refusal.
//
// Bodies are opaque strings here. Nothing in the relay parses, stores or logs them.

export const PROTOCOL_VERSION = '1';

/** Close code sent to a Mac's older connection when the same device connects again. */
export const CLOSE_REPLACED = 4000;
/** Close code for a connection that stopped sending pings. */
export const CLOSE_STALE = 4001;

/** The Mac sends PING every 30 s. The runtime answers PONG without waking the Durable Object. */
export const PING = 'ping';
export const PONG = 'pong';

export interface RelayRequest {
  type: 'request';
  id: string;
  method: string;
  path: string;
  headers: Record<string, string>;
  body: string;
}

export interface RelayResponse {
  type: 'response';
  id: string;
  status: number;
  headers: Record<string, string>;
  body: string;
}

const REQUEST_HEADERS: ReadonlySet<string> = new Set(['accept', 'content-type', 'last-event-id']);
const RESPONSE_HEADERS: ReadonlySet<string> = new Set(['allow', 'cache-control', 'content-type']);

function pick(headers: Iterable<[string, string]>, allowed: ReadonlySet<string>): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [name, value] of headers) {
    const key = name.toLowerCase();
    // MCP's own headers (Mcp-Session-Id, Mcp-Protocol-Version, Mcp-Method …) go through both ways.
    if (allowed.has(key) || key.startsWith('mcp-')) out[key] = value;
  }
  return out;
}

/** An allowlist, so that the claude.ai access token, cookies and client IP never reach the Mac. */
export function requestHeaders(headers: Headers): Record<string, string> {
  return pick(headers, REQUEST_HEADERS);
}

/** An allowlist, so that a Mac cannot set cookies or CORS headers on the gateway's own domain. */
export function responseHeaders(headers: Record<string, string>): Record<string, string> {
  return pick(Object.entries(headers), RESPONSE_HEADERS);
}

/** Parses a message from the Mac. Anything that is not a well-formed response is null. */
export function parseResponse(message: string | ArrayBuffer): RelayResponse | null {
  if (typeof message !== 'string') return null;
  let value: unknown;
  try {
    value = JSON.parse(message);
  } catch {
    return null;
  }
  const r = value as Partial<RelayResponse> | null;
  if (
    r?.type !== 'response' ||
    typeof r.id !== 'string' ||
    typeof r.status !== 'number' ||
    !Number.isInteger(r.status) ||
    r.status < 200 ||
    r.status > 599 ||
    typeof r.body !== 'string' ||
    typeof r.headers !== 'object' ||
    r.headers === null ||
    !Object.values(r.headers).every((v) => typeof v === 'string')
  ) {
    return null;
  }
  return r as RelayResponse;
}
