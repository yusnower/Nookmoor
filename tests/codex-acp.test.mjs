// Exercise the actual bundled code with no login, network or installed Codex.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import fs from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { after, test } from 'node:test';
import { pathToFileURL } from 'node:url';

const root = fs.mkdtempSync(join(tmpdir(), 'nookmoor-adapter-'));
after(() => fs.rmSync(root, { recursive: true, force: true }));
const bundle = fs.readFileSync(new URL('../src-tauri/vendor/codex-acp/index.js', import.meta.url), 'utf8');

// Only the executable entry point changes for unit tests. The CLI test runs
// the entire, unmodified bundle with a local app-server stub instead.
const boundary = bundle.lastIndexOf('\n// src/index.ts\n');
assert.ok(boundary > 0);
const library = join(root, 'adapter-library.mjs');
fs.writeFileSync(library, bundle.slice(0, boundary) +
  '\nexport { zInitializeRequest, compile, writeModelCatalog, CodexAcpClient };\n');
const { zInitializeRequest, compile, writeModelCatalog, CodexAcpClient } = await import(pathToFileURL(library).href);

test('interpreted ACP validation retains defaults and rejects malformed requests', () => {
  const value = zInitializeRequest.parse({ protocolVersion: 1 });
  assert.equal(value.clientCapabilities.fs.writeTextFile, false);
  assert.equal(value.clientCapabilities.terminal, false);
  assert.equal(zInitializeRequest.safeParse({ protocolVersion: 'invalid' }).success, false);
  assert.equal(compile(zInitializeRequest), zInitializeRequest);
  assert.throws(() => compile(zInitializeRequest, { strict: true }), /runtime parser/);
});

const catalog = { models: [{ slug: 'offline-model' }] };
test('equal catalogs get different private files and still compare equal', () => {
  const first = writeModelCatalog(catalog);
  const second = writeModelCatalog(catalog);
  const other = writeModelCatalog({ models: [] });
  assert.notEqual(first, second);
  assert.deepEqual(JSON.parse(fs.readFileSync(second, 'utf8')), catalog);
  if (process.platform !== 'win32') assert.equal(fs.statSync(second).mode & 0o777, 0o600);
  const client = { gatewayConfig: { modelCatalog: first } };
  const same = (modelCatalog) => CodexAcpClient.prototype.hasModelCatalog.call(client, { modelCatalog });
  assert.equal(same(second), true);
  assert.equal(same(other), false);
  assert.equal(same(null), false);
});

test('exclusive catalog creation rejects collisions and cleans up failed writes', () => {
  const write = fs.writeFileSync;
  const sentinel = join(root, 'sentinel');
  write(sentinel, 'unchanged');
  for (const kind of ['file', 'symlink', 'write error']) {
    if (kind === 'symlink' && process.platform === 'win32') continue;
    let revision;
    // Interpose at the actual write, after the private directory is created.
    fs.writeFileSync = (file, content, options) => {
      revision = dirname(file);
      if (kind === 'symlink') fs.symlinkSync(sentinel, file);
      else write(file, 'partial');
      if (kind === 'write error') throw new Error('simulated write error');
      return write(file, content, options);
    };
    syncBuiltinESMExports();
    try {
      assert.throws(() => writeModelCatalog(catalog),
        kind === 'write error' ? /simulated write error/ : { code: 'EEXIST' });
    } finally {
      fs.writeFileSync = write;
      syncBuiltinESMExports();
    }
    assert.equal(fs.existsSync(revision), false);
    assert.equal(fs.readFileSync(sentinel, 'utf8'), 'unchanged');
  }
});

test('offline ACP initialize succeeds through the shipped adapter', { timeout: 15000 }, async () => {
  const entry = join(root, 'codex-acp.mjs');
  fs.writeFileSync(entry, bundle);
  // With CODEX_PATH set to the current Node binary, its first argument
  // ("app-server") resolves to this script inside the isolated test directory.
  fs.writeFileSync(join(root, 'app-server'), `
    const lines = require('node:readline').createInterface({ input: process.stdin });
    lines.on('line', line => {
      const { id, method } = JSON.parse(line);
      if (id == null) return;
      let result = {};
      if (method === 'initialize') result = { userAgent: 'fixture', codexHome: process.cwd() };
      if (method === 'experimentalFeature/list') result = { data: [], nextCursor: null };
      if (method === 'account/read') result = { account: null, requiresOpenaiAuth: false };
      console.log(JSON.stringify({ id, result }));
    });
  `);
  const child = spawn(process.execPath, ['--disallow-code-generation-from-strings', entry], {
    cwd: root,
    env: {
      HOME: root, USERPROFILE: root, CODEX_HOME: root, CODEX_PATH: process.execPath,
      PATH: dirname(process.execPath), SystemRoot: process.env.SystemRoot, PATHEXT: process.env.PATHEXT,
      TMP: root, TEMP: root, TMPDIR: root,
    },
    timeout: 10000,
  });
  const closed = once(child, 'close');
  let stderr = '';
  child.stderr.setEncoding('utf8').on('data', chunk => { stderr += chunk; });
  const lines = createInterface({ input: child.stdout });
  try {
    child.stdin.write(JSON.stringify({
      jsonrpc: '2.0', id: 1, method: 'initialize',
      params: { protocolVersion: 1, clientInfo: { name: 'nookmoor-test', version: '1' }, clientCapabilities: {} },
    }) + '\n');
    let response;
    for await (const line of lines) {
      const message = JSON.parse(line);
      if (message.id === 1) {
        response = message;
        break;
      }
    }
    assert.ok(response, stderr);
    assert.equal(response.error, undefined);
    assert.equal(response.result.protocolVersion, 1);
    assert.equal(response.result.agentInfo.name, '@agentclientprotocol/codex-acp');
    assert.equal(response.result.agentCapabilities.promptCapabilities.image, true);
  } finally {
    child.stdin.end();
    const [code] = await closed;
    assert.equal(code, 0, stderr);
  }
});
