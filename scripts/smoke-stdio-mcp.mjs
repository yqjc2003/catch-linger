// Windows end-to-end test: an isolated stdio server without the desktop app.
import { copyFileSync, mkdtempSync, readFileSync, realpathSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { dirname, join, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { DatabaseSync } from 'node:sqlite';

if (process.platform !== 'win32') throw new Error('此联调脚本目前仅支持 Windows。');
const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const target = realpathSync(join(root, 'src-tauri', 'target'));
const temporary = realpathSync(mkdtempSync(join(target, 'stdio-smoke-')));
if (!temporary.toLowerCase().startsWith(`${target.toLowerCase()}${sep}`)) throw new Error('测试目录不在预期范围。');
const binary = process.env.CATCHLINGER_SMOKE_BINARY || join(target, 'release', 'catchlinger-desktop.exe');
let child; let fixture;
try {
  const bridge = join(temporary, 'cl-mcp.exe');
  copyFileSync(binary, bridge);
  fixture = createServer((_req, res) => { res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' }); res.end('<title>独立收录测试</title><article><h1>独立收录测试</h1><p>隔离测试正文。</p></article>'); });
  await new Promise((resolvePromise) => fixture.listen(0, '127.0.0.1', resolvePromise));
  const address = fixture.address();
  if (!address || typeof address === 'string') throw new Error('无法启动测试网页。');
  child = spawn(bridge, [], { windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'], env: { ...process.env, CATCHLINGER_DATA_DIR: temporary } });
  let stderr = ''; child.stderr.on('data', (chunk) => { stderr += chunk; });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const call = async (message) => {
    child.stdin.write(`${JSON.stringify(message)}\n`);
    let timer;
    try {
      const line = await Promise.race([lines.next(), new Promise((_, reject) => { timer = setTimeout(() => reject(new Error('stdio MCP 响应超时')), 30000); })]);
      if (line.done) throw new Error(`stdio MCP 提前退出：${stderr}`);
      const response = JSON.parse(line.value);
      if (response.error) throw new Error(response.error.message);
      return response.result;
    } finally { clearTimeout(timer); }
  };
  const init = await call({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-11-25', capabilities: {}, clientInfo: { name: 'smoke', version: '1' } } });
  if (!init.protocolVersion) throw new Error('stdio 初始化失败');
  child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' })}\n`);
  const tools = await call({ jsonrpc: '2.0', id: 2, method: 'tools/list', params: {} });
  if (!tools.tools.some((tool) => tool.name === 'catchlinger_save')) throw new Error('缺少收录工具');
  const url = `http://127.0.0.1:${address.port}/article?secret=test-sensitive-query`;
  const save = await call({ jsonrpc: '2.0', id: 3, method: 'tools/call', params: { name: 'catchlinger_save', arguments: { url } } });
  if (save.isError || JSON.parse(save.content[0].text).status !== 'created') throw new Error('独立收录失败');
  const duplicate = await call({ jsonrpc: '2.0', id: 4, method: 'tools/call', params: { name: 'catchlinger_save', arguments: { url } } });
  if (JSON.parse(duplicate.content[0].text).status !== 'exists') throw new Error('重复收录保护失败');
  const search = await call({ jsonrpc: '2.0', id: 5, method: 'tools/call', params: { name: 'catchlinger_search', arguments: { query: '独立收录测试' } } });
  if (search.isError || !search.content[0].text.includes('独立收录测试')) throw new Error('独立搜索失败');
  const db = new DatabaseSync(join(temporary, 'catchlinger.sqlite3'), { readOnly: true });
  const row = db.prepare('SELECT title, body FROM items WHERE url = ?').get(url); db.close();
  if (row?.title !== '独立收录测试' || !String(row.body).includes('隔离测试正文')) throw new Error('数据未保存到本地数据库');
  child.stdin.end();
  await new Promise((resolvePromise, reject) => { child.once('exit', (code) => code === 0 ? resolvePromise() : reject(new Error(`stdio 退出失败：${code} ${stderr}`))); });
  child = undefined;
  const logText = readFileSync(join(temporary, 'logs', 'cl-mcp.log'), 'utf8');
  const events = logText.trim().split('\n').map((line) => JSON.parse(line));
  if (!events.some((entry) => entry.event === 'process_started') || !events.some((entry) => entry.event === 'save_result' && entry.details.status === 'created') || !events.some((entry) => entry.event === 'save_result' && entry.details.status === 'exists') || !events.some((entry) => entry.event === 'tool_completed' && entry.details.tool === 'catchlinger_search') || !events.some((entry) => entry.event === 'process_stopped')) throw new Error('stdio MCP 调用日志不完整');
  if (logText.includes('test-sensitive-query') || logText.includes('隔离测试正文')) throw new Error('stdio MCP 日志包含不应记录的数据');
  process.stdout.write('独立 stdio MCP 握手、收录、重复保护、搜索、数据库和脱敏日志检查通过。\n');
} finally {
  if (child && child.exitCode === null) { child.kill(); await new Promise((resolvePromise) => child.once('exit', resolvePromise)); }
  if (fixture) await new Promise((resolvePromise) => fixture.close(resolvePromise));
  if (realpathSync(temporary).toLowerCase().startsWith(`${target.toLowerCase()}${sep}`)) rmSync(temporary, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 });
}
