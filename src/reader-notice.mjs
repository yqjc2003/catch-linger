export function readerNoticePresentation(message, kind = 'warning', allowActions = false) {
  const text = String(message || '').trim();
  const aiIssue = allowActions && /AI\s*(?:服务|模型)/i.test(text);
  return {
    text,
    title: aiIssue ? 'AI 处理未完成' : ({ warning: '处理提醒', info: '状态提示', success: '操作完成' })[kind],
    showAiActions: !!text && aiIssue,
  };
}
