const endpoint = 'http://127.0.0.1:46917/mcp';

async function request(method, params, id) {
  let response;
  try {
    response = await fetch(endpoint, { method: 'POST', redirect: 'error', headers: { 'Content-Type': 'application/json', Accept: 'application/json, text/event-stream', 'MCP-Protocol-Version': '2025-11-25' }, body: JSON.stringify({ jsonrpc: '2.0', method, params, ...(id === undefined ? {} : { id }) }), signal: AbortSignal.timeout(300000) });
  } catch { throw Error('无法连接客户端，请启动CatchLinger并在 MCP 设置中启用本地服务。'); }
  if (!response.ok) throw Error(`连接客户端失败（${response.status}）。`);
  if (response.status === 202) return null;
  const data = await response.json();
  if (data.error) throw Error(data.error.message || '客户端请求失败。');
  return data.result;
}
async function capture(tab) {
  const url = new URL(tab?.url);
  if (!['http:', 'https:'].includes(url.protocol)) throw Error('仅支持收录 HTTP(S) 网页。');
  const readPage = async () => (await chrome.scripting.executeScript({ target: { tabId: tab.id }, files: ['capture-page.js'] }))[0].result;
  let page = await readPage();
  if (!page || page.state === 'loading' || page.state === 'waiting') throw Error('页面尚未加载完成，请稍后重试。');
  if (page.state === 'verification') throw Error('请先完成登录或验证，返回目标页面后重试。');
  if (page.state === 'deleted') throw Error('页面内容已被删除。');
  if (page.error) throw Error(page.error);
  if (page.url !== url.href) throw Error('页面地址已改变，请重新收录。');
  const [{ result: preparation }] = await chrome.scripting.executeScript({ target: { tabId: tab.id }, files: ['prepare-page.js'] });
  if (!preparation || preparation.changed) throw Error('页面地址已改变，请重新收录。');
  page = await readPage();
  if (!page || page.state || page.error || page.url !== url.href) throw Error(page?.error || '页面状态已改变，请确认页面加载完成后重试。');
  page.incomplete = preparation.incomplete;
  await request('initialize', { protocolVersion: '2025-11-25', capabilities: {}, clientInfo: { name: 'catchlinger-browser-extension', version: '1.0.0' } }, 1);
  await request('notifications/initialized', {}, undefined);
  const result = await request('tools/call', { name: 'catchlinger_save', arguments: { url: url.href, page } }, 2);
  if (result?.isError) throw Error(result.content?.[0]?.text || '收录失败。');
  const data = JSON.parse(result.content[0].text);
  return data.status === 'exists' ? '链接已收录。' : data.warning || '已保存到本地客户端。';
}
async function captureAndReport(tab) {
  const tabId = tab?.id;
  const badge = (text, title, color) => {
    if (tabId === undefined) return;
    chrome.action.setBadgeText({ tabId, text });
    chrome.action.setBadgeBackgroundColor({ tabId, color });
    chrome.action.setTitle({ tabId, title });
  };
  badge('…', '正在收录…', '#666666');
  try { badge('✓', await capture(tab), '#23834b'); }
  catch (error) { badge('!', error.message || '收录失败。', '#b42318'); }
}
chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({ id: 'capture', title: '收录', contexts: ['page'] });
});
chrome.action.onClicked.addListener(captureAndReport);
chrome.contextMenus.onClicked.addListener((info, tab) => {
  if (info.menuItemId === 'capture') captureAndReport(tab);
});
