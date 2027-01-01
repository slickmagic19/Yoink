// Yoink — background service worker.
// Orchestrates the full-page capture: injects the content script, scrolls the
// tab in viewport steps, grabs each tile with captureVisibleTab, and hands the
// tiles to the popup for stitching; the finished screenshot is then handed to
// the result page through this worker's in-memory store.

const captureStore = new Map();
const cancelTokens = new Map();

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function broadcast(msg) {
  chrome.runtime.sendMessage(msg).catch(() => {});
}

const RESTRICTED = [
  'chrome://',
  'chrome-extension://',
  'edge://',
  'about:',
  'view-source:',
  'devtools://',
  'https://chrome.google.com/webstore',
  'https://chromewebstore.google.com',
];

async function captureVisibleWithRetry(windowId, tries = 5) {
  let lastError;
  for (let i = 0; i < tries; i++) {
    try {
      return await chrome.tabs.captureVisibleTab(windowId, { format: 'png' });
    } catch (err) {
      lastError = err;
      const text = String(err && err.message ? err.message : err);
      if (/MAX_CAPTURE_VISIBLE_TAB_CALLS_PER_SECOND|quota/i.test(text)) {
        await sleep(700 + i * 250);
        continue;
      }
      throw err;
    }
  }
  throw lastError || new Error('Chrome refused to capture the tab.');
}

function cancelError() {
  const err = new Error('Cancelled.');
  err.cancelled = true;
  return err;
}

async function captureTab({ tabId, windowId, mode }) {
  const token = { cancelled: false };
  cancelTokens.set(tabId, token);
  const tab = await chrome.tabs.get(tabId);
  const url = tab.url || '';
  // Without the "tabs" permission the URL can be empty even when the page is
  // injectable (activeTab is granted by the action click); injection below then
  // reports a precise error if Chrome refuses access.
  if (url && RESTRICTED.some((prefix) => url.startsWith(prefix))) {
    throw new Error('Chrome doesn’t let extensions capture this page. Open a normal website and try again.');
  }

  broadcast({ type: 'yoink-progress', phase: 'preparing', percent: 0.03 });
  if (token.cancelled) throw cancelError();
  await chrome.scripting.executeScript({ target: { tabId }, files: ['content.js'] });
  const m = await chrome.tabs.sendMessage(tabId, { type: 'yoink-measure' });
  if (!m || !m.viewportWidth || !m.viewportHeight) {
    throw new Error('The page could not be measured.');
  }

  const full = mode !== 'visible';
  const vw = m.viewportWidth;
  const vh = m.viewportHeight;
  const pageHeight = full ? Math.max(m.height, vh) : vh;

  /** Scroll positions (CSS px) that cover the page top to bottom. */
  const positions = [];
  if (!full || pageHeight <= vh) {
    // Just the current viewport. Scroll to the top only in full mode (page smaller than viewport).
    if (full) await chrome.tabs.sendMessage(tabId, { type: 'yoink-scroll', y: 0 });
    positions.push(0);
  } else {
    for (let y = 0; y + vh < pageHeight; y += vh) positions.push(y);
    positions.push(Math.max(0, pageHeight - vh));
  }

  const tiles = [];
  try {
    if (full && positions.length > 1) {
      // Scrollbars are browser chrome, not page content: hide them so tiles do
      // not bake a grey gutter (or a stray horizontal scrollbar) into the image.
      await chrome.tabs.sendMessage(tabId, { type: 'yoink-hide-scrollbars' }).catch(() => {});
      // Freeze fixed/sticky chrome before the first tile so it is captured once,
      // at its real place, and never repeats down the stitched page.
      await chrome.tabs.sendMessage(tabId, { type: 'yoink-freeze-fixed' }).catch(() => {});
      await sleep(60);
    }
    for (let i = 0; i < positions.length; i++) {
      if (token.cancelled) throw cancelError();
      const y = positions[i];
      if (full) {
        await chrome.tabs.sendMessage(tabId, { type: 'yoink-scroll', y });
      }
      await sleep(i === 0 ? 260 : 240);
      const dataUrl = await captureVisibleWithRetry(windowId);
      tiles.push({ y, dataUrl });
      broadcast({
        type: 'yoink-progress',
        phase: 'capturing',
        index: i + 1,
        total: positions.length,
        percent: 0.05 + ((i + 1) / positions.length) * 0.85,
      });
      if (i < positions.length - 1) await sleep(560); // captureVisibleTab quota: 2 calls/sec
    }
  } finally {
    if (cancelTokens.get(tabId) === token) cancelTokens.delete(tabId);
    await chrome.tabs
      .sendMessage(tabId, { type: 'yoink-restore', originalScroll: { x: m.scrollX, y: m.scrollY } })
      .catch(() => {});
  }

  return {
    title: m.title,
    url: m.url,
    mode: full ? 'full' : 'visible',
    viewportWidth: vw,
    viewportHeight: vh,
    pageWidth: m.width,
    pageHeight,
    dpr: m.dpr || 1,
    tiles,
  };
}

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (!msg || typeof msg.type !== 'string') return;

  if (msg.type === 'yoink-start-capture') {
    (async () => {
      try {
        const capture = await captureTab(msg);
        sendResponse({ ok: true, capture });
      } catch (err) {
        sendResponse({
          ok: false,
          cancelled: !!(err && err.cancelled),
          error: String(err && err.message ? err.message : err),
        });
      }
    })();
    return true;
  }

  if (msg.type === 'yoink-cancel-capture') {
    const token = cancelTokens.get(msg.tabId);
    if (token) token.cancelled = true;
    sendResponse({ ok: true });
    return;
  }

  if (msg.type === 'yoink-store-result') {
    const id = 'cap_' + Date.now().toString(36) + Math.random().toString(36).slice(2, 8);
    captureStore.set(id, msg.result);
    if (captureStore.size > 3) {
      const oldest = captureStore.keys().next().value;
      captureStore.delete(oldest);
    }
    sendResponse({ id });
    return;
  }

  if (msg.type === 'yoink-take-result') {
    const result = captureStore.get(msg.id) || null;
    if (result) captureStore.delete(msg.id);
    sendResponse({ result });
    return;
  }
});
