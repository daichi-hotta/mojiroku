// Test pure functions with node --test on Node 22.18+ without a Workers runtime.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { classifyOriginResponse, failureResponse, FAILURE_MESSAGES } from '../src/origin-errors.ts';

const none = new Headers();

test('Cloudflare and origin failures map to one cause each', () => {
  assert.equal(classifyOriginResponse(530, none), 'tunnel_down');
  assert.equal(classifyOriginResponse(502, none), 'origin_down');
  assert.equal(classifyOriginResponse(503, none), 'origin_down');
  assert.equal(classifyOriginResponse(504, none), 'timeout');
  assert.equal(classifyOriginResponse(524, none), 'timeout');
  assert.equal(classifyOriginResponse(401, none), 'origin_auth');
  assert.equal(classifyOriginResponse(403, none), 'origin_forbidden');
  const login = new Headers({ location: 'https://team.cloudflareaccess.com/cdn-cgi/access/login/x' });
  assert.equal(classifyOriginResponse(302, login), 'access_redirect');
});

test('answers the MCP client needs are passed through', () => {
  // Preserve successful responses, notifications and client errors including 404 session resets.
  for (const status of [200, 202, 400, 404, 405, 500]) {
    assert.equal(classifyOriginResponse(status, none), null, String(status));
  }
  // Pass through redirects outside Access.
  assert.equal(classifyOriginResponse(302, new Headers({ location: 'https://example.com/' })), null);
  assert.equal(classifyOriginResponse(302, new Headers({ location: 'https://evil.com/.cloudflareaccess.com/' })), null);
});

test('a JSON-RPC request gets a JSON-RPC error with the same id and the cause', async () => {
  const body = JSON.stringify({ jsonrpc: '2.0', id: 7, method: 'tools/call', params: {} });
  const res = failureResponse('tunnel_down', body);
  assert.equal(res.status, 200);
  assert.equal(res.headers.get('content-type'), 'application/json');
  const json = await res.json();
  assert.deepEqual(json, {
    jsonrpc: '2.0',
    id: 7,
    error: { code: -32000, message: FAILURE_MESSAGES.tunnel_down, data: { cause: 'tunnel_down' } },
  });
  assert.match(json.error.message, /7844/);
});

test('string ids and batches keep their ids; notifications in a batch get no answer', async () => {
  const body = JSON.stringify([
    { jsonrpc: '2.0', id: 'a', method: 'tools/list' },
    { jsonrpc: '2.0', method: 'notifications/initialized' },
    { jsonrpc: '2.0', id: 2, method: 'tools/call' },
  ]);
  const json = await failureResponse('origin_down', body).json();
  assert.deepEqual(
    json.map((e: { id: unknown }) => e.id),
    ['a', 2],
  );
});

test('requests without an id get the explanation in a 503', async () => {
  for (const body of [
    undefined,
    '',
    'not json',
    JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }),
  ]) {
    const res = failureResponse('origin_down', body);
    assert.equal(res.status, 503, String(body));
    assert.equal(res.headers.get('retry-after'), '60');
    const json = await res.json();
    assert.equal(json.error, 'origin_down');
    assert.equal(json.error_description, FAILURE_MESSAGES.origin_down);
  }
});
