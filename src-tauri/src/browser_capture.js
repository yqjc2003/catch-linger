(() => {
  try {
    if (!/^https?:$/.test(location.protocol) || document.readyState === 'loading') return { state: 'loading' };
    const single = (selector) => {
      const nodes = document.querySelectorAll(selector);
      return nodes.length === 1 ? nodes[0] : null;
    };
    const wechatArticle = document.querySelector('#js_content');
    const xStatus = /^(?:www\.|mobile\.)?(?:x\.com|twitter\.com)$/i.test(location.hostname) && /^\/[^/]+\/status\/(\d+)(?:\/|$)/i.exec(location.pathname);
    const xPost = xStatus && [...document.querySelectorAll('article[data-testid="tweet"]')].find(post =>
      [...post.querySelectorAll('a[href]')].some(link => {
        if (!link.querySelector('time') || link.closest('article') !== post) return false;
        try {
          const target = new URL(link.href, location.href);
          const match = /^\/[^/]+\/status\/(\d+)(?:\/|$)/i.exec(target.pathname);
          return /^(?:www\.|mobile\.)?(?:x\.com|twitter\.com)$/i.test(target.hostname) && match?.[1] === xStatus[1];
        } catch { return false; }
      }));
    const bilibili = location.hostname === 'bilibili.com' || location.hostname.endsWith('.bilibili.com');
    const opus = bilibili && /^\/opus\/[^/]+/.test(location.pathname);
    const video = bilibili && /^\/video\/[^/]+/.test(location.pathname);
    const bilibiliRoot = opus ? document.querySelector('.opus-module-content, #read-article-holder') :
      video ? document.querySelector('#v_desc, .video-desc-container') : null;
    const root = xPost || wechatArticle || bilibiliRoot || single('#content_views, #cnblogs_post_body, #read-article-holder, .Post-RichTextContainer, .yuque-doc-content, .ne-viewer-body') || single('[itemprop="articleBody"], .article-content, .post-content, .entry-content') ||
      (document.querySelectorAll('article').length === 1 && document.querySelector('article')) ||
      single('main, [role="main"]') || document.body;
    if (!root) return null;
    const deletedNotice = (value) => /^该内容已被发布者删除[。.]?$/.test((value || '').replace(/\s/g, ''));
    if (location.hostname === 'mp.weixin.qq.com' && !wechatArticle?.textContent.trim() &&
      (deletedNotice(document.body?.innerText) || [...document.querySelectorAll('.weui-msg__title, .weui-msg__desc, .msg_title')].some(node => deletedNotice(node.innerText)))) {
      return { state: 'deleted' };
    }
    // The full WeChat article can remain visibility:hidden while unrelated
    // resources load. Its DOM text is already available for conversion.
    const text = ((wechatArticle ? root.textContent : root.innerText) || '').trim();
    const title = ((opus && document.querySelector('.opus-module-title__content')?.textContent) ||
      document.querySelector('#activity-name')?.textContent ||
      document.querySelector('meta[property="og:title"]')?.content || document.title || document.querySelector('h1')?.textContent || '').trim();
    const challenge = /安全验证|环境异常|访问受限|访问异常|验证码|人机验证|access denied|just a moment|security check|verify you are human/i;
    const blocked = challenge.test(title) || (text.length < 2000 && challenge.test(text.slice(0, 800))) ||
      (text.length < 2000 && (document.querySelector('input[type="password"]') || /^(登录|登入|sign in|log in)(?:\s|[-—|]|$)/i.test(title)));
    if (blocked) return { state: 'verification' };
    if (xStatus && !xPost) return { state: 'waiting' };
    if (!wechatArticle && /该内容已被发布者删除|此内容因违规无法查看|该内容无法查看|此内容已被删除|链接已过期/.test(text) && text.length < 1000) return { error: text.slice(0, 160) };
    const metadata = [...document.querySelectorAll('meta[property="og:type"], meta[property="og:description"], meta[name="description"], meta[name="twitter:description"], script[type="application/ld+json"]')]
      .map(el => el.outerHTML).filter(value => value.length < 24_000).slice(0, 16).join('');
    if (!title) return { state: 'waiting' };
    const clone = root.cloneNode(true);
    // A responsive image may have only a placeholder in src; currentSrc is
    // the candidate the browser actually selected from picture/srcset.
    const originals = root.querySelectorAll('img');
    clone.querySelectorAll('img').forEach((image, index) => {
      const current = originals[index]?.currentSrc;
      const hasLazySource = ['data-original', 'data-src', 'data-echo', 'data-lazy-src', 'data-actualsrc', '_src'].some(attr => image.getAttribute(attr));
      if (!hasLazySource && (!image.getAttribute('src') || /^(?:data|blob):/i.test(image.getAttribute('src'))) && /^https?:/i.test(current || '')) image.setAttribute('src', current);
    });
    clone.querySelectorAll('script,style,noscript,template,iframe,object,embed,form,input,button,nav,[hidden],[aria-hidden="true"]').forEach(el => el.remove());
    clone.querySelectorAll('a[href],img').forEach(el => {
      for (const attr of el.tagName === 'IMG' ? ['src', 'data-src', 'data-original', 'data-echo', 'data-lazy-src', 'data-actualsrc', '_src'] : ['href']) {
        const value = el.getAttribute(attr);
        if (value) { try { el.setAttribute(attr, new URL(value, document.baseURI).href); } catch { el.removeAttribute(attr); } }
      }
    });
    const html = clone.outerHTML;
    if (html.length > 2 * 1024 * 1024) return { error: '浏览器正文超过 2 MB，请选择更具体的文章页面。' };
    return { title: title.slice(0, 500), html, url: location.href, text: text.slice(0, 6000), metadata };
  } catch { return null; }
})()
