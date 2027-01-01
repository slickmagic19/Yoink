// Yoink — in-extension updater.
//
// Chrome never auto-updates an extension loaded unpacked ("Load unpacked"), so
// Yoink checks GitHub itself, downloads the release zip, unpacks it and writes
// the files straight into the extension folder you linked once. After that a
// single "Update" click (plus Chrome's automatic reload) is all an update takes.

export const RELEASES_FEED = 'https://github.com/slickmagic19/Yoink/releases.atom';
export const REPO_URL = 'https://github.com/slickmagic19/Yoink';
const HANDLE_DB = 'yoink-updates';
const HANDLE_STORE = 'handles';
const HANDLE_KEY = 'extensionDir';
const FEED_STORAGE = 'yoinkUpdateFeed';
export const CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000;

/** Compares two dotted versions: > 0 when `a` is newer than `b`. */
export function compareVersions(a, b) {
  const pa = String(a).split('.').map((n) => parseInt(n, 10) || 0);
  const pb = String(b).split('.').map((n) => parseInt(n, 10) || 0);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const d = (pa[i] || 0) - (pb[i] || 0);
    if (d !== 0) return d;
  }
  return 0;
}

/** Picks the newest `extension-vX.Y.Z` release out of the releases feed. */
export function parseLatestExtensionRelease(xml) {
  const re = /releases\/tag\/(extension-v(\d+\.\d+\.\d+))/g;
  let best = null;
  for (const m of String(xml).matchAll(re)) {
    const tag = m[1];
    const version = m[2];
    if (!best || compareVersions(version, best.version) > 0) {
      best = {
        tag,
        version,
        assetUrl: `${REPO_URL}/releases/download/${tag}/Yoink-FullPage-Chrome-v${version}.zip`,
        pageUrl: `${REPO_URL}/releases/tag/${tag}`,
      };
    }
  }
  return best;
}

async function feedUrl() {
  try {
    const stored = await chrome.storage.local.get(FEED_STORAGE);
    if (stored && stored[FEED_STORAGE]) return stored[FEED_STORAGE];
  } catch {}
  return RELEASES_FEED;
}

/** Returns `{ tag, version, assetUrl, pageUrl }` when a newer build exists, else null. */
export async function checkForUpdate({ current = null } = {}) {
  const mine = current || chrome.runtime.getManifest().version;
  const res = await fetch(await feedUrl(), { cache: 'no-store' });
  if (!res.ok) throw new Error(`GitHub returned HTTP ${res.status}.`);
  const latest = parseLatestExtensionRelease(await res.text());
  if (!latest) return null;
  return compareVersions(latest.version, mine) > 0 ? latest : null;
}

/** Cached check: at most one GitHub request every six hours unless forced. */
export async function checkForUpdateThrottled({ force = false } = {}) {
  const key = 'yoinkUpdateState';
  const now = Date.now();
  let state = null;
  try {
    state = (await chrome.storage.local.get(key))[key] || null;
  } catch {}
  if (!force && state && now - state.at < CHECK_INTERVAL_MS) {
    return state.latest || null;
  }
  let latest = null;
  try {
    latest = await checkForUpdate();
  } catch {
    latest = null;
  }
  try {
    await chrome.storage.local.set({ [key]: { at: now, latest } });
  } catch {}
  return latest;
}

// ---------------------------------------------------------------------------
// zip unpacking (stored + deflate entries)
// ---------------------------------------------------------------------------

async function inflateRaw(bytes) {
  const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream('deflate-raw'));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

