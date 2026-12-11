(async () => {
  const originalX = window.scrollX;
  const originalY = window.scrollY;
  const originalUrl = location.href;
  const started = Date.now();
  let bottomChecks = 0;
  let reachedBottom = false;
  const pause = (ms) => new Promise(resolve => setTimeout(resolve, ms));
  try {
    // Status pages append replies indefinitely. Only visit the post already
    // present in the DOM, never the growing document below it.
    const isXStatus = /^(?:www\.|mobile\.)?(?:x\.com|twitter\.com)$/i.test(location.hostname) && /^\/[^/]+\/status\/\d+(?:\/|$)/i.test(location.pathname);
    if (isXStatus) {
      const statusId = /^\/[^/]+\/status\/(\d+)/i.exec(location.pathname)[1];
      const post = [...document.querySelectorAll('article[data-testid="tweet"]')].find(article =>
        [...article.querySelectorAll('a[href]')].some(link => {
          if (!link.querySelector('time') || link.closest('article') !== article) return false;
          try {
            const target = new URL(link.href, location.href);
            const match = /^\/[^/]+\/status\/(\d+)(?:\/|$)/i.exec(target.pathname);
            return /^(?:www\.|mobile\.)?(?:x\.com|twitter\.com)$/i.test(target.hostname) && match?.[1] === statusId;
          } catch { return false; }
        }));
      if (!post) return { changed: false, incomplete: true };
      const postBottom = Math.max(0, window.scrollY + post.getBoundingClientRect().bottom - window.innerHeight);
      const root = document.scrollingElement || document.documentElement;
      const limit = Math.min(postBottom, Math.max(0, root.scrollHeight - window.innerHeight));
      window.scrollTo({ top: 0, left: originalX, behavior: 'instant' });
      await pause(250);
      let steps = 0;
      while (location.href === originalUrl && window.scrollY < limit - 2 && steps++ < 30) {
        const previous = window.scrollY;
        window.scrollTo({ top: Math.min(limit, previous + Math.max(250, window.innerHeight * 0.8)), left: originalX, behavior: 'instant' });
        await pause(250);
        if (window.scrollY <= previous) break;
      }
      await Promise.race([
        Promise.all([...post.querySelectorAll('img')].filter(image => !image.complete).map(image => new Promise(resolve => {
          image.addEventListener('load', resolve, { once: true });
          image.addEventListener('error', resolve, { once: true });
        }))),
        pause(3000),
      ]);
      return { changed: location.href !== originalUrl, incomplete: window.scrollY < limit - 2 };
    }
    window.scrollTo({ top: 0, left: originalX, behavior: 'instant' });
    await pause(250);
    for (let step = 0; step < 100 && Date.now() - started < 30000; step++) {
      if (location.href !== originalUrl) return { changed: true };
      const root = document.scrollingElement || document.documentElement;
      const bottom = Math.max(0, root.scrollHeight - window.innerHeight);
      const position = window.scrollY;
      if (position >= bottom - 2) {
        await pause(600);
        if (root.scrollHeight - window.innerHeight <= window.scrollY + 2) bottomChecks++;
        else bottomChecks = 0;
        if (bottomChecks >= 2) { reachedBottom = true; break; }
      } else {
        bottomChecks = 0;
        window.scrollTo({ top: Math.min(bottom, position + Math.max(250, window.innerHeight * 0.8)), left: originalX, behavior: 'instant' });
        await pause(250);
      }
    }
    // Give lazy images near the bottom a bounded opportunity to finish.
    await Promise.race([
      Promise.all([...document.images].filter(image => !image.complete).map(image => new Promise(resolve => {
        image.addEventListener('load', resolve, { once: true });
        image.addEventListener('error', resolve, { once: true });
      }))),
      pause(3000),
    ]);
    return { changed: location.href !== originalUrl, incomplete: !reachedBottom };
  } finally {
    if (location.href === originalUrl) window.scrollTo({ top: originalY, left: originalX, behavior: 'instant' });
  }
})()
