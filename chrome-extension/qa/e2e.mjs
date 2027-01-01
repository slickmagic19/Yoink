// Yoink Chrome extension — end-to-end QA in a real Chromium with the extension loaded.
//
// Serves a tall test page + a local mock imgbb endpoint, drives the real popup page
// through background → captureVisibleTab → stitch, verifies every band made it into
// the stitched image, exercises Cancel, Save, Copy and the imgbb upload flow (key
// dialog, validation, Compressing, Uploading, success, invalid key, Remove key),
// and checks the shipped manifest stays minimal.
//
//   node qa/e2e.mjs
//
// Note: Playwright cannot grant `activeTab` (it is only granted by a real toolbar
// click), so the capture flow runs against a throwaway copy of the extension whose
// manifest adds `<all_urls>` for the test page only. The shipped manifest is loaded
// untouched and verified separately.

import { chromium } from 'playwright-core';
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const EXT = path.resolve(__dirname, '..');
const OUT = path.join(__dirname, 'renders');
fs.mkdirSync(OUT, { recursive: true });

const BANDS = [
  { label: 'Band 1 — Sign in', h: 900, color: '#e6194b', rgb: [230, 25, 75] },
  { label: 'Band 2 — Dashboard', h: 850, color: '#3cb44b', rgb: [60, 180, 75] },
  { label: 'Band 3 — Analytics', h: 950, color: '#4363d8', rgb: [67, 99, 216] },
  { label: 'Band 4 — Billing', h: 800, color: '#f58231', rgb: [245, 130, 49] },
  { label: 'Band 5 — Team', h: 900, color: '#911eb4', rgb: [145, 30, 180] },
  { label: 'Band 6 — Footer', h: 700, color: '#46b5c0', rgb: [70, 181, 192] },
];
const TOTAL_H = BANDS.reduce((a, b) => a + b.h, 0);
const VALID_KEY = '0123456789abcdef0123456789abcdef';

const testHtml = `<!doctype html><html><head><meta charset="utf-8"><title>Yoink QA — long test page</title>
<style>
  * { box-sizing: border-box; }
  html, body { margin: 0; padding: 0; background: #fff; font-family: Segoe UI, Arial, sans-serif; }
  header.fixed { position: fixed; top: 0; left: 0; right: 0; height: 56px; background: #111; color: #fff;
    display: flex; align-items: center; padding: 0 20px; font-weight: 700; z-index: 10; }
  section { display: flex; align-items: flex-start; padding: 24px 20px; }
  section h2 { margin: 0; font-size: 30px; color: #fff; }
</style></head><body>
<header class="fixed">Fixed header — captured once at the top</header>
${BANDS.map((b) => `<section style="height:${b.h}px;background:${b.color}"><h2>${b.label}</h2></section>`).join('\n')}
</body></html>`;

let uploadState = { received: 0, key: '', imageBytes: 0, isPng: false };

function startServers() {
  return new Promise((resolve) => {
    const server = http.createServer((req, res) => {
      const cors = {
        'Access-Control-Allow-Origin': '*',
        'Access-Control-Allow-Headers': '*',
        'Access-Control-Allow-Methods': 'POST, GET, OPTIONS',
      };
      if (req.method === 'OPTIONS') {
        res.writeHead(204, cors);
        res.end();
        return;
      }
      if (req.url === '/feed.atom') {
        res.writeHead(200, { 'Content-Type': 'application/atom+xml; charset=utf-8' });
        res.end(`<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:media="http://search.yahoo.com/mrss/">
  <entry>
    <id>tag:github.com,2008:Repository/1/extension-v9.9.9</id>
    <link rel="alternate" type="text/html" href="https://github.com/slickmagic19/Yoink/releases/tag/extension-v9.9.9"/>
    <title>Yoink for Chrome v9.9.9</title>
  </entry>
  <entry>
    <id>tag:github.com,2008:Repository/1/v1.2.14</id>
    <link rel="alternate" type="text/html" href="https://github.com/slickmagic19/Yoink/releases/tag/v1.2.14"/>
    <title>Yoink v1.2.14</title>
  </entry>
</feed>`);
        return;
      }
      if (req.url === '/' || req.url.startsWith('/test.html')) {
        res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
        res.end(testHtml);
        return;
      }
      if (req.method === 'POST' && req.url.startsWith('/1/upload')) {
        let body = '';
        req.on('data', (c) => (body += c));
        req.on('end', () => {
          const params = new URLSearchParams(body);
          const b64 = params.get('image') || '';
          const buf = Buffer.from(b64, 'base64');
          const key = params.get('key') || '';
          uploadState = {
            received: uploadState.received + 1,
            key,
            imageBytes: buf.length,
            isPng: buf.subarray(0, 4).toString('hex') === '89504e47',
          };
          if (key.startsWith('bad')) {
            res.writeHead(400, { ...cors, 'Content-Type': 'application/json' });
            res.end(JSON.stringify({ success: false, error: { message: 'Invalid API key' } }));
            return;
          }
          // Hold the response briefly so the Uploading stage is observable.
          setTimeout(() => {
            res.writeHead(200, { ...cors, 'Content-Type': 'application/json' });
            res.end(
              JSON.stringify({
                success: true,
                data: {
                  url: 'https://i.ibb.co/qa1234/yoink-fullpage.png',
                  url_viewer: 'https://ibb.co/qa1234',
                  delete_url: 'https://ibb.co/qa1234/del',
                },
              }),
            );
          }, 1200);
        });
        return;
      }
      res.writeHead(404, cors);
      res.end('not found');
    });
    server.listen(0, '127.0.0.1', () => resolve({ server, port: server.address().port }));
  });
}

