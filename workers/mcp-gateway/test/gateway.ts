// Runs the real Worker in workerd (Miniflare), signs in like claude.ai does, and plays the Mac.
import { createHash, randomBytes } from 'node:crypto';
import { mkdtemp, readdir, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

import { build } from 'esbuild';
import { Miniflare, type WebSocket } from 'miniflare';

const ORIGIN = 'https://mcp.example.com';
const CALLBACK = 'https://claude.ai/api/mcp/auth_callback';
const PASSPHRASE = 'test-passphrase';
export const DEVICE_ID = 'test-mac';
export const DEVICE_SECRET = 'test-device-secret-0123456789abcdef';

export const sha256 = (s: string) => createHash('sha256').update(s);

export class Gateway {
  private readonly mf: Miniflare;
  private readonly dir: string;
  /** Everything the Worker printed. */
  readonly logs: string[] = [];

  private constructor(script: string, dir: string, device: { id: string; secretSha256: string } | undefined) {
    this.dir = dir;
    this.mf = new Miniflare({
      modules: true,
      script,
      compatibilityDate: '2026-07-01',
      kvNamespaces: ['OAUTH_KV'],
      kvPersist: join(dir, 'kv'),
      durableObjects: {
        AUTHORIZE_GUARD: { className: 'AuthorizeGuard', useSQLite: true },
        DEVICE_RELAY: { className: 'DeviceRelay', useSQLite: true },
      },
      durableObjectsPersist: join(dir, 'do'),
      bindings: {
        GATEWAY_PASSPHRASE: PASSPHRASE,
        ORIGIN_TOKEN: 'unused',
        ...(device && { RELAY_DEVICE_ID: device.id, RELAY_DEVICE_SECRET_SHA256: device.secretSha256 }),
      },
      handleRuntimeStdio: (stdout, stderr) => {
        for (const s of [stdout, stderr]) s.on('data', (d: Buffer) => this.logs.push(d.toString()));
      },
    });
  }

  /** `relay` changes how the Mac is registered. False makes a gateway without a relay. */
  static async start({
    relay = {},
  }: { relay?: { id?: string; secretSha256?: string } | false } = {}): Promise<Gateway> {
    const bundle = await build({
      entryPoints: [fileURLToPath(new URL('../src/index.ts', import.meta.url))],
      bundle: true,
      format: 'esm',
      target: 'es2022',
      external: ['cloudflare:*'],
      write: false,
    });
    const device = relay && {
      id: relay.id ?? DEVICE_ID,
      secretSha256: relay.secretSha256 ?? sha256(DEVICE_SECRET).digest('hex'),
    };
    const dir = await mkdtemp(join(tmpdir(), 'mojiroku-gateway-'));
    return new Gateway(bundle.outputFiles[0].text, dir, device || undefined);
  }

  /** The address of the local gateway, for a client outside this process. */
  async url(): Promise<URL> {
    return this.mf.ready;
  }

  async stop(): Promise<void> {
    await this.mf.dispose();
    await rm(this.dir, { recursive: true, force: true });
  }

  fetch(path: string, init?: Parameters<Miniflare['dispatchFetch']>[1]) {
    return this.mf.dispatchFetch(ORIGIN + path, { redirect: 'manual', ...init });
  }

  /** Registers a client, approves it with the passphrase and returns an access token. */
  async signIn(): Promise<string> {
    const json = { 'content-type': 'application/json' };
    const registered = await this.fetch('/register', {
      method: 'POST',
      headers: json,
      body: JSON.stringify({
        client_name: 'test',
        redirect_uris: [CALLBACK],
        token_endpoint_auth_method: 'none',
      }),
    });
    const { client_id } = (await registered.json()) as { client_id: string };
    const verifier = randomBytes(32).toString('base64url');
    const query = new URLSearchParams({
      response_type: 'code',
      client_id,
      redirect_uri: CALLBACK,
      scope: 'meetings.read',
      state: 's',
      code_challenge: sha256(verifier).digest('base64url'),
      code_challenge_method: 'S256',
    });
    const approved = await this.fetch(`/authorize?${query}`, {
      method: 'POST',
      headers: { 'content-type': 'application/x-www-form-urlencoded' },
      body: new URLSearchParams({ passphrase: PASSPHRASE }).toString(),
    });
    const code = new URL(approved.headers.get('location')!).searchParams.get('code')!;
    const token = await this.fetch('/token', {
      method: 'POST',
      headers: { 'content-type': 'application/x-www-form-urlencoded' },
      body: new URLSearchParams({
        grant_type: 'authorization_code',
        code,
        client_id,
        redirect_uri: CALLBACK,
        code_verifier: verifier,
      }).toString(),
    });
    return ((await token.json()) as { access_token: string }).access_token;
  }

  /** One /mcp call the way claude.ai makes it. */
  callMcp(token: string, body: unknown, headers: Record<string, string> = {}) {
    return this.fetch('/mcp', {
      method: 'POST',
      headers: {
        authorization: `Bearer ${token}`,
        'content-type': 'application/json',
        accept: 'application/json, text/event-stream',
        ...headers,
      },
      body: JSON.stringify(body),
    });
  }

  connectMac(headers: Record<string, string> = {}) {
    return this.fetch('/relay/connect', {
      headers: {
        upgrade: 'websocket',
        authorization: `Bearer ${DEVICE_SECRET}`,
        'mojiroku-device': DEVICE_ID,
        'mojiroku-relay-version': '1',
        ...headers,
      },
    });
  }

  /** Names of the files the Worker keeps on disk (KV and Durable Object storage) that hold `text`. */
  async storedFilesWith(text: string): Promise<string[]> {
    const files = await readdir(this.dir, { recursive: true, withFileTypes: true });
    const hits: string[] = [];
    for (const f of files.filter((f) => f.isFile())) {
      const path = join(f.parentPath, f.name);
      if ((await readFile(path)).includes(text)) hits.push(path);
    }
    return hits;
  }
}

/** The Mac's end of the relay, answering with whatever `answer` returns. */
export class FakeMac {
  readonly requests: any[] = [];
  private readonly socket: WebSocket;

  constructor(socket: WebSocket, answer: (request: any) => object | null) {
    this.socket = socket;
    socket.addEventListener('message', (e) => {
      const request = JSON.parse(e.data as string);
      this.requests.push(request);
      const reply = answer(request);
      if (reply) this.reply(request, reply);
    });
    socket.accept();
  }

  static async connect(gateway: Gateway, answer: (request: any) => object | null): Promise<FakeMac> {
    const res = await gateway.connectMac();
    if (res.status !== 101 || !res.webSocket) throw new Error(`relay refused the Mac: ${res.status}`);
    return new FakeMac(res.webSocket, answer);
  }

  reply(request: { id: string }, reply: object): void {
    this.socket.send(JSON.stringify({ type: 'response', id: request.id, ...reply }));
  }

  close(): void {
    this.socket.close(1000, 'bye');
  }
}
