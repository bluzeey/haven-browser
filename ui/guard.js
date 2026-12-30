// Runs inside every page, in a separate world the page can't see or change.
(() => {
  const send = why => { try { webkit.messageHandlers.guard.postMessage(why) } catch {} };
  const host = location.hostname;
  const on = d => host === d || host.endsWith('.' + d);
  let done = false;
  const block = why => { if (!done) { done = true; document.documentElement.style.visibility = 'hidden'; send(why) } };

  // 1. The page says it is adult
  const label = () => {
    for (const m of document.querySelectorAll('meta[name="rating" i],meta[http-equiv="pics-label" i]')) {
      const c = (m.content || '').toLowerCase();
      if (/rta-5042|^adult$|^restricted$/.test(c.trim())) return true;
    }
    return !!document.querySelector('meta[content*="RTA-5042-1996-1400-1577-RTA" i]');
  };

  // 2. The page reads like an adult site. Large general sites are left out: they are handled by name.
  const general = ['youtube.com','google.com','instagram.com','facebook.com','reddit.com','x.com','twitter.com','threads.net','threads.com','substack.com','linkedin.com','wikipedia.org','github.com','claude.ai','chatgpt.com','whatsapp.com','amazon.in','amazon.com','netflix.com','medium.com','bing.com','duckduckgo.com','elevenlabs.io'];
  const strong = /\b(porn\w*|xxx|hentai|milfs?|blowjobs?|cumshots?|creampie|gangbang|threesome|camgirls?|deepthroat|handjobs?|big (?:tits|ass|boobs)|sex (?:videos?|tube|cams?|clips?)|nude (?:girls|teens|cams?)|pornstars?|onlyfans leaks?|desi sex|chudai)\b/g;
  const reads = () => {
    if (general.some(on)) return false;
    const head = (document.title + ' ' + (document.querySelector('meta[name=description i]')?.content || '') + ' ' + (document.querySelector('meta[name=keywords i]')?.content || '')).toLowerCase();
    const inHead = new Set(head.match(strong) || []);
    const text = (document.body?.innerText || '').slice(0, 30000).toLowerCase();
    const hits = text.match(strong) || [];
    const kinds = new Set(hits);
    const length = Math.max(200, text.split(/\s+/).length);
    if (inHead.size >= 2 && kinds.size >= 2) return true;
    return kinds.size >= 4 && hits.length / length > 0.015;
  };

  // 3. Adult posts inside sites you use for work
  const css = document.createElement('style');
  const hide = '{display:none!important}';
  if (on('reddit.com')) css.textContent = `shreddit-post[nsfw],article:has(shreddit-post[nsfw]),[data-nsfw="true"],.thing.over18,search-telemetry-tracker:has([nsfw]),shreddit-subreddit-header[nsfw] ~ *${hide}`;
  const social = () => {
    if (on('reddit.com')) {
      const page = /\/(comments|gallery)\//.test(location.pathname);
      if (page && document.querySelector('shreddit-post[nsfw],.thing.over18.link')) block('This Reddit post is marked as adult.');
      if (document.querySelector('xpromo-nsfw-blocking-container,xpromo-nsfw-blocking-modal,shreddit-subreddit-header[nsfw],form[action*="over18"],.over18 button[value=yes]')) block('This Reddit community is marked as adult.');
    } else if (on('x.com') || on('twitter.com')) {
      for (const a of document.querySelectorAll('article:not([data-haven])')) {
        const t = a.innerText || '';
        if (/Content warning:.*(nudity|adult|sensitive)|(adult content|potentially sensitive content|age.restricted adult)/i.test(t)) { a.dataset.haven = 1; a.style.display = 'none' }
      }
    }
  };

  const look = () => { if (done) return; if (label()) return block('This page labels itself as adult.'); if (reads()) return block('This page reads like an adult site.'); social() };
  const start = () => {
    if (css.textContent) (document.head || document.documentElement).append(css);
    look();
    let wait = 0;
    new MutationObserver(() => { if (!wait) wait = setTimeout(() => { wait = 0; general.some(on) ? social() : look() }, 700) }).observe(document.documentElement, { childList: true, subtree: true });
  };
  document.readyState === 'loading' ? document.addEventListener('DOMContentLoaded', start) : start();
})();
