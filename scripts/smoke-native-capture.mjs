import { copyFileSync, mkdtempSync, realpathSync, rmSync } from 'node:fs';
import { spawn } from 'node:child_process';
import { join, resolve, sep } from 'node:path';
import { DatabaseSync } from 'node:sqlite';

const target = realpathSync(resolve('src-tauri/target'));
const dir = realpathSync(mkdtempSync(join(target, 'native-smoke-')));
if (!dir.toLowerCase().startsWith(`${target.toLowerCase()}${sep}`)) throw Error('测试目录越界');
try {
  const exe = join(dir, 'cl-native.exe');
  copyFileSync(process.env.CATCHLINGER_SMOKE_BINARY || join(target, 'release/catchlinger-desktop.exe'), exe);
  const url = 'https://example.com/native-capture';
  const page = { url, title: '本机收录测试', html: '<article><h1>本机收录测试</h1><p>这是来自浏览器的独立收录正文。</p></article>', text: '这是来自浏览器的独立收录正文。', metadata: '' };
  async function send(message) {
    const body = Buffer.from(JSON.stringify(message));
    const header = Buffer.alloc(4); header.writeUInt32LE(body.length);
    const child = spawn(exe, [], { windowsHide: true, env: { ...process.env, CATCHLINGER_DATA_DIR: dir }, stdio: ['pipe', 'pipe', 'pipe'] });
    const chunks = []; const errors = [];
    child.stdout.on('data', b => chunks.push(b)); child.stderr.on('data', b => errors.push(b));
    child.stdin.end(Buffer.concat([header, body]));
    const code = await new Promise((resolvePromise, reject) => {
      const timer = setTimeout(() => { child.kill(); reject(Error('本机收录超时')); }, 45000);
      child.on('error', reject); child.on('exit', c => { clearTimeout(timer); resolvePromise(c); });
    });
    const output = Buffer.concat(chunks);
    if (output.length < 4 || output.readUInt32LE(0) !== output.length - 4) throw Error(`响应格式错误：${code} ${Buffer.concat(errors)}`);
    return JSON.parse(output.subarray(4).toString());
  }
  const first = await send({ url, page });
  if (!first.ok || first.data.status !== 'created') throw Error(`收录失败：${JSON.stringify(first)}`);
  const second = await send({ url, page });
  if (!second.ok || second.data.status !== 'exists') throw Error('重复保护失败');
  const invalid = await send({ url: 'file:///test' });
  if (invalid.ok) throw Error('应拒绝非 HTTP 网址');
  const db = new DatabaseSync(join(dir, 'catchlinger.sqlite3'), { readOnly: true });
  const row = db.prepare('SELECT title, body FROM items WHERE url = ?').get(url); db.close();
  if (!row || !row.body.includes('独立收录正文')) throw Error('网页正文未保存');
  process.stdout.write('本机消息收录、正文保存、重复保护和无效网址检查通过。\n');
} finally {
  if (dir.toLowerCase().startsWith(`${target.toLowerCase()}${sep}`)) rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
}