/** Unpacks a zip archive into `[{ name, data }]` (directory entries skipped). */
export async function unzip(arrayBuffer) {
  const view = new DataView(arrayBuffer);
  const bytes = new Uint8Array(arrayBuffer);
  let eocd = -1;
  for (let i = bytes.length - 22; i >= Math.max(0, bytes.length - 66000); i--) {
    if (view.getUint32(i, true) === 0x06054b50) {
      eocd = i;
      break;
    }
  }
  if (eocd < 0) throw new Error('That download is not a zip file.');
  const count = view.getUint16(eocd + 10, true);
  let offset = view.getUint32(eocd + 16, true);
  const decoder = new TextDecoder();
  const entries = [];
  for (let i = 0; i < count; i++) {
    if (view.getUint32(offset, true) !== 0x02014b50) throw new Error('Damaged zip directory.');
    const method = view.getUint16(offset + 10, true);
    const compressedSize = view.getUint32(offset + 20, true);
    const nameLen = view.getUint16(offset + 28, true);
    const extraLen = view.getUint16(offset + 30, true);
    const commentLen = view.getUint16(offset + 32, true);
    const localOffset = view.getUint32(offset + 42, true);
    // Windows zip tools write backslash separators; normalise them.
    const name = decoder.decode(bytes.subarray(offset + 46, offset + 46 + nameLen)).split('\\').join('/');
    offset += 46 + nameLen + extraLen + commentLen;
    if (name.endsWith('/')) continue;
    const localNameLen = view.getUint16(localOffset + 26, true);
    const localExtraLen = view.getUint16(localOffset + 28, true);
    const start = localOffset + 30 + localNameLen + localExtraLen;
    const raw = bytes.subarray(start, start + compressedSize);
    const data = method === 0 ? raw : method === 8 ? await inflateRaw(raw) : null;
    if (!data) throw new Error(`Unsupported zip entry: ${name}`);
    entries.push({ name, data });
  }
  return entries;
}

// ---------------------------------------------------------------------------
// linking the extension folder (File System Access API, handle kept in IndexedDB)
// ---------------------------------------------------------------------------

function openDb() {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(HANDLE_DB, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(HANDLE_STORE);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

export async function saveDirHandle(handle) {
  const db = await openDb();
  await new Promise((resolve, reject) => {
    const tx = db.transaction(HANDLE_STORE, 'readwrite');
    tx.objectStore(HANDLE_STORE).put(handle, HANDLE_KEY);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
  });
}

export async function loadDirHandle() {
  try {
    const db = await openDb();
    return await new Promise((resolve) => {
      const tx = db.transaction(HANDLE_STORE, 'readonly');
      const req = tx.objectStore(HANDLE_STORE).get(HANDLE_KEY);
      req.onsuccess = () => resolve(req.result || null);
      req.onerror = () => resolve(null);
    });
  } catch {
    return null;
  }
}

/** Asks for the extension folder the first time; reuses the linked one after. */
export async function pickExtensionFolder() {
  const handle = await window.showDirectoryPicker({ id: 'yoink-extension', mode: 'readwrite' });
  await saveDirHandle(handle);
  return handle;
}

export async function ensureWritePermission(handle) {
  if (!handle || typeof handle.queryPermission !== 'function') return false;
  if ((await handle.queryPermission({ mode: 'readwrite' })) === 'granted') return true;
  return (await handle.requestPermission({ mode: 'readwrite' })) === 'granted';
}

/** Writes every unpacked entry into the linked extension folder. */
export async function writeEntries(dirHandle, entries) {
  for (const { name, data } of entries) {
    const parts = name.split('/').filter(Boolean);
    let dir = dirHandle;
    for (let i = 0; i < parts.length - 1; i++) {
      dir = await dir.getDirectoryHandle(parts[i], { create: true });
    }
    const file = await dir.getFileHandle(parts[parts.length - 1], { create: true });
    const writable = await file.createWritable();
    await writable.write(data);
    await writable.close();
  }
  return entries.length;
}

/** Download → unpack → write into the linked folder. Returns the entry count. */
export async function applyUpdate(latest, dirHandle) {
  const res = await fetch(latest.assetUrl, { cache: 'no-store' });
  if (!res.ok) throw new Error(`Download failed (HTTP ${res.status}).`);
  const entries = await unzip(await res.arrayBuffer());
  return writeEntries(dirHandle, entries);
}
