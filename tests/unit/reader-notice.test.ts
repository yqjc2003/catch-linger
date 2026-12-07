import { describe, expect, it } from 'vitest';
import { readerNoticePresentation } from '../../src/reader-notice.mjs';

describe('阅读区提示', () => {
  it('对保存的 AI 服务提示提供针对性的操作', () => {
    const notice = readerNoticePresentation('无法连接 AI 服务，请检查地址和网络；已保留提取的内容，可手工填写摘要和标签。', 'warning', true);
    expect(notice).toMatchObject({ title: 'AI 处理未完成', showAiActions: true });
    expect(notice.text).toContain('已保留提取的内容');
  });
  it('不把其他状态误标为 AI 服务故障', () => {
    expect(readerNoticePresentation('正文已保存。', 'success')).toMatchObject({ title: '操作完成', showAiActions: false });
    expect(readerNoticePresentation('正在后台读取网页', 'info')).toMatchObject({ title: '状态提示', showAiActions: false });
    expect(readerNoticePresentation('已取消导出。', 'info').title).toBe('状态提示');
    expect(readerNoticePresentation('AI 格式结果不完整，已保留原文。', 'warning', true).showAiActions).toBe(false);
    expect(readerNoticePresentation('', 'warning', true).showAiActions).toBe(false);
  });
});
