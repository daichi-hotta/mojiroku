// The relay end to end in workerd: OAuth in front, a fake Mac behind (Issue #265).
import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';

import { requestHeaders, parseResponse } from '../src/relay-protocol.ts';
import { DEVICE_ID, DEVICE_SECRET, FakeMac, Gateway, sha256 } from './gateway.ts';

let gateway: Gateway;
let token: string;
before(async () => {
  gateway = await Gateway.start();
  token = await gateway.signIn();
});
after(() => gateway.stop());

const call = { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'x' } };
const reply = (body: unknown, headers = {}) => ({
  status: 200,
  headers: { 'content-type': 'application/json', ...headers },
  body: JSON.stringify(body),
});

test('a call reaches the Mac and its answer comes back', async () => {
  const mac = await FakeMac.connect(gateway, (r) =>
    reply({ jsonrpc: '2.0', id: 1, result: JSON.parse(r.body).method }, { 'mcp-session-id': 's1' }),
  );
  const res = await gateway.callMcp(token, call, { 'mcp-protocol-version': '2025-06-18' });
  assert.equal(res.status, 200);
  assert.equal(res.headers.get('mcp-session-id'), 's1');
  assert.deepEqual(await res.json(), { jsonrpc: '2.0', id: 1, result: 'tools/call' });
  const [request] = mac.requests;
  assert.equal(request.path, '/mcp');
  assert.equal(request.headers['mcp-protocol-version'], '2025-06-18');
  mac.close();
});

test('the claude.ai token never reaches the Mac, and the Mac cannot set cookies', async () => {
  const mac = await FakeMac.connect(gateway, () => reply({}, { 'set-cookie': 'a=b' }));
  const res = await gateway.callMcp(token, call, { cookie: 'c=d' });
  assert.equal(res.headers.get('set-cookie'), null);
  assert.ok(!JSON.stringify(mac.requests).includes(token));
  assert.equal(mac.requests[0].headers.cookie, undefined);
  mac.close();
});

test('parallel calls get their own answers, in any order', async () => {
  const mac = await FakeMac.connect(gateway, () => {
    // Answer nothing until both calls are here, then answer the later one first.
    if (mac.requests.length === 2) {
      for (const r of [...mac.requests].reverse()) mac.reply(r, reply({ echo: JSON.parse(r.body).id }));
    }
    return null;
  });
  const answers = await Promise.all(
    ['a', 'b'].map(async (id) => (await gateway.callMcp(token, { ...call, id })).json()),
  );
  assert.deepEqual(answers, [{ echo: 'a' }, { echo: 'b' }]);
  mac.close();
});

test('without a Mac, claude.ai sees the cause', async () => {
  const res = await gateway.callMcp(token, call);
  const json = (await res.json()) as any;
  assert.equal(json.id, 1);
  assert.equal(json.error.data.cause, 'mac_offline');
});

test('a Mac that disconnects mid-call fails that call at once', async () => {
  const mac = await FakeMac.connect(gateway, () => (setImmediate(() => mac.close()), null));
  const json = (await (await gateway.callMcp(token, call)).json()) as any;
  assert.equal(json.error.data.cause, 'mac_offline');
});

test('an answer that the Mac cannot send is named', async () => {
  for (const [status, cause] of [[413, 'too_large'], [502, 'relay_error']] as const) {
    const mac = await FakeMac.connect(gateway, () => ({ status, headers: {}, body: '' }));
    const json = (await (await gateway.callMcp(token, call)).json()) as any;
    assert.equal(json.error.data.cause, cause);
    mac.close();
  }
});

test('the largest answer a Mac sends (4 MiB) comes through whole', async () => {
  // Quotes and line breaks grow each time JSON wraps them.
  const text = 'あ"\n'.repeat(400_000);
  const mac = await FakeMac.connect(gateway, () => reply({ text }));
  const json = (await (await gateway.callMcp(token, call)).json()) as any;
  assert.ok(json.text === text);
  mac.close();
});

test('a failure inside the relay is named, not a bare HTTP 500', async () => {
  // Larger than one message to a Durable Object may be.
  const body = { ...call, params: { text: 'x'.repeat(33 * 1024 * 1024) } };
  const response = await gateway.callMcp(token, body);
  assert.equal(((await response.json()) as any).error.data.cause, 'relay_error');
});

