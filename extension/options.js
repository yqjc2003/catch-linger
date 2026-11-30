const form = document.getElementById('settings');
const status = document.getElementById('status');
form.addEventListener('submit', async (event) => {
  event.preventDefault();
  try {
    const result = await chrome.runtime.sendMessage({ type: 'validate' });
    if (!result.ok) throw Error(result.error);
    status.textContent = '已连接本地客户端。';
  } catch (error) { status.textContent = error.message || '设置保存失败。'; }
});
