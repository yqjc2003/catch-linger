import { describe, expect, it } from 'vitest';
import { parseBookmarks } from '../../src/bookmarks.mjs';

const decode = (value: string) => value.replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>');
const html = `<!DOCTYPE NETSCAPE-Bookmark-file-1><DL><p>
<DT><H3>技术 &amp; 开发</H3><DL><p>
<DT><H3>Rust</H3><DL><p><DT><A HREF="https://example.com/?a=1&amp;b=2">示例</A></DL><p>
<DT><A HREF="javascript:alert(1)">脚本</A></DL><p>
<DT><H3>其他</H3><DL><p><DT><A HREF="https://example.org"></A></DL></DL>`;

describe('browser bookmarks', () => {
  it('reads every folder level, entities, and sibling folders', () => {
    expect(parseBookmarks(html, true, decode)).toEqual([
      { url: 'https://example.com/?a=1&b=2', title: '示例', tags: ['技术 & 开发', 'Rust'] },
      { url: 'javascript:alert(1)', title: '脚本', tags: ['技术 & 开发'] },
      { url: 'https://example.org', title: 'https://example.org', tags: ['其他'] },
    ]);
  });
  it('can omit folders and rejects unrelated HTML', () => {
    expect(parseBookmarks(html, false, decode)[0].tags).toEqual([]);
    expect(() => parseBookmarks('<html></html>', false, decode)).toThrow();
  });
});
