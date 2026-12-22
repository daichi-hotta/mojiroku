// The relay: one Durable Object per Mac, holding the WebSocket that the Mac opened (ADR-0053 part 2,
// Issue #265).
//
// The Mac dials out to /relay/connect over port 443, so nothing listens on the Mac and no tunnel is
// needed. claude.ai's request comes in through the OAuth gateway, goes down that WebSocket, and the
// Mac's answer comes back up.
//
// Meeting content passes through memory only while one request is in flight. This file must never
// write a body to storage or to a log; test/relay.test.ts checks both.

import { DurableObject } from 'cloudflare:workers';
import {
  CLOSE_REPLACED,
  CLOSE_STALE,
  parseResponse,
  PING,
  PONG,
  PROTOCOL_VERSION,
  type RelayRequest,
  type RelayResponse,
} from './relay-protocol';

export interface RelayEnv {
  DEVICE_RELAY: DurableObjectNamespace<DeviceRelay>;
  /**
   * The one Mac that may connect, and the SHA-256 (hex) of its secret (wrangler secrets). With both
   * set, /mcp goes to the relay instead of the tunnel. Accounts (#266) replace both with a device
   * table: `relayDevice` is the only reader.
   */
  RELAY_DEVICE_ID?: string;
  RELAY_DEVICE_SECRET_SHA256?: string;
}

/** The Mac pings every 30 s. Three missed pings mean it slept or changed networks without a close. */
const STALE_AFTER_MS = 90_000;
/** How long claude.ai waits for one answer from the Mac. */
const ANSWER_TIMEOUT_MS = 60_000;

export type RelayFailure = 'mac_offline' | 'timeout';
export type RelayResult = { ok: true; response: RelayResponse } | { ok: false; cause: RelayFailure };

interface Pending {
  socket: WebSocket;
  settle: (result: RelayResult) => void;
}

export class DeviceRelay extends DurableObject<RelayEnv> {
  private readonly pending = new Map<string, Pending>();

  constructor(ctx: DurableObjectState, env: RelayEnv) {
    super(ctx, env);
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair(PING, PONG));
  }

  /** Accepts the Mac's WebSocket. `connectDevice` has already checked who is calling. */
  async fetch(): Promise<Response> {
    // The newest connection wins: after a network change the old one is usually dead but not closed.
    for (const old of this.ctx.getWebSockets()) this.drop(old, CLOSE_REPLACED, 'replaced');
    const { 0: client, 1: server } = new WebSocketPair();
    this.ctx.acceptWebSocket(server);
    server.serializeAttachment(Date.now());
    return new Response(null, { status: 101, webSocket: client });
  }

  /** Sends one request to the Mac and waits for its answer. */
  async forward(request: RelayRequest): Promise<RelayResult> {
    const socket = this.liveSocket();
    if (!socket) return { ok: false, cause: 'mac_offline' };
    return new Promise((resolve) => {
      const timer = setTimeout(() => settle({ ok: false, cause: 'timeout' }), ANSWER_TIMEOUT_MS);
      const settle = (result: RelayResult) => {
        clearTimeout(timer);
        this.pending.delete(request.id);
        resolve(result);
      };
      this.pending.set(request.id, { socket, settle });
      try {
        socket.send(JSON.stringify(request));
      } catch {
        settle({ ok: false, cause: 'mac_offline' });
      }
    });
  }

  async webSocketMessage(_socket: WebSocket, message: string | ArrayBuffer): Promise<void> {
    const response = parseResponse(message);
    // An unknown id is an answer that came after the timeout. It is dropped.
    if (response) this.pending.get(response.id)?.settle({ ok: true, response });
  }

  async webSocketClose(socket: WebSocket): Promise<void> {
    this.failPending(socket);
  }

  async webSocketError(socket: WebSocket): Promise<void> {
    this.failPending(socket);
  }

  private liveSocket(): WebSocket | undefined {
    for (const socket of this.ctx.getWebSockets()) {
      if (socket.readyState !== WebSocket.OPEN) continue;
      const connectedAt = (socket.deserializeAttachment() as number | null) ?? 0;
      const lastPing = this.ctx.getWebSocketAutoResponseTimestamp(socket)?.getTime() ?? 0;
      if (Date.now() - Math.max(connectedAt, lastPing) <= STALE_AFTER_MS) return socket;
      this.drop(socket, CLOSE_STALE, 'stale');
    }
    return undefined;
  }

  private drop(socket: WebSocket, code: number, reason: string): void {
    this.failPending(socket);
    try {
      socket.close(code, reason);
    } catch {
      // Already closed.
    }
  }

  private failPending(socket: WebSocket): void {
    for (const p of [...this.pending.values()]) {
      if (p.socket === socket) p.settle({ ok: false, cause: 'mac_offline' });
    }
  }
}

interface Device {
  id: string;
  secretSha256: string;
}

function relayDevice(env: RelayEnv): Device | undefined {
  const id = env.RELAY_DEVICE_ID?.trim();
  if (!id) return undefined;
  const secretSha256 = env.RELAY_DEVICE_SECRET_SHA256?.trim().toLowerCase() ?? '';
  const error = !/^[\x21-\x7e]+$/.test(id)
    ? 'RELAY_DEVICE_ID is not printable ASCII without spaces'
    : !/^[0-9a-f]{64}$/.test(secretSha256)
      ? 'RELAY_DEVICE_SECRET_SHA256 is not 64 hex digits'
      : undefined;
  if (error) {
    // No Mac could connect. Leave the tunnel in use and say what is wrong.
    console.error(JSON.stringify({ event: 'relay_misconfigured', error }));
    return undefined;
  }
  return { id, secretSha256 };
}

/** The Mac that /mcp goes to, or undefined while the relay is off and the tunnel is used. */
export function relayDeviceId(env: RelayEnv): string | undefined {
  return relayDevice(env)?.id;
}

export function deviceRelay(env: RelayEnv, deviceId: string): DurableObjectStub<DeviceRelay> {
  return env.DEVICE_RELAY.get(env.DEVICE_RELAY.idFromName(deviceId));
}

/** GET /relay/connect: checks the Mac's ID and secret, then hands its WebSocket to its own object. */
export async function connectDevice(request: Request, env: RelayEnv): Promise<Response> {
  if (request.headers.get('upgrade')?.toLowerCase() !== 'websocket') {
    return new Response('Expected a WebSocket', { status: 426, headers: { upgrade: 'websocket' } });
  }
  const deviceId = await authenticate(request, env);
  if (!deviceId) return new Response('Unknown device', { status: 401 });
  if (request.headers.get('mojiroku-relay-version') !== PROTOCOL_VERSION) {
    return new Response(`This relay speaks version ${PROTOCOL_VERSION}`, { status: 400 });
  }
  // A new request, so that the Mac's secret stays out of the Durable Object.
  return deviceRelay(env, deviceId).fetch('https://relay/connect', { headers: { upgrade: 'websocket' } });
}

/** The device ID when the secret is right. A wrong ID and a wrong secret look the same to the caller. */
async function authenticate(request: Request, env: RelayEnv): Promise<string | null> {
  const device = relayDevice(env);
  if (!device) return null;
  const secret = request.headers.get('authorization')?.match(/^Bearer (.+)$/)?.[1];
  if (!secret || request.headers.get('mojiroku-device') !== device.id) return null;
  // Comparing hashes of a random 256-bit secret gives nothing away through timing.
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(secret));
  const actual = [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, '0')).join('');
  return actual === device.secretSha256 ? device.id : null;
}
