import { describe, expect, it } from 'vitest';
import { repeatsReaderTitle } from '../../src/reader-title.mjs';

describe('阅读标题去重', () => {
  it('仅在首个一级标题与收藏标题规范化后相同时隐藏重复标题', () => {
    expect(repeatsReaderTitle('阅读：Hello World！', '阅读: hello world!', 'H1')).toBe(true);
    expect(repeatsReaderTitle('阅读 Hello', '阅读 Hello 第二章', 'H1')).toBe(false);
    expect(repeatsReaderTitle('阅读 Hello', '阅读 Hello', 'H2')).toBe(false);
    expect(repeatsReaderTitle('C++', 'C#', 'H1')).toBe(false);
    expect(repeatsReaderTitle('！？', '', 'H1')).toBe(false);
  });
});
