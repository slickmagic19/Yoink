// QA: the updater's zip unpacker (stored + deflate entries) inside real Chromium,
// which is where DecompressionStream('deflate-raw') exists.
import { chromium } from 'playwright-core';
import http from 'node:http';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const __dirname = path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1'));
const EXT = path.resolve(__dirname, '..');
const zipPath = path.join(os.tmpdir(), 'Yoink-FullPage-Chrome-v1.1.4.zip');
if (!fs.existsSync(zipPath)) {
  console.log('SKIP unzip check — no release zip at ' + zipPath);
  process.exit(0);
}

function chromeExe() {
  const base = path.join(os.homedir(), 'AppData', 'Local', 'ms-playwright');
  if (fs.existsSync(base)) {
    const dirs = fs.readdirSync(base).filter((d) => /^chromium-\d+$/.test(d)).sort((a, b) => Number(b.split('-')[1]) - Number(a.split('-')[1]));
    for (const d of dirs) {
      const p = path.join(base, d, 'chrome-win64', 'chrome.exe');
      if (fs.existsSync(p)) return p;
    }
  }
  return null;
}

const server = http.createServer((req, res) => {
  if (req.url === '/updater.js') {
    res.writeHead(200, { 'Content-Type': 'text/javascript' });
    res.end(fs.readFileSync(path.join(EXT, 'updater.js')));
    return;
  }
  if (req.url === '/release.zip') {
    res.writeHead(200, { 'Content-Type': 'application/zip' });
    res.end(fs.readFileSync(zipPath));
    return;
  }
  res.writeHead(200, { 'Content-Type': 'text/html' });
  res.end('<!doctype html><title>unzip qa</title><body>ok</body>');
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const port = server.address().port;

const browser = await chromium.launch({ executablePath: chromeExe() });
const page = await browser.newPage();
await page.goto(`http://127.0.0.1:${port}/`);
const result = await page.evaluate(async () => {
  const mod = await import('/updater.js');
  const res = await fetch('/release.zip');
  const entries = await mod.unzip(await res.arrayBuffer());
  const manifest = entries.find((e) => e.name === 'manifest.json');
  const text = manifest ? new TextDecoder().decode(manifest.data) : '';
  let version = null;
  try { version = JSON.parse(text).version; } catch {}
  return {
    count: entries.length,
    names: entries.map((e) => e.name),
    version,
    latest: mod.parseLatestExtensionRelease(
      '<a href="https://github.com/slickmagic19/Yoink/releases/tag/extension-v1.1.5"></a>' +
      '<a href="https://github.com/slickmagic19/Yoink/releases/tag/extension-v1.1.10"></a>',
    ),
    newer: mod.compareVersions('1.1.10', '1.1.5') > 0 && mod.compareVersions('1.1.4', '1.1.5') < 0,
  };
});
const ok = result.count >= 10 && result.version && result.latest && result.latest.version === '1.1.10' && result.newer;
console.log(`${ok ? 'PASS' : 'FAIL'} unzip ${result.count} entries from the release zip, manifest v${result.version}, latest ${result.latest?.version}, compare ${result.newer}`);
console.log(result.names.join(', '));
await browser.close();
server.close();
process.exit(ok ? 0 : 1);
