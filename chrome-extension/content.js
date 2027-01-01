// Yoink — injected content script. Measures the page, scrolls it for tiling,
// hides fixed/sticky elements after the first tile, and restores everything.
(() => {
  if (window.__yoinkInjected) return;
  window.__yoinkInjected = true;

  /** @type {{el: HTMLElement, style: string | null}[]} */
  let frozen = [];
  /** @type {HTMLStyleElement | null} */
  let scrollbarStyle = null;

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

    // GoFullPage-style: instead of hiding fixed/sticky elements (which the site
    // can put back on scroll), freeze them where they are in the document once,
    // before any tile is taken. Fixed bars become absolutely positioned at their
    // first-screen spot, sticky ones stop sticking, so the header appears at the
    // top of the screenshot exactly once — not again in the middle of the page.
    if (msg.type === 'yoink-freeze-fixed') {
      frozen = [];
      for (const el of document.querySelectorAll('body *')) {
        if (el.closest('[data-yoink-frozen]')) continue;
        let cs;
        try {
          cs = getComputedStyle(el);
        } catch {
          continue;
        }
        if (cs.position !== 'fixed' && cs.position !== 'sticky') continue;
        if (el.offsetWidth <= 0 || el.offsetHeight <= 0) continue;
        const r = el.getBoundingClientRect();
        frozen.push({ el, style: el.getAttribute('style') });
        el.setAttribute('data-yoink-frozen', '1');
        if (cs.position === 'fixed') {
          el.style.setProperty('position', 'absolute', 'important');
          el.style.setProperty('top', `${Math.round(r.top + window.scrollY)}px`, 'important');
          el.style.setProperty('left', `${Math.round(r.left + window.scrollX)}px`, 'important');
          el.style.setProperty('right', 'auto', 'important');
          el.style.setProperty('bottom', 'auto', 'important');
          el.style.setProperty('width', `${Math.round(r.width)}px`, 'important');
        } else {
          // Sticky: keep it in flow, just stop it following the scroll.
          el.style.setProperty('position', 'relative', 'important');
          el.style.setProperty('top', 'auto', 'important');
          el.style.setProperty('bottom', 'auto', 'important');
        }
      }
      sendResponse({ frozen: frozen.length });
      return;
    }

    // Scrollbars are browser chrome, not page content: hide them for the shot
    // (GoFullPage does the same) so the stitched image has no grey gutters and
    // no stray horizontal scrollbar on tiles below the fold.
    if (msg.type === 'yoink-hide-scrollbars') {
      if (!scrollbarStyle) {
        scrollbarStyle = document.createElement('style');
        scrollbarStyle.id = 'yoink-hide-scrollbars';
        scrollbarStyle.textContent =
          '::-webkit-scrollbar{display:none !important;width:0 !important;height:0 !important}' +
          'html,body{scrollbar-width:none !important}';
        (document.head || document.documentElement).appendChild(scrollbarStyle);
      }
      sendResponse({ ok: true });
      return;
    }

    if (msg.type === 'yoink-restore') {
      for (const { el, style } of frozen) {
        el.removeAttribute('data-yoink-frozen');
        if (style === null) el.removeAttribute('style');
        else el.setAttribute('style', style);
      }
      frozen = [];
      if (scrollbarStyle) {
        scrollbarStyle.remove();
        scrollbarStyle = null;
      }
      if (msg.originalScroll) {
        window.scrollTo(msg.originalScroll.x, msg.originalScroll.y);
      }
      sendResponse({ ok: true });
      return;
    }
  });
})();
