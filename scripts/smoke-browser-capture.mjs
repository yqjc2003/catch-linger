// Real WebView2 end-to-end check, with isolated collection and browser profile.
import { copyFileSync, mkdtempSync, realpathSync, rmSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { join, resolve, sep } from 'node:path';
import { DatabaseSync } from 'node:sqlite';

const target = realpathSync(resolve('src-tauri/target'));
const temporary = realpathSync(mkdtempSync(join(target, 'browser-smoke-')));
if (!temporary.startsWith(target + sep)) throw new Error('测试目录越界');
let child;
let fixture;
try {
  const bridge = join(temporary, 'cl-mcp.exe');
  copyFileSync(process.env.CATCHLINGER_SMOKE_BINARY || join(target, 'release/catchlinger-desktop.exe'), bridge);
  fixture = createServer((req, res) => {
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
    if (req.url === '/resources') {
      res.end(`<script>
        setTimeout(() => {
          document.title = '开发资源站';
          document.head.insertAdjacentHTML('beforeend', '<meta name="description" content="查找开源开发工具和教程。">');
          document.body.innerHTML = '<main><article><h2>工具</h2><a href="/tools">工具目录</a></article><article><h2>教程</h2><a href="/guides">教程目录</a></article></main>';
        }, 1000);
      </script>`);
      return;
    }
    // No title/body in the HTTP source. A redirect and delayed JS render are
    // required, just as with a client-rendered article or an authenticated page.
    if (req.url === '/start') { res.end('<script>document.cookie="capture_session=ready; path=/"; location.replace("/article")</script>'); return; }
    if (!req.headers.cookie?.includes('capture_session=ready')) { res.end('<body>缺少浏览器会话</body>'); return; }
    res.end(`<!doctype html><html><head><script>
      addEventListener('DOMContentLoaded', () => {
        document.title = '安全验证';
        document.body.textContent = '正在验证访问环境，请等待。'.repeat(8);
      });
      setTimeout(() => {
        document.title = '浏览器动态文章';
        document.body.innerHTML = '<nav>无关导航</nav><article><h1>延迟渲染标题</h1><p>' + '这是 JavaScript 渲染的正文，原始 HTTP 响应不包含可读取的文章。'.repeat(6) + '</p><a href="/relative">相对链接</a><pre><code>const answer = 42;</code></pre><table><tr><th>名称</th></tr><tr><td>表格内容</td></tr></table></article>';
      }, 1500);
    </script></head><body></body></html>`);
  });
  await new Promise(resolvePromise => fixture.listen(0, '127.0.0.1', resolvePromise));
  const url = `http://127.0.0.1:${fixture.address().port}/start`;
  child = spawn(bridge, [], { windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'], env: { ...process.env, CATCHLINGER_DATA_DIR: temporary, WEBVIEW2_USER_DATA_FOLDER: join(temporary, 'webview') } });
  let stderr = ''; child.stderr.on('data', chunk => { stderr += chunk; });
  const pending = new Map(); let id = 0;
  createInterface({ input: child.stdout }).on('line', line => {
    const response = JSON.parse(line); const request = pending.get(response.id);
    if (request) { pending.delete(response.id); clearTimeout(request.timer); response.error ? request.reject(new Error(response.error.message)) : request.resolve(response.result); }
  });
  const call = (method, params) => new Promise((resolvePromise, reject) => {
    const number = ++id;
    const timer = setTimeout(() => { pending.delete(number); reject(new Error(`浏览器测试超时：${stderr}`)); }, 45000);
    pending.set(number, { resolve: resolvePromise, reject, timer });
    child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: number, method, params }) + '\n');
  });
  await call('initialize', { protocolVersion: '2025-11-25', capabilities: {}, clientInfo: { name: 'browser-smoke', version: '1' } });
  child.stdin.write(JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }) + '\n');
  const result = await call('tools/call', { name: 'catchlinger_save', arguments: { url } });
  if (result.isError) throw new Error(JSON.stringify(result));
  const saved = JSON.parse(result.content[0].text);
  if (saved.status !== 'created' || saved.title !== '浏览器动态文章') throw new Error(`动态网页提取失败：${JSON.stringify(saved)} ${stderr}`);
  const portalUrl = url.replace('/start', '/resources');
  const portal = await call('tools/call', { name: 'catchlinger_save', arguments: { url: portalUrl } });
  if (portal.isError) throw new Error(JSON.stringify(portal));
  const db = new DatabaseSync(join(temporary, 'catchlinger.sqlite3'), { readOnly: true });
  const item = db.prepare('SELECT title, body, summary, content_type FROM items WHERE url = ?');
  const row = item.get(url);
  const portalRow = item.get(portalUrl); db.close();
  if (row.content_type !== 'article' || !row.body.includes('JavaScript 渲染的正文') || !row.body.includes('const answer = 42;') || !row.body.includes('表格内容') || !row.body.includes(url.replace('/start', '/relative')) || row.body.includes('无关导航')) throw new Error('渲染后正文、代码、表格或链接未正确保存');
  if (portalRow?.content_type !== 'website' || portalRow.title !== '开发资源站' || portalRow.summary !== '查找开源开发工具和教程。' || portalRow.body !== '') throw new Error(`动态资源站应保存简介和链接：${JSON.stringify(portalRow)}`);
  const duplicate = await call('tools/call', { name: 'catchlinger_save', arguments: { url } });
  if (JSON.parse(duplicate.content[0].text).status !== 'exists') throw new Error('重复保护失败');
  const exit = new Promise((resolvePromise, reject) => {
    const timer = setTimeout(() => reject(new Error('stdio 未正常退出')), 10000);
    child.once('exit', code => { clearTimeout(timer); code === 0 ? resolvePromise() : reject(new Error(`stdio 退出失败 ${code} ${stderr}`)); });
  });
  child.stdin.end(); await exit;
  const log = readFileSync(join(temporary, 'logs/cl-mcp.log'), 'utf8');
  if (!log.includes('process_stopped')) throw new Error('stdio 未写入退出日志');
  process.stdout.write('WebView2 联调通过：动态文章保存正文、代码、表格和相对链接，动态资源站只保存简介和链接，重复保护及 stdio 退出正常。\n');
} finally {
  if (child?.exitCode === null) { child.kill(); await new Promise(resolvePromise => child.once('exit', resolvePromise)); }
  if (fixture) await new Promise(resolvePromise => fixture.close(resolvePromise));
  if (realpathSync(temporary).startsWith(target + sep)) rmSync(temporary, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
}
