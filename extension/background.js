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
  const payload = { url: url.href, page };
  if (new TextEncoder().encode(JSON.stringify(payload)).length > 32 * 1024 * 1024) throw Error('页面内容过大，无法收录。');
  let result;
  try { result = await chrome.runtime.sendNativeMessage('tech.sxyicheng.catchlinger', payload); }
  catch { throw Error('无法连接本机收录程序，请重新安装最新版 CatchLinger。'); }
  if (!result?.ok) throw Error(result?.error || '收录失败。');
  const data = result.data;
  return data.status === 'exists' ? '链接已收录。' : data.warning || '已保存到本地收藏。';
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