test('a new connection of the same Mac replaces the old one', async () => {
  const old = await FakeMac.connect(gateway, () => reply('old'));
  const now = await FakeMac.connect(gateway, () => reply('new'));
  assert.equal(await (await gateway.callMcp(token, call)).json(), 'new');
  assert.equal(old.requests.length, 0);
  now.close();
});

test('only the registered Mac may connect', async () => {
  const wrong = 'x'.repeat(40);
  const cases: [Record<string, string>, number][] = [
    [{ authorization: `Bearer ${wrong}` }, 401],
    [{ authorization: '' }, 401],
    [{ 'mojiroku-device': 'someone-else' }, 401],
    [{ 'mojiroku-relay-version': '0' }, 400],
    [{ upgrade: '' }, 426],
  ];
  for (const [headers, status] of cases) {
    const res = await gateway.connectMac(headers);
    assert.equal(res.status, status, JSON.stringify(headers));
    await res.text();
  }
});

test('a call without a valid access token never reaches the Mac', async () => {
  const mac = await FakeMac.connect(gateway, () => reply({}));
  const res = await gateway.callMcp('not-a-token', call);
  assert.equal(res.status, 401);
  await res.text();
  assert.equal(mac.requests.length, 0);
  mac.close();
});

test('bodies are neither stored nor logged', async () => {
  const question = 'QUESTION-7f3a91';
  const answer = 'ANSWER-c0ffee42';
  const mac = await FakeMac.connect(gateway, () => reply({ text: answer }));
  const res = await gateway.callMcp(token, { ...call, params: { query: question } });
  assert.match(await res.text(), new RegExp(answer));
  mac.close();
  // A failed call logs its cause. It must not log the question either.
  await gateway.callMcp(token, { ...call, params: { query: question } }).then((r) => r.text());
  // The control: the log and the disk are really being read.
  assert.match(gateway.logs.join(''), /mac_offline/);
  assert.notDeepEqual(await gateway.storedFilesWith('meetings.read'), []);
  for (const text of [question, answer]) {
    assert.ok(!gateway.logs.join('').includes(text));
    assert.deepEqual(await gateway.storedFilesWith(text), []);
  }
});

test('with no device set, the relay is closed and /mcp still uses the tunnel', async () => {
  const off = await Gateway.start({ relay: false });
  try {
    assert.equal((await off.connectMac()).status, 401);
    const res = await off.callMcp(await off.signIn(), call);
    assert.equal(res.status, 500);
    assert.match(await res.text(), /ORIGIN_URL/);
  } finally {
    await off.stop();
  }
});

test('settings that no Mac could match leave the tunnel in use and say why', async () => {
  for (const relay of [{ secretSha256: 'not a hash' }, { id: 'two words' }]) {
    const broken = await Gateway.start({ relay });
    try {
      assert.equal((await broken.connectMac()).status, 401);
      assert.match(await (await broken.callMcp(await broken.signIn(), call)).text(), /ORIGIN_URL/);
      assert.match(broken.logs.join(''), /relay_misconfigured/);
    } finally {
      await broken.stop();
    }
  }
});

test('a line break after a stored setting does no harm', async () => {
  const relay = { id: `${DEVICE_ID}\n`, secretSha256: `${sha256(DEVICE_SECRET).digest('hex')}\n` };
  const stray = await Gateway.start({ relay });
  try {
    const mac = await FakeMac.connect(stray, () => reply({ ok: true }));
    const res = await stray.callMcp(await stray.signIn(), call);
    assert.deepEqual(await res.json(), { ok: true });
    mac.close();
  } finally {
    await stray.stop();
  }
});

test('malformed messages from the Mac are ignored', () => {
  const good = { type: 'response', id: 'a', status: 200, headers: {}, body: '' };
  assert.deepEqual(parseResponse(JSON.stringify(good)), good);
  const bad = [
    'not json',
    'null',
    JSON.stringify({ ...good, type: 'request' }),
    JSON.stringify({ ...good, status: 101 }),
    JSON.stringify({ ...good, status: '200' }),
    JSON.stringify({ ...good, headers: { a: 1 } }),
    JSON.stringify({ ...good, body: undefined }),
    new ArrayBuffer(4),
  ];
  for (const message of bad) assert.equal(parseResponse(message), null, String(message));
});

test('request headers are an allowlist', () => {
  const headers = new Headers({
    Accept: 'a',
    'Mcp-Method': 'tools/call',
    Authorization: 'secret',
    'CF-Connecting-IP': '192.0.2.1',
  });
  assert.deepEqual(requestHeaders(headers), { accept: 'a', 'mcp-method': 'tools/call' });
});
