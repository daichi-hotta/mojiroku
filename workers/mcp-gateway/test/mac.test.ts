// The gateway against the real mojiroku-mcp, so that the two ends of the protocol cannot drift apart.
// Needs a built binary, so it runs only when MOJIROKU_MCP_BIN points at one:
//   cargo build -p mojiroku-mcp
//   MOJIROKU_MCP_BIN=../../target/debug/mojiroku-mcp npm test
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';

import { DEVICE_ID, DEVICE_SECRET, Gateway } from './gateway.ts';

const bin = process.env.MOJIROKU_MCP_BIN;

test('claude.ai to gateway to mojiroku-mcp and back', { skip: !bin && 'MOJIROKU_MCP_BIN is not set' }, async () => {
  const gateway = await Gateway.start();
  const relay = `ws://127.0.0.1:${(await gateway.url()).port}/relay/connect`;
  // A path with no database: tools/list needs none, and no real meeting is opened.
  const start = () => {
    const process_ = spawn(bin!, ['--relay', relay, '--device', DEVICE_ID, '--db', '/nonexistent/mojiroku.db'], {
      env: { ...process.env, MOJIROKU_RELAY_SECRET: DEVICE_SECRET },
      stdio: ['ignore', 'ignore', 'pipe'],
    });
    const mac = { log: '', stop: () => process_.kill() };
    process_.stderr.on('data', (d) => (mac.log += d));
    return mac;
  };
  const logged = async (mac: { log: string }, text: string) => {
    for (let i = 0; !mac.log.includes(text) && i < 100; i++) await sleep(100);
    assert.ok(mac.log.includes(text), `"${text}" is not in: ${mac.log}`);
  };
  const replaced = start();
  const macs = [replaced];
  try {
    await logged(replaced, 'connected to the relay');
    const mac = start();
    macs.push(mac);
    await logged(mac, 'connected to the relay');
    // The older one is told why, and waits a minute before it tries again.
    await logged(replaced, 'another process connected with the same device ID');
    const token = await gateway.signIn();
    const call = async (method: string, params: object) =>
      (await gateway.callMcp(token, { jsonrpc: '2.0', id: 1, method, params }, {
        'mcp-protocol-version': '2025-06-18',
      })).json() as any;
    const init = await call('initialize', {
      protocolVersion: '2025-06-18',
      capabilities: {},
      clientInfo: { name: 'test', version: '0' },
    });
    assert.equal(init.result?.protocolVersion, '2025-06-18', JSON.stringify(init) + mac.log);
    const { result } = await call('tools/list', {});
    assert.deepEqual(result.tools.map((t: any) => t.name).sort(), [
      'get_meeting',
      'get_series_digest',
      'list_open_todos',
      'list_recent_meetings',
      'search_meetings',
    ]);
  } finally {
    for (const mac of macs) mac.stop();
    await gateway.stop();
  }
});