function chromeExe() {
  const base = path.join(os.homedir(), 'AppData', 'Local', 'ms-playwright');
  if (fs.existsSync(base)) {
    const dirs = fs
      .readdirSync(base)
      .filter((d) => /^chromium-\d+$/.test(d))
      .sort((a, b) => Number(b.split('-')[1]) - Number(a.split('-')[1]));
    for (const d of dirs) {
      const p = path.join(base, d, 'chrome-win64', 'chrome.exe');
      if (fs.existsSync(p)) return p;
    }
  }
  for (const p of ['C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe']) {
    if (fs.existsSync(p)) return p;
  }
  return null;
}

function makeQaCopy() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'yoink-ext-qa-'));
  const items = ['manifest.json', 'background.js', 'content.js', 'capture.js', 'keydialog.js', 'popup.html', 'popup.js', 'result.html', 'result.js', 'theme.css', 'updater.js', 'update.html', 'update.js', 'icons'];
  for (const item of items) fs.cpSync(path.join(EXT, item), path.join(dir, item), { recursive: true });
  const manifest = JSON.parse(fs.readFileSync(path.join(dir, 'manifest.json'), 'utf8'));
  manifest.host_permissions = [...manifest.host_permissions, '<all_urls>'];
  fs.writeFileSync(path.join(dir, 'manifest.json'), JSON.stringify(manifest, null, 2));
  return dir;
}

const failures = [];
function check(ok, label, detail = '') {
  console.log(`${ok ? 'PASS' : 'FAIL'} ${label}${detail ? ' — ' + detail : ''}`);
  if (!ok) failures.push(label);
}

async function launch(extDir, theme) {
  const userDataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'yoink-profile-'));
  const context = await chromium.launchPersistentContext(userDataDir, {
    executablePath: chromeExe(),
    headless: false,
    colorScheme: theme,
    viewport: { width: 1000, height: 600 },
    args: [
      `--disable-extensions-except=${extDir}`,
      `--load-extension=${extDir}`,
      '--no-first-run',
      '--no-default-browser-check',
      '--disable-features=Translate',
    ],
  });
  let [sw] = context.serviceWorkers();
  if (!sw) sw = await context.waitForEvent('serviceworker', { timeout: 20000 });
  return { context, sw, userDataDir };
}

async function close({ context, userDataDir }) {
  await context.close();
  fs.rmSync(userDataDir, { recursive: true, force: true });
}

// ---- Shipped manifest: loads unpacked, stays minimal, no script errors ----------
async function verifyShippedManifest() {
  const env = await launch(EXT, 'light');
  try {
    const { context, sw } = env;
    const manifest = await sw.evaluate(() => chrome.runtime.getManifest());
    check(manifest.name === 'Yoink — Full Page Screenshot' && manifest.version === '1.1.14', 'shipped manifest name/version', `${manifest.name} ${manifest.version}`);
    check(manifest.manifest_version === 3, 'shipped manifest is MV3');
    check(JSON.stringify(manifest.permissions) === JSON.stringify(['activeTab', 'scripting', 'storage']),
      'shipped permissions are minimal', JSON.stringify(manifest.permissions));
    check(
      JSON.stringify(manifest.host_permissions) ===
        JSON.stringify(['https://api.imgbb.com/*', 'https://github.com/*', 'https://*.githubusercontent.com/*']),
      'shipped host permissions limited to imgbb + github (update check + release download)',
      JSON.stringify(manifest.host_permissions),
    );
    check(manifest.background?.service_worker === 'background.js', 'background service worker registered');

    const extId = new URL(sw.url()).host;
    const popup = await context.newPage();
    const errors = [];
    popup.on('pageerror', (e) => errors.push(String(e)));
    popup.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
    await popup.goto(`chrome-extension://${extId}/popup.html`);
    await popup.waitForSelector('#btnFull');
    check(errors.length === 0, 'popup page loads with no console errors', errors.join(' | '));

    // Restricted page → friendly inline error, not a crash. The popup tab itself is a
    // chrome-extension:// page, which sits in the restricted list.
    const errText = await popup.evaluate(async () => {
      const tab = await chrome.tabs.getCurrent();
      const res = await chrome.runtime.sendMessage({ type: 'yoink-start-capture', tabId: tab.id, windowId: tab.windowId, mode: 'full' });
      return res && res.error;
    });
    check(/doesn’t let extensions capture|Open a normal website/i.test(errText || ''), 'restricted page shows a friendly error', errText);
  } finally {
    await close(env);
  }
}

