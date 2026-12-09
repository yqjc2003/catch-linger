// Read only bookmark elements; never insert the imported HTML into the app.
export function parseBookmarks(html, useFolders, decode = (value) => new DOMParser().parseFromString(value.replace(/<[^>]*>/g, ''), 'text/html').body.textContent) {
  if (!/<!doctype\s+netscape-bookmark-file-1\s*>/i.test(html)) throw new Error('文件格式不正确，请选择浏览器导出的书签 HTML 文件。');
  const tokens = /<\/?dl\b[^>]*>|<h3\b[^>]*>([\s\S]*?)<\/h3\s*>|<a\b([^>]*)>([\s\S]*?)<\/a\s*>/gi;
  const folders = [];
  const entries = [];
  let pending = '';
  for (const match of html.matchAll(tokens)) {
    if (/^<\/dl/i.test(match[0])) { folders.pop(); pending = ''; }
    else if (/^<dl/i.test(match[0])) { folders.push(pending); pending = ''; }
    else if (match[1] !== undefined) pending = decode(match[1]).trim();
    else {
      const href = /(?:^|\s)href\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/i.exec(match[2]);
      if (!href) continue;
      const url = decode(href[1] ?? href[2] ?? href[3]).trim();
      const title = decode(match[3]).trim() || url;
      entries.push({ url, title, tags: useFolders ? folders.filter(Boolean) : [] });
    }
  }
  return entries;
}
