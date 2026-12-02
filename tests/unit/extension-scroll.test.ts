import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { describe, expect, it } from 'vitest';

const script = readFileSync(new URL('../../extension/prepare-page.js', import.meta.url), 'utf8');

async function prepare(infinite: boolean) {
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
  const result = await runInNewContext(script, {
    window, document: { scrollingElement: root, images: [] }, location: { href: 'https://example.com/' },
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
});