// ---- Capture + upload flow in both themes --------------------------------------
async function runTheme(qaExt, port, theme) {
  const env = await launch(qaExt, theme);
  try {
    const { context, sw } = env;
    const extId = new URL(sw.url()).host;
    check(!!extId, `[${theme}] extension loaded`, `id ${extId}`);

    const testPage = await context.newPage();
    await testPage.goto(`http://127.0.0.1:${port}/test.html`, { waitUntil: 'load' });

    let popup = await context.newPage();
    await popup.goto(`chrome-extension://${extId}/popup.html`);
    await popup.setViewportSize({ width: 328, height: 270 });
    await popup.waitForTimeout(250);
    await popup.screenshot({ path: path.join(OUT, `popup-${theme}.png`) });
    const footerVersion = await popup.textContent('#appVersion');
    check(/^v1\.1\.14 · Yoink$/.test(footerVersion || ''), `[${theme}] popup footer shows the real manifest version`, footerVersion);

    // ---- Key dialog layout inside the popup window ----
    await popup.click('#btnKey');
    await popup.waitForSelector('#keyInput', { timeout: 5000 });
    await popup.waitForTimeout(200);
    await popup.screenshot({ path: path.join(OUT, `popup-keydialog-${theme}.png`), fullPage: true });
    const keyLayout = await popup.evaluate(() => {
      const wrap = document.querySelector('.input-wrap').getBoundingClientRect();
      const input = document.getElementById('keyInput').getBoundingClientRect();
      const show = document.getElementById('keyShow').getBoundingClientRect();
      const modal = document.querySelector('.modal').getBoundingClientRect();
      return {
        overlap: input.right > show.left + 0.5,
        insideWrap: input.left >= wrap.left - 0.5 && show.right <= wrap.right + 0.5,
        modalInside: modal.left >= -0.5 && modal.right <= window.innerWidth + 0.5,
        scrollable: modal.top >= 0,
      };
    });
    check(!keyLayout.overlap && keyLayout.insideWrap, `[${theme}] popup key dialog: input and Show never overlap`, JSON.stringify(keyLayout));
    check(keyLayout.modalInside && keyLayout.scrollable, `[${theme}] popup key dialog fits the popup window`, JSON.stringify(keyLayout));
    await popup.keyboard.press('Escape');
    await popup.waitForTimeout(150);

    // ---- Self-update banner (feed override points at the local atom feed) ----
    await popup.evaluate(async (feed) => {
      await chrome.storage.local.set({ yoinkUpdateFeed: feed, yoinkUpdateState: null });
    }, `http://127.0.0.1:${port}/feed.atom`);
    await popup.reload();
    await popup.waitForTimeout(600);
    const updateVisible = await popup.isVisible('#updateBar');
    const updateLabel = updateVisible ? await popup.textContent('#updateText') : '';
    check(updateVisible && /v9\.9\.9/.test(updateLabel || ''), `[${theme}] update banner offers the newer release`, updateLabel);
    await popup.screenshot({ path: path.join(OUT, `popup-update-${theme}.png`) });
    const [updatePage] = await Promise.all([context.waitForEvent('page', { timeout: 15000 }), popup.click('#btnUpdate')]);
    await updatePage.waitForLoadState('domcontentloaded');
    await updatePage.waitForFunction(() => document.getElementById('title').textContent !== 'Checking for updates…', null, { timeout: 8000 });
    const updateTitle = await updatePage.textContent('#title');
    const goVisible = await updatePage.isVisible('#btnGo');
    check(/is available/.test(updateTitle || '') && goVisible, `[${theme}] Update opens the update page with the newer build`, updateTitle);
    await updatePage.close();
    // The popup closed itself when it opened the update tab — reopen one and
    // reset the feed override so the capture flow below starts clean.
    popup = await context.newPage();
    await popup.goto(`chrome-extension://${extId}/popup.html`);
    await popup.setViewportSize({ width: 328, height: 270 });
    await popup.evaluate(async () => {
      await chrome.storage.local.remove(['yoinkUpdateFeed', 'yoinkUpdateState']);
    });
    await popup.reload();
    await popup.waitForTimeout(300);

    // Point the upload at the local mock imgbb endpoint (QA override).
    await popup.evaluate(async (endpoint) => {
      await chrome.storage.local.set({ imgbbEndpoint: endpoint });
    }, `http://127.0.0.1:${port}/1/upload`);

    // ---- Capture progress + Cancel ----
    await testPage.bringToFront();
    await popup.evaluate(() => document.getElementById('btnFull').click());
    await popup.waitForFunction(() => /Capturing \d+ of \d+/.test(document.getElementById('progressLabel').textContent), null, { timeout: 20000 });
    const progressLabel = await popup.textContent('#progressLabel');
    await popup.screenshot({ path: path.join(OUT, `popup-progress-${theme}.png`), fullPage: true });
    check(/Capturing \d+ of \d+/.test(progressLabel || ''), `[${theme}] popup shows capture progress`, progressLabel);
    await popup.click('#btnCancel');
    await popup.waitForSelector('#stateIdle:not(.hidden)', { timeout: 5000 });
    check(true, `[${theme}] Cancel returns the popup to idle`);
    await popup.waitForTimeout(1400);
    const scrollAfterCancel = await testPage.evaluate(() => window.scrollY);
    check(scrollAfterCancel === 0, `[${theme}] Cancel restores the page scroll`, `scrollY=${scrollAfterCancel}`);

    // ---- Full-page capture ----
    await testPage.bringToFront();
    const resultPromise = context.waitForEvent('page', { timeout: 90000 });
    await popup.evaluate(() => document.getElementById('btnFull').click());
    const resultPage = await resultPromise;
    await resultPage.setViewportSize({ width: 1280, height: 800 });
    await resultPage.waitForLoadState('domcontentloaded');
    await resultPage.waitForFunction(() => !document.getElementById('btnUpload').disabled, null, { timeout: 30000 });

    const viewport = await testPage.evaluate(() => ({ w: innerWidth, h: innerHeight, dpr: devicePixelRatio }));
    const info = await resultPage.evaluate(async (bands) => {
      const img = document.getElementById('shot');
      await img.decode();
      const c = document.createElement('canvas');
      c.width = img.naturalWidth;
      c.height = img.naturalHeight;
      const ctx = c.getContext('2d');
      ctx.drawImage(img, 0, 0);
      let y = 0;
      const samples = [];
      const scale = c.width / 1000; // captured pixels per CSS px
      for (const b of bands) {
        const sampleY = Math.min(c.height - 1, Math.round((y + b.h / 2) * scale));
        const d = ctx.getImageData(Math.round(c.width / 2), sampleY, 1, 1).data;
        samples.push([d[0], d[1], d[2]]);
        y += b.h;
      }
      // The fixed header should appear once at the very top, not mid-page.
      const hdr = ctx.getImageData(Math.round(c.width / 2), Math.round(16 * scale), 1, 1).data;
      const mid = ctx.getImageData(Math.round(c.width / 2), Math.round(616 * scale), 1, 1).data;
      // Right edge of the first band + bottom-right of the first tile: a browser
      // scrollbar would show up here as a grey gutter.
      const edge = ctx.getImageData(c.width - 3, Math.round((bands[0].h / 2) * scale), 1, 1).data;
      const corner = ctx.getImageData(c.width - 3, Math.round(bands[0].h * scale) - 4, 1, 1).data;
      return {
        w: c.width,
        h: c.height,
        samples,
        pill: document.getElementById('sizePill').textContent,
        hdr: [hdr[0], hdr[1], hdr[2]],
        mid: [mid[0], mid[1], mid[2]],
        edge: [edge[0], edge[1], edge[2]],
        corner: [corner[0], corner[1], corner[2]],
      };
    }, BANDS);

    const aspect = info.w / info.h;
    const wantAspect = 1000 / TOTAL_H;
    check(Math.abs(aspect - wantAspect) < 0.01 && info.h >= TOTAL_H * 0.5, `[${theme}] stitched image covers the full page`,
      `${info.w}×${info.h} (page 1000×${TOTAL_H} CSS, viewport ${viewport.w}×${viewport.h} @dpr ${viewport.dpr}), pill "${info.pill}"`);
    BANDS.forEach((b, i) => {
      const s = info.samples[i];
      const near = Math.abs(s[0] - b.rgb[0]) + Math.abs(s[1] - b.rgb[1]) + Math.abs(s[2] - b.rgb[2]) < 30;
      check(near, `[${theme}] band ${i + 1} present at the right offset`, `got rgb(${s.join(',')}) want rgb(${b.rgb.join(',')})`);
    });
    check(info.hdr.every((v) => v < 40), `[${theme}] fixed header captured at the top`, `rgb(${info.hdr.join(',')})`);
    check(Math.abs(info.mid[0] - BANDS[0].rgb[0]) + Math.abs(info.mid[1] - BANDS[0].rgb[1]) + Math.abs(info.mid[2] - BANDS[0].rgb[2]) < 30,
      `[${theme}] fixed header does not repeat on lower tiles`, `rgb(${info.mid.join(',')}) at CSS y=616`);
    const nearBand = (c) => Math.abs(c[0] - BANDS[0].rgb[0]) + Math.abs(c[1] - BANDS[0].rgb[1]) + Math.abs(c[2] - BANDS[0].rgb[2]) < 30;
    check(nearBand(info.edge) && nearBand(info.corner),
      `[${theme}] no scrollbar gutter in the stitched image`,
      `right edge rgb(${info.edge.join(',')}), tile corner rgb(${info.corner.join(',')})`);

    const scrollY = await testPage.evaluate(() => window.scrollY);
    check(scrollY === 0, `[${theme}] source page scroll restored`, `scrollY=${scrollY}`);

    await resultPage.waitForTimeout(200);
    await resultPage.screenshot({ path: path.join(OUT, `result-${theme}.png`) });
    const sticky = await resultPage.evaluate(() => {
      window.scrollTo(0, 900);
      const bar = document.querySelector('.topbar');
      const r = bar.getBoundingClientRect();
      return { top: Math.round(r.top), visible: r.top >= -1 && r.bottom > 0, scrolled: window.scrollY };
    });
    check(sticky.visible && sticky.top === 0, `[${theme}] toolbar stays stuck to the top on a long screenshot`, JSON.stringify(sticky));
    // Every toolbar action — the capture buttons and the annotation group — must
    // stay in view and clickable while scrolled deep into a long screenshot.
    const toolbarOnScroll = await resultPage.evaluate(() => {
      window.scrollTo(0, 1400);
      const ids = ['btnCrop', 'btnCopy', 'btnSave', 'btnUpload', 'btnPen', 'btnLine', 'btnArrow', 'btnRect', 'btnText', 'btnInk', 'btnUndo', 'btnKey', 'btnClose'];
      const actions = ids.map((id) => {
        const el = document.getElementById(id);
        const b = el.getBoundingClientRect();
        const inView = b.width > 0 && b.top >= 0 && b.left >= 0 && b.bottom <= window.innerHeight && b.right <= window.innerWidth;
        const hitEl = inView ? document.elementFromPoint(b.left + b.width / 2, b.top + b.height / 2) : null;
        const hit = !!hitEl && (hitEl === el || el.contains(hitEl));
        // Undo waits for the first mark, so only its reachability is checked here.
        return { id, inView, hit, ok: inView && hit && (id === 'btnUndo' || !el.disabled) };
      });
      return { scrolled: window.scrollY, actions, bad: actions.filter((a) => !a.ok).map((a) => a.id) };
    });
    check(toolbarOnScroll.scrolled > 0 && toolbarOnScroll.bad.length === 0,
      `[${theme}] every toolbar action stays reachable while scrolled on a long screenshot`,
      `scrollY=${toolbarOnScroll.scrolled} not reachable: [${toolbarOnScroll.bad.join(', ')}]`);
    const noRail = await resultPage.evaluate(() => ({
      railNodes: document.querySelectorAll('.side-rail, #sideRail, [id^="rail"], [class*="rail"]').length,
      fixedRight: [...document.querySelectorAll('body *')].filter((el) => {
        const cs = getComputedStyle(el);
        if (cs.position !== 'fixed' && cs.position !== 'sticky') return false;
        const b = el.getBoundingClientRect();
        return b.width > 0 && b.width < 120 && b.height > 200 && b.right > window.innerWidth - 80;
      }).length,
    }));
    check(noRail.railNodes === 0 && noRail.fixedRight === 0,
      `[${theme}] no floating side rail on the result page`, JSON.stringify(noRail));
    await resultPage.evaluate(() => window.scrollTo(0, 0));

    // A long page title must truncate, never widen the header.
    const trunc = await resultPage.evaluate(() => {
      const el = document.getElementById('sourceLine');
      const bar = document.querySelector('.topbar');
      const before = bar.getBoundingClientRect().height;
      el.textContent =
        'A really long page title that keeps going and going to make sure the header stays put — rentalmia.com';
      const after = bar.getBoundingClientRect().height;
      return {
        before,
        after,
        clipped: el.scrollWidth > el.clientWidth + 1,
        ellipsis: getComputedStyle(el).textOverflow,
      };
    });
    check(
      Math.abs(trunc.before - trunc.after) < 1 && trunc.clipped && trunc.ellipsis === 'ellipsis',
      `[${theme}] long title truncates without shifting the header`,
      JSON.stringify(trunc),
    );

    // Copy image → clipboard holds a PNG.
    await resultPage.click('#btnCopy');
    await resultPage.waitForTimeout(300);
    const toastText = await resultPage.textContent('#toast');
    check(/copied/i.test(toastText || ''), `[${theme}] Copy image confirms`, toastText);

    // Save PNG → a real download lands.
    const [download] = await Promise.all([
      resultPage.waitForEvent('download', { timeout: 15000 }),
      resultPage.click('#btnSave'),
    ]);
    const dlPath = await download.path();
    const dlName = download.suggestedFilename();
    const dlSize = dlPath ? fs.statSync(dlPath).size : 0;
    check(/^Yoink_\d{4}-\d{2}-\d{2}_\d{2}-\d{2}-\d{2}\.png$/.test(dlName) && dlSize > 1000,
      `[${theme}] Save PNG downloads a file`, `${dlName}, ${dlSize} bytes`);

    // ---- imgbb upload: first upload asks for the key, then uploads ----
    await resultPage.click('#btnUpload');
    await resultPage.waitForSelector('#keyInput', { timeout: 5000 });
    await resultPage.screenshot({ path: path.join(OUT, `keydialog-${theme}.png`) });

    await resultPage.fill('#keyInput', 'short');
    await resultPage.click('#keySave');
    const validation = await resultPage.textContent('#keyError');
    check(/too short/i.test(validation || ''), `[${theme}] key dialog validates a short key`, validation);
    await resultPage.fill('#keyInput', VALID_KEY);

    // Slow down canvas encoding so the Compressing stage is observable.
    await resultPage.evaluate(() => {
      const real = HTMLCanvasElement.prototype.toBlob;
      HTMLCanvasElement.prototype.toBlob = function (cb, type, q) {
        return real.call(this, (b) => setTimeout(() => cb(b), 600), type, q);
      };
    });
    await resultPage.click('#keySave');
    await resultPage.waitForFunction(() => document.getElementById('modalTitle').textContent.includes('Compressing'), null, { timeout: 10000 });
    await resultPage.waitForTimeout(120);
    await resultPage.screenshot({ path: path.join(OUT, `compressing-${theme}.png`) });
    const compressDetail = await resultPage.textContent('#modalDetail');
    check(/PNG|JPEG/.test(compressDetail || ''), `[${theme}] compressing stage reports sizes`, compressDetail);

    await resultPage.waitForFunction(() => document.getElementById('modalTitle').textContent.startsWith('Uploading'), null, { timeout: 15000 });
    await resultPage.waitForTimeout(350);
    const uploadDetail = await resultPage.textContent('#modalDetail');
    await resultPage.screenshot({ path: path.join(OUT, `uploading-${theme}.png`) });
    check(/%/.test(uploadDetail || ''), `[${theme}] uploading stage reports progress`, uploadDetail);

    await resultPage.waitForSelector('#modalSuccess:not(.hidden)', { timeout: 30000 });
    const link = await resultPage.inputValue('#resultUrl');
    await resultPage.screenshot({ path: path.join(OUT, `upload-success-${theme}.png`) });
    check(link === 'https://i.ibb.co/qa1234/yoink-fullpage.png', `[${theme}] uploaded link shown`, link);
    check(uploadState.received >= 1 && uploadState.key === VALID_KEY && uploadState.imageBytes > 1000 && uploadState.isPng,
      `[${theme}] mock imgbb received the key + PNG image`, `key len ${uploadState.key.length}, ${uploadState.imageBytes} bytes, png=${uploadState.isPng}`);

    const successCopy = await resultPage.textContent('#modalSuccess p');
    check(/on your clipboard/i.test(successCopy || ''), `[${theme}] upload link copied to clipboard`, successCopy);

    const stored = await resultPage.evaluate(async () => (await chrome.storage.local.get('yoinkImgbbKey')).yoinkImgbbKey);
    check(stored === VALID_KEY, `[${theme}] imgbb key stored in chrome.storage.local`);

    await resultPage.click('#btnDone');

    // ---- Crop: drag a region over band 1, apply, verify, then reset ----
    await resultPage.click('#btnCrop');
    await resultPage.waitForSelector('#cropOverlay:not(.hidden)', { timeout: 5000 });
    const shotBox = await resultPage.locator('#shot').boundingBox();
    const cropX1 = shotBox.x + shotBox.width * 0.2;
    const cropX2 = shotBox.x + shotBox.width * 0.7;
    const cropY1 = shotBox.y + 80;
    const cropY2 = shotBox.y + 230;
    await resultPage.mouse.move(cropX1, cropY1);
    await resultPage.mouse.down();
    await resultPage.mouse.move(cropX2, cropY2, { steps: 8 });
    await resultPage.mouse.up();
    await resultPage.waitForTimeout(150);
    const badge = await resultPage.textContent('#cropBadge');
    await resultPage.screenshot({ path: path.join(OUT, `crop-${theme}.png`) });
    check(/\d+ × \d+ px/.test(badge || ''), `[${theme}] crop badge shows the selection size`, badge);
    check(await resultPage.isEnabled('#btnCropApply'), `[${theme}] Apply crop becomes enabled after the drag`);
    const natSize = await resultPage.evaluate(async () => {
      const i = document.getElementById('shot');
      await i.decode();
      return { w: i.naturalWidth, h: i.naturalHeight };
    });
    const wantCropW = Math.round((cropX2 - cropX1) * (natSize.w / shotBox.width));
    const wantCropH = Math.round((cropY2 - cropY1) * (natSize.h / shotBox.height));
    await resultPage.click('#btnCropApply');
    await resultPage.waitForTimeout(300);
    const cropped = await resultPage.evaluate(async () => {
      const img = document.getElementById('shot');
      await img.decode();
      const c = document.createElement('canvas');
      c.width = img.naturalWidth;
      c.height = img.naturalHeight;
      const ctx = c.getContext('2d');
      ctx.drawImage(img, 0, 0);
      const d = ctx.getImageData(Math.floor(c.width / 2), Math.floor(c.height / 2), 1, 1).data;
      return { w: img.naturalWidth, h: img.naturalHeight, mid: [d[0], d[1], d[2]], note: document.getElementById('cropNote').textContent };
    });
    check(Math.abs(cropped.w - wantCropW) <= 4 && Math.abs(cropped.h - wantCropH) <= 4, `[${theme}] crop applied at full resolution`,
      `${cropped.w}×${cropped.h} (expected ≈${wantCropW}×${wantCropH})`);
    check(Math.abs(cropped.mid[0] - BANDS[0].rgb[0]) + Math.abs(cropped.mid[1] - BANDS[0].rgb[1]) + Math.abs(cropped.mid[2] - BANDS[0].rgb[2]) < 30,
      `[${theme}] cropped image shows the selected band`, `rgb(${cropped.mid.join(',')})`);
    check(/Cropped to/.test(cropped.note || ''), `[${theme}] crop note reports the new size`, cropped.note);
    await resultPage.screenshot({ path: path.join(OUT, `cropped-${theme}.png`) });
    await resultPage.click('#btnCropReset');
    await resultPage.waitForTimeout(300);
    const restoredShot = await resultPage.evaluate(async () => {
      const img = document.getElementById('shot');
      await img.decode();
      return { w: img.naturalWidth, h: img.naturalHeight };
    });
    check(restoredShot.w === natSize.w && restoredShot.h === natSize.h, `[${theme}] Reset crop restores the full screenshot`, `${restoredShot.w}×${restoredShot.h}`);

    // ---- Annotations: tools, ink palette, export baking, undo, crop interplay ----
    const INK_BLUE = [0x00, 0x64, 0xE0];
    const layerBox = await resultPage.locator('#annotCanvas').boundingBox();
    const layerNat = await resultPage.evaluate(() => {
      const c = document.getElementById('annotCanvas');
      return { w: c.width, h: c.height };
    });
    const kx = layerNat.w / layerBox.width;
    const ky = layerNat.h / layerBox.height;
    const imgRegion = (x1, y1, x2, y2) => ({
      x: Math.round((x1 - layerBox.x) * kx),
      y: Math.round((y1 - layerBox.y) * ky),
      w: Math.max(1, Math.round((x2 - x1) * kx)),
      h: Math.max(1, Math.round((y2 - y1) * ky)),
    });
    // Probe the annotation layer (and any canvas) for pixels painted in the ink colour.
    const probeInk = (region, color = INK_BLUE, tol = 80) =>
      resultPage.evaluate(({ region, color, tol }) => {
        const c = document.getElementById('annotCanvas');
        const x = Math.max(0, Math.floor(region.x));
        const y = Math.max(0, Math.floor(region.y));
        const w = Math.max(1, Math.min(c.width - x, Math.ceil(region.w)));
        const h = Math.max(1, Math.min(c.height - y, Math.ceil(region.h)));
        const data = c.getContext('2d').getImageData(x, y, w, h).data;
        let hits = 0;
        let alpha = 0;
        for (let i = 0; i < data.length; i += 4) {
          if (data[i + 3] > 0) alpha++;
          if (data[i + 3] > 200 && Math.abs(data[i] - color[0]) + Math.abs(data[i + 1] - color[1]) + Math.abs(data[i + 2] - color[2]) <= tol) hits++;
        }
        return { hits, alpha, w: c.width, h: c.height };
      }, { region, color, tol });

    const toolbarToolsReady = await resultPage.evaluate(() => {
      const ids = ['btnPen', 'btnLine', 'btnArrow', 'btnRect', 'btnText', 'btnInk'];
      const undoId = 'btnUndo';
      const ready = ids.every((id) => { const el = document.getElementById(id); return el && !el.disabled; });
      const undoWaiting = !!document.getElementById(undoId) && document.getElementById(undoId).disabled;
      const group = document.querySelectorAll('.toolbar [data-tool], .toolbar [data-ink-btn], .toolbar [data-undo]').length;
      return { ready, undoWaiting, group };
    });
    check(toolbarToolsReady.ready && toolbarToolsReady.undoWaiting && toolbarToolsReady.group === 7,
      `[${theme}] toolbar carries the whole annotation group enabled (Undo waits for a mark)`, JSON.stringify(toolbarToolsReady));

    // Ink palette: 8 inks, pick Blue so the mark contrasts with the red band.
    await resultPage.click('#btnInk');
    await resultPage.waitForSelector('#palette:not(.hidden)', { timeout: 3000 });
    const swatchCount = await resultPage.locator('#palette .swatch').count();
    await resultPage.screenshot({ path: path.join(OUT, `result-palette-${theme}.png`) });
    await resultPage.click('#palette .swatch[data-ink="#0064E0"]');
    const paletteClosed = await resultPage.evaluate(() => document.getElementById('palette').classList.contains('hidden'));
    const inkDot = await resultPage.evaluate(() => getComputedStyle(document.querySelector('#btnInk [data-swatch-dot]')).backgroundColor);
    check(swatchCount === 8 && paletteClosed && /0, 100, 224/.test(inkDot),
      `[${theme}] ink palette offers 8 inks and applies the picked colour`, `swatches=${swatchCount} closed=${paletteClosed} dot=${inkDot}`);

    // Rectangle over band 1.
    const bx = layerBox.x;
    const by = layerBox.y;
    const r1 = { x: bx + 80, y: by + 60 };
    const r2 = { x: bx + 320, y: by + 180 };
    await resultPage.click('#btnRect');
    await resultPage.mouse.move(r1.x, r1.y);
    await resultPage.mouse.down();
    await resultPage.mouse.move(r2.x, r2.y, { steps: 6 });
    await resultPage.mouse.up();
    await resultPage.waitForTimeout(100);
    const rectProbe = imgRegion(r1.x - 6, r1.y - 6, r2.x + 6, r1.y + 6);
    const rectInk = await probeInk(rectProbe);
    const undoAfterRect = await resultPage.isEnabled('#btnUndo');
    check(rectInk.hits > 20 && undoAfterRect, `[${theme}] rectangle tool draws in the picked ink on the overlay`, JSON.stringify(rectInk));

    // Arrow over band 1, to the right of the rectangle.
    const a1 = { x: bx + 420, y: by + 60 };
    const a2 = { x: bx + 640, y: by + 180 };
    await resultPage.click('#btnArrow');
    await resultPage.mouse.move(a1.x, a1.y);
    await resultPage.mouse.down();
    await resultPage.mouse.move(a2.x, a2.y, { steps: 6 });
    await resultPage.mouse.up();
    await resultPage.waitForTimeout(100);
    const arrowProbe = imgRegion(a1.x - 10, a1.y - 10, a2.x + 12, a2.y + 12);
    const arrowInk = await probeInk(arrowProbe);
    check(arrowInk.hits > 60, `[${theme}] arrow tool draws shaft and head on the overlay`, JSON.stringify(arrowInk));

    // Text label: click to place a caret, type, commit on Enter.
    const t1 = { x: bx + 90, y: by + 240 };
    await resultPage.click('#btnText');
    await resultPage.mouse.click(t1.x, t1.y);
    await resultPage.waitForSelector('#textEditor:not(.hidden)', { timeout: 3000 });
    const editorState = await resultPage.evaluate(() => {
      const ed = document.getElementById('textEditor');
      return { focused: document.activeElement === ed, color: getComputedStyle(ed).color };
    });
    if (!editorState.focused) await resultPage.click('#textEditor');
    await resultPage.keyboard.type('Hello Yoink', { delay: 10 });
    await resultPage.keyboard.press('Enter');
    await resultPage.waitForTimeout(120);
    const textProbe = imgRegion(t1.x - 4, t1.y - 4, t1.x + 220, t1.y + 44);
    const textInk = await probeInk(textProbe);
    const editorHidden = await resultPage.evaluate(() => document.getElementById('textEditor').classList.contains('hidden'));
    check(editorState.focused && editorHidden && textInk.hits > 30,
      `[${theme}] text tool places a caret, types and commits on Enter in the selected ink`,
      `focused=${editorState.focused} closed=${editorHidden} ink=${JSON.stringify(textInk)}`);
    await resultPage.screenshot({ path: path.join(OUT, `result-annotated-${theme}.png`) });

    // Save PNG bakes the annotations into the exported pixels.
    const [dlAnnotated] = await Promise.all([
      resultPage.waitForEvent('download', { timeout: 15000 }),
      resultPage.click('#btnSave'),
    ]);
    const annotPath = await dlAnnotated.path();
    const annotB64 = fs.readFileSync(annotPath).toString('base64');
    const exportedInk = await resultPage.evaluate(async ({ b64, probe }) => {
      const img = new Image();
      img.src = 'data:image/png;base64,' + b64;
      await img.decode();
      const c = document.createElement('canvas');
      c.width = img.naturalWidth;
      c.height = img.naturalHeight;
      const ctx = c.getContext('2d');
      ctx.drawImage(img, 0, 0);
      const x = Math.max(0, Math.floor(probe.x));
      const y = Math.max(0, Math.floor(probe.y));
      const w = Math.max(1, Math.min(c.width - x, Math.ceil(probe.w)));
      const h = Math.max(1, Math.min(c.height - y, Math.ceil(probe.h)));
      const data = ctx.getImageData(x, y, w, h).data;
      let blue = 0;
      for (let i = 0; i < data.length; i += 4) {
        if (Math.abs(data[i] - 0) + Math.abs(data[i + 1] - 0x64) + Math.abs(data[i + 2] - 0xe0) <= 80) blue++;
      }
      return { w: c.width, h: c.height, blue };
    }, { b64: annotB64, probe: rectProbe });
    check(exportedInk.w === layerNat.w && exportedInk.h === layerNat.h && exportedInk.blue > 20,
      `[${theme}] Save PNG bakes annotations into the exported pixels`, JSON.stringify(exportedInk));

    // Undo (button) removes the text; Ctrl+Z removes the arrow; the rectangle stays.
    await resultPage.click('#btnUndo');
    await resultPage.waitForTimeout(100);
    const textAfterUndo = await probeInk(textProbe);
    const rectAfterUndo = await probeInk(rectProbe);
    check(textAfterUndo.hits === 0 && rectAfterUndo.hits > 20,
      `[${theme}] Undo removes the last annotation only`, `text=${textAfterUndo.hits} rect=${rectAfterUndo.hits}`);
    await resultPage.keyboard.press('Control+z');
    await resultPage.waitForTimeout(100);
    const arrowAfterUndo = await probeInk(arrowProbe);
    const rectStill = await probeInk(rectProbe);
    check(arrowAfterUndo.hits === 0 && rectStill.hits > 20,
      `[${theme}] Ctrl+Z undoes the previous annotation`, `arrow=${arrowAfterUndo.hits} rect=${rectStill.hits}`);

    // Tool shortcuts still select tools; 'c' still starts Crop and disables drawing.
    await resultPage.keyboard.press('1');
    const penActive = await resultPage.evaluate(() => document.getElementById('btnPen').getAttribute('aria-pressed') === 'true');
    await resultPage.keyboard.press('1');
    await resultPage.keyboard.press('4');
    const rectActive = await resultPage.evaluate(() => document.getElementById('btnRect').getAttribute('aria-pressed') === 'true');
    check(penActive && rectActive, `[${theme}] digit keys switch annotation tools`, `pen=${penActive} rect=${rectActive}`);
    await resultPage.keyboard.press('c');
    await resultPage.waitForSelector('#cropOverlay:not(.hidden)', { timeout: 5000 });
    const drawDuringCrop = await resultPage.evaluate(() => ({
      rectDisabled: document.getElementById('btnRect').disabled,
      inkDisabled: document.getElementById('btnInk').disabled,
      undoDisabled: document.getElementById('btnUndo').disabled,
      layerActive: document.getElementById('drawLayer').classList.contains('active'),
    }));
    check(drawDuringCrop.rectDisabled && drawDuringCrop.inkDisabled && drawDuringCrop.undoDisabled && !drawDuringCrop.layerActive,
      `[${theme}] drawing is disabled while the crop overlay is active`, JSON.stringify(drawDuringCrop));

    // Crop a region that contains the rectangle: the annotation stays on the cropped result.
    const c1 = { x: bx + 40, y: by + 30 };
    const c2 = { x: bx + 380, y: by + 220 };
    await resultPage.mouse.move(c1.x, c1.y);
    await resultPage.mouse.down();
    await resultPage.mouse.move(c2.x, c2.y, { steps: 6 });
    await resultPage.mouse.up();
    await resultPage.waitForTimeout(120);
    await resultPage.click('#btnCropApply');
    await resultPage.waitForTimeout(350);
    const cropOffsetX = (r1.x - c1.x) * kx;
    const cropOffsetY = (r1.y - c1.y) * ky;
    const rectAfterCrop = {
      x: Math.max(0, Math.round(cropOffsetX - 10)),
      y: Math.max(0, Math.round(cropOffsetY - 10)),
      w: Math.max(1, Math.round((r2.x - r1.x) * kx) + 20),
      h: 20,
    };
    const croppedInk = await probeInk(rectAfterCrop);
    const enabledAfterCrop = await resultPage.evaluate(() => !document.getElementById('btnRect').disabled && !document.getElementById('btnUndo').disabled);
    check(croppedInk.hits > 20 && enabledAfterCrop,
      `[${theme}] annotations stay applied on the cropped result and drawing re-enables`,
      `hits=${croppedInk.hits} layer=${croppedInk.w}×${croppedInk.h} enabled=${enabledAfterCrop}`);
    await resultPage.screenshot({ path: path.join(OUT, `result-annotated-cropped-${theme}.png`) });
    await resultPage.click('#btnCropReset');
    await resultPage.waitForTimeout(300);
    const restoredAnnot = await probeInk(rectProbe);
    check(restoredAnnot.hits > 20, `[${theme}] Reset crop restores the full image with its annotations`, `hits=${restoredAnnot.hits}`);

    // ---- Settings: the gear shows the saved key and can remove it ----
    await resultPage.click('#btnKey');
    await resultPage.waitForSelector('#keyInput', { timeout: 5000 });
    await resultPage.waitForTimeout(150);
    const prefilled = await resultPage.inputValue('#keyInput');
    const canRemove = await resultPage.isVisible('#keyRemove');
    await resultPage.screenshot({ path: path.join(OUT, `keydialog-settings-${theme}.png`) });
    check(prefilled === VALID_KEY && canRemove, `[${theme}] settings dialog prefills key with Remove`, `remove visible=${canRemove}`);
    await resultPage.click('#keyRemove');
    await resultPage.waitForTimeout(150);
    const afterRemove = await resultPage.evaluate(async () => (await chrome.storage.local.get('yoinkImgbbKey')).yoinkImgbbKey);
    check(afterRemove === undefined, `[${theme}] Remove key clears chrome.storage.local`);

    // ---- Invalid key: imgbb rejects it and the key dialog reopens ----
    await resultPage.evaluate(() => chrome.storage.local.set({ yoinkImgbbKey: 'badbadbadbadbadbadbadbadbadbadba' }));
    await resultPage.click('#btnUpload');
    await resultPage.waitForSelector('#keyInput', { timeout: 20000 });
    await resultPage.waitForTimeout(150);
    const keyErr = await resultPage.textContent('#keyError');
    await resultPage.screenshot({ path: path.join(OUT, `keydialog-invalid-${theme}.png`) });
    check(/rejected/i.test(keyErr || ''), `[${theme}] invalid key reopens dialog with an error`, keyErr);
    await resultPage.click('#keyCancel');
  } finally {
    await close(env);
  }
}

const { server, port } = await startServers();
console.log(`mock server on http://127.0.0.1:${port}`);
const qaExt = makeQaCopy();
try {
  await verifyShippedManifest();
  await runTheme(qaExt, port, 'dark');
  await runTheme(qaExt, port, 'light');
} catch (err) {
  console.error('E2E ERROR:', err);
  failures.push('exception');
} finally {
  server.close();
  fs.rmSync(qaExt, { recursive: true, force: true });
}
console.log(failures.length === 0 ? '\nE2E PASS' : `\nE2E FAIL (${failures.length}): ${failures.join(', ')}`);
process.exit(failures.length === 0 ? 0 : 1);
