import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { describe, expect, it } from 'vitest';

const script = readFileSync(new URL('../../extension/prepare-page.js', import.meta.url), 'utf8');

async function prepare(infinite: boolean, options: { url?: string; postBottom?: number | null } = {}) {
  let now = 0;
  const root = { scrollHeight: 1600 };
  const positions: number[] = [];
  const window = {
    scrollX: 0, scrollY: 125, innerHeight: 400,
    scrollTo({ top }: { top: number }) {
      this.scrollY = top;
      positions.push(top);
    },
  };
  const location = new URL(options.url || 'https://example.com/');
  const post = options.postBottom == null ? null : {
    getBoundingClientRect: () => ({ bottom: options.postBottom! - window.scrollY }),
    querySelectorAll: (selector: string) => selector === 'a[href]' ? [{
      href: location.href, querySelector: () => ({}), closest: () => post,
    }] : [],
  };
  const result = await runInNewContext(script, {
    window, document: { scrollingElement: root, images: [], querySelectorAll: () => post ? [post] : [] }, location, URL,
    Date: { now: () => now },
    setTimeout(callback: () => void, delay: number) {
      now += delay;
      if (infinite && window.scrollY >= root.scrollHeight - window.innerHeight) root.scrollHeight += 400;
      queueMicrotask(callback);
    },
  });
  return { result, positions, window };
}

describe('插件页面预加载', () => {
  it('逐屏滚到底部并恢复用户位置', async () => {
    const { result, positions, window } = await prepare(false);
    expect(result.incomplete).toBe(false);
    expect(positions).toContain(1200);
    expect(window.scrollY).toBe(125);
  });

  it('限制无限加载并标记内容可能不完整', async () => {
    const { result, window } = await prepare(true);
    expect(result.incomplete).toBe(true);
    expect(window.scrollY).toBe(125);
  });

  it('X 帖子只滚动到帖子底部，不追逐不断加载的评论', async () => {
    const { result, positions, window } = await prepare(true, { url: 'https://x.com/poteto/status/2123159537016533493', postBottom: 1000 });
    expect(result.incomplete).toBe(false);
    expect(Math.max(...positions)).toBe(600);
    expect(window.scrollY).toBe(125);
  });

  it('无法定位 X 帖子时不滚动评论区并提示内容可能不完整', async () => {
    const { result, positions } = await prepare(true, { url: 'https://twitter.com/user/status/123' });
    expect(result.incomplete).toBe(true);
    expect(positions).toEqual([125]);
  });

  it('不把相似域名视为 X', async () => {
    const { result, positions } = await prepare(false, { url: 'https://notx.com/user/status/123' });
    expect(result.incomplete).toBe(false);
    expect(positions).toContain(1200);
  });
});
