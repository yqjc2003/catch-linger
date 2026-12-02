// Opt-in Windows end-to-end test. Uses an isolated data directory under src-tauri/target.
import { copyFileSync, mkdtempSync, mkdirSync, realpathSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import { createServer as createNetServer } from 'node:net';
import { DatabaseSync } from 'node:sqlite';
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { dirname, join, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { capture } from '../skills/catch-and-linger/scripts/capture.mjs';

if (process.platform !== 'win32') throw new Error('此联调脚本目前仅支持 Windows。');
const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const target = realpathSync(join(root, 'src-tauri', 'target'));
const temporary = realpathSync(mkdtempSync(join(target, 'mcp-smoke-')));
if (!temporary.toLowerCase().startsWith(`${target.toLowerCase()}${sep}`)) throw new Error('测试目录不在预期范围。');
const binary = process.env.CATCHLINGER_SMOKE_BINARY || join(target, 'release', 'catchlinger-desktop.exe');
let app; let fixture; let bridge;
const previous = { data: process.env.CATCHLINGER_DATA_DIR, url: process.env.CATCHLINGER_MCP_URL };
try {
  const check = createNetServer();
  await new Promise((resolvePromise, reject) => { check.once('error', reject); check.listen(46917, '127.0.0.1', resolvePromise); });
  await new Promise((resolvePromise) => check.close(resolvePromise));
  const db = new DatabaseSync(join(temporary, 'catchlinger.sqlite3'));
  db.exec("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL); INSERT INTO settings VALUES ('mcp_enabled', '1');");
  db.close();
  fixture = createServer((_req, res) => { res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' }); res.end('<title>本地联调文章</title><article><h1>本地联调文章</h1><p>隔离测试正文。</p></article>'); });
  await new Promise((resolvePromise) => fixture.listen(0, '127.0.0.1', resolvePromise));
  const address = fixture.address();
  if (!address || typeof address === 'string') throw new Error('无法启动测试网页。');
  mkdirSync(join(temporary, 'webview'), { recursive: true });
  app = spawn(binary, [], { windowsHide: true, stdio: 'ignore', env: { ...process.env, CATCHLINGER_DATA_DIR: temporary, WEBVIEW2_USER_DATA_FOLDER: join(temporary, 'webview') } });
  let ready = false;
  for (let attempt = 0; attempt < 100; attempt++) {
    if (app.exitCode !== null) throw new Error('隔离客户端提前退出。');
    try { const response = await fetch('http://127.0.0.1:46917/mcp'); if (response.status !== 403) { ready = true; break; } } catch { /* 等待启动 */ }
    await new Promise((resolvePromise) => setTimeout(resolvePromise, 300));
  }
  if (!ready) throw new Error('隔离客户端未能启动 MCP。');
  const bridgePath = join(temporary, 'cl-mcp.exe');
  copyFileSync(binary, bridgePath);
  bridge = spawn(bridgePath, [], { windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'], env: { ...process.env, CATCHLINGER_DATA_DIR: temporary } });
  const lines = createInterface({ input: bridge.stdout });
  const responses = lines[Symbol.asyncIterator]();
  const call = async (message) => {
    bridge.stdin.write(`${JSON.stringify(message)}\n`);
    const result = await Promise.race([responses.next(), new Promise((_, reject) => setTimeout(() => reject(new Error('stdio MCP 响应超时')), 15000))]);
    if (result.done) throw new Error('stdio MCP 进程提前退出。');
    const response = JSON.parse(result.value);
    if (response.error) throw new Error(`stdio MCP 失败：${response.error.message}`);
    return response;
  };
  const initialized = await call({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-11-25', capabilities: {}, clientInfo: { name: 'smoke', version: '1' } } });
  if (!initialized.result?.protocolVersion) throw new Error('stdio MCP 握手失败。');
  bridge.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' })}\n`);
  const listed = await call({ jsonrpc: '2.0', id: 2, method: 'tools/list', params: {} });
  if (!listed.result?.tools?.some((tool) => tool.name === 'catchlinger_list_tags')) throw new Error('stdio MCP 工具列表失败。');
  const tags = await call({ jsonrpc: '2.0', id: 3, method: 'tools/call', params: { name: 'catchlinger_list_tags', arguments: {} } });
  if (tags.result?.isError) throw new Error('stdio MCP 工具调用失败。');
  bridge.stdin.end();
  await new Promise((resolvePromise, reject) => { bridge.once('exit', (code) => code === 0 ? resolvePromise() : reject(new Error(`stdio MCP 异常退出：${code}`))); });
  bridge = undefined;
  const rejected = await fetch('http://127.0.0.1:46917/mcp', { method: 'POST', headers: { Origin: 'https://example.com', 'Content-Type': 'application/json' }, body: '{}' });
  if (rejected.status !== 403) throw new Error('未拒绝不可信来源。');
  const extensionOrigin = 'chrome-extension://abcdefghijklmnopabcdefghijklmnop';
  const preflight = await fetch('http://127.0.0.1:46917/mcp', { method: 'OPTIONS', headers: { Origin: extensionOrigin, 'Access-Control-Request-Method': 'POST', 'Access-Control-Request-Headers': 'content-type' } });
  if (preflight.status !== 204 || preflight.headers.get('access-control-allow-origin') !== extensionOrigin) throw new Error('浏览器扩展预检失败。');
  process.env.CATCHLINGER_DATA_DIR = temporary;
  delete process.env.CATCHLINGER_MCP_URL;
  const url = `http://127.0.0.1:${address.port}/article`;
  const [first, second] = await capture([url, url]);
  if (first.status !== 'created' || second.status !== 'exists') throw new Error('MCP 收录或重复保护失败。');
  const verify = new DatabaseSync(join(temporary, 'catchlinger.sqlite3'), { readOnly: true });
  const row = verify.prepare('SELECT title, body FROM items WHERE url = ?').get(url);
  verify.close();
  if (row?.title !== '本地联调文章' || !String(row.body).includes('隔离测试正文')) throw new Error('正文没有正确保存到隔离数据库。');
  process.stdout.write('本地 MCP 联调通过：stdio 握手、工具调用、来源检查、收录正文和重复保护正常。\n');
} finally {
  if (previous.data === undefined) delete process.env.CATCHLINGER_DATA_DIR; else process.env.CATCHLINGER_DATA_DIR = previous.data;
  if (previous.url === undefined) delete process.env.CATCHLINGER_MCP_URL; else process.env.CATCHLINGER_MCP_URL = previous.url;
  if (bridge && bridge.exitCode === null) { bridge.kill(); await new Promise((resolvePromise) => bridge.once('exit', resolvePromise)); }
  if (app && app.exitCode === null) { app.kill(); await new Promise((resolvePromise) => app.once('exit', resolvePromise)); }
  if (fixture) await new Promise((resolvePromise) => fixture.close(resolvePromise));
  if (realpathSync(temporary).toLowerCase().startsWith(`${target.toLowerCase()}${sep}`)) rmSync(temporary, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 });
}
