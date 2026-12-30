// Haven's check for Chromium tabs. It runs beside uBlock Origin in the same background page but uses
// none of uBlock's settings, so turning the ad blocker off or trusting a site changes nothing here.
// If the rules can't be loaded, pages stay blocked.
(() => {
  const own = path => chrome.runtime.getURL('haven/' + path);
  const blocked = why => own('blocked.html') + '#' + encodeURIComponent(why);
  const enc = new TextEncoder(), dec = new TextDecoder();
  let rules = null;
  try {
    const x = new XMLHttpRequest();
    x.open('GET', own('rules.wasm'), false);
    x.overrideMimeType('text/plain; charset=x-user-defined');
    x.send();
    const bytes = Uint8Array.from(x.responseText, c => c.charCodeAt(0) & 255);
    rules = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports;
  } catch (e) { console.error('Haven rules did not load', e) }

  const decide = (url, main) => {
    if (!rules) return { code: 3, text: 'The work safe rules did not load. Restart the browser.' };
    const b = enc.encode(url.replace(/^ws/, 'http')), at = rules.room(b.length);
    new Uint8Array(rules.memory.buffer, at, b.length).set(b);
    const code = rules.decide(main ? 1 : 0);
    return { code, text: code ? dec.decode(new Uint8Array(rules.memory.buffer, rules.text(), rules.text_len())) : '' };
  };

  // Private windows can't show an extension's own page, so there the load is only stopped
  const hidden = new Set();
  const know = t => { if (t.incognito) hidden.add(t.id) };
  chrome.tabs.onCreated.addListener(know);
  chrome.tabs.onRemoved.addListener(id => hidden.delete(id));
  chrome.tabs.query({}, all => all.forEach(know));
  const stop = (tab, why) => chrome.tabs.get(tab, t => {
    if (chrome.runtime.lastError) return;
    chrome.tabs.update(tab, { url: t.incognito ? 'about:blank' : blocked(why) }, () => void chrome.runtime.lastError);
  });

  const sites = ['http://*/*', 'https://*/*', 'ws://*/*', 'wss://*/*'];
  chrome.webRequest.onBeforeRequest.addListener(d => {
    const main = d.type === 'main_frame', v = decide(d.url, main);
    if (v.code === 0) return;
    if (main) return v.code === 2 ? { redirectUrl: v.text } : hidden.has(d.tabId) ? { cancel: true } : { redirectUrl: blocked(v.text) };
    if (v.code === 1 || (v.code === 3 && d.type === 'sub_frame')) return { cancel: true };
  }, { urls: sites }, ['blocking']);

  // Pages that change their address without loading, such as a search inside a site
  chrome.webNavigation.onHistoryStateUpdated.addListener(d => {
    if (d.frameId !== 0 || !/^https?:/.test(d.url)) return;
    const v = decide(d.url, true);
    if (v.code === 2) chrome.tabs.update(d.tabId, { url: v.text }, () => void chrome.runtime.lastError);
    else if (v.code) stop(d.tabId, v.text);
  });

  // What the page guard found
  chrome.runtime.onMessage.addListener((m, from) => {
    if (m && m.haven && from.tab && from.frameId === 0) stop(from.tab.id, String(m.haven).slice(0, 200));
  });
})();
