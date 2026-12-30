// Yoink — injected content script. Measures the page, scrolls it for tiling,
// hides fixed/sticky elements after the first tile, and restores everything.
(() => {
  if (window.__yoinkInjected) return;
  window.__yoinkInjected = true;

  /** @type {HTMLElement[]} */
  let hiddenFixed = [];

  const settle = () =>
    new Promise((resolve) => {
      requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(resolve, 70)));
    });

  chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
    if (!msg || typeof msg.type !== 'string' || !msg.type.startsWith('yoink-')) return;

    if (msg.type === 'yoink-measure') {
      const doc = document.documentElement;
      const body = document.body;
      const width = Math.max(doc.scrollWidth, body ? body.scrollWidth : 0, window.innerWidth);
      const height = Math.max(doc.scrollHeight, body ? body.scrollHeight : 0, window.innerHeight);
      sendResponse({
        width,
        height,
        viewportWidth: window.innerWidth,
        viewportHeight: window.innerHeight,
        scrollX: window.scrollX,
        scrollY: window.scrollY,
        dpr: window.devicePixelRatio || 1,
        title: document.title || location.hostname,
        url: location.href,
      });
      return;
    }

    if (msg.type === 'yoink-scroll') {
      window.scrollTo(msg.x != null ? msg.x : window.scrollX, msg.y);
      settle().then(() => sendResponse({ ok: true, y: window.scrollY, x: window.scrollX }));
      return true;
    }

    if (msg.type === 'yoink-hide-sticky') {
      for (const el of document.querySelectorAll('*')) {
        let pos = '';
        try {
          pos = getComputedStyle(el).position;
        } catch {
          continue;
        }
        if (pos === 'fixed' || pos === 'sticky') {
          if (el.offsetWidth > 0 && el.offsetHeight > 0) {
            el.style.setProperty('visibility', 'hidden', 'important');
            hiddenFixed.push(el);
          }
        }
      }
      sendResponse({ hidden: hiddenFixed.length });
      return;
    }

    if (msg.type === 'yoink-restore') {
      for (const el of hiddenFixed) el.style.removeProperty('visibility');
      hiddenFixed = [];
      if (msg.originalScroll) {
        window.scrollTo(msg.originalScroll.x, msg.originalScroll.y);
      }
      sendResponse({ ok: true });
      return;
    }
  });
})();
