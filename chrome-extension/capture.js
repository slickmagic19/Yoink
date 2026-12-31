// Yoink — shared capture helpers: stitch tiles into one canvas, compress for
// the web, and upload with progress.

export const IMGBB_ENDPOINT = 'https://api.imgbb.com/1/upload';
// Compression policy: screenshots are optimized for the web, never for the
// upload limit alone. Small ones stay lossless PNG, bigger ones become JPEG at
// the highest quality that fits the 2 MB web target, and downscaling kicks in
// only when the target cannot be met at full resolution. Nothing goes out above
// the 5 MB hard ceiling (imgbb's own cap is 32 MB).
export const PNG_KEEP_BYTES = 1024 * 1024;
export const WEB_TARGET_BYTES = 2 * 1024 * 1024;
export const WEB_HARD_LIMIT_BYTES = 5 * 1024 * 1024;
export const MAX_CANVAS_EDGE = 16384;

export function loadImage(src) {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error('A captured tile could not be decoded.'));
    img.src = src;
  });
}

export function formatBytes(n) {
  if (!Number.isFinite(n)) return '';
  if (n >= 1024 * 1024) return (n / (1024 * 1024)).toFixed(1) + ' MB';
  if (n >= 1024) return Math.round(n / 1024) + ' KB';
  return n + ' B';
}

/**
 * Stitches the viewport tiles into a single canvas.
 * Tiles overlap on the last step; each tile is clipped to the part of the page
 * it actually covers so no content is drawn twice.
 */
export async function stitchCapture(capture) {
  const { tiles, viewportWidth: vw, viewportHeight: vh, pageHeight } = capture;
  if (!tiles || tiles.length === 0) throw new Error('No screenshot tiles were captured.');

  const first = await loadImage(tiles[0].dataUrl);
  const scaleX = first.width / vw; // device pixels per CSS pixel
  const fullHeight = Math.max(1, Math.round(pageHeight * scaleX));
  const fit = Math.min(1, MAX_CANVAS_EDGE / Math.max(fullHeight, 1), MAX_CANVAS_EDGE / Math.max(first.width, 1));

  const canvas = document.createElement('canvas');
  canvas.width = Math.max(1, Math.round(first.width * fit));
  canvas.height = Math.max(1, Math.round(fullHeight * fit));
  const ctx = canvas.getContext('2d');
  ctx.imageSmoothingEnabled = true;
  ctx.imageSmoothingQuality = 'high';

  for (let i = 0; i < tiles.length; i++) {
    const tile = tiles[i];
    const img = i === 0 ? first : await loadImage(tile.dataUrl);
    const visibleCss = Math.max(1, Math.min(vh, pageHeight - tile.y));
    const srcH = Math.min(img.height, Math.max(1, Math.round(visibleCss * scaleX)));
    const dstY = Math.round(tile.y * scaleX * fit);
    const dstH = Math.max(1, Math.round(srcH * fit));
    ctx.drawImage(img, 0, 0, img.width, srcH, 0, dstY, canvas.width, dstH);
  }

  return {
    canvas,
    width: canvas.width,
    height: canvas.height,
    scaled: fit < 1,
    scale: fit,
    originalWidth: first.width,
    originalHeight: fullHeight,
  };
}

export function canvasToBlob(canvas, type, quality) {
  return new Promise((resolve, reject) => {
    canvas.toBlob(
      (blob) => (blob ? resolve(blob) : reject(new Error('The screenshot could not be encoded.'))),
      type,
      quality,
    );
  });
}

function downscale(canvas, scale) {
  const w = Math.max(1, Math.round(canvas.width * scale));
  const h = Math.max(1, Math.round(canvas.height * scale));
  const c = document.createElement('canvas');
  c.width = w;
  c.height = h;
  const ctx = c.getContext('2d');
  ctx.imageSmoothingEnabled = true;
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(canvas, 0, 0, w, h);
  return c;
}

/**
 * Compresses the stitched screenshot for the web: PNG while it is small, then
 * WebP (Chrome's own encoder — about half the size of JPEG at the same visual
 * quality), then JPEG as the universal fallback. Qualities walk 0.92 → 0.48 at
 * full resolution and only downscale when the 2 MB web target cannot be met.
 * Never produces a payload above the 5 MB hard ceiling.
 */
export async function prepareForUpload(canvas, { onStage = () => {}, isCancelled = () => false } = {}) {
  const fail = () => {
    const e = new Error('Cancelled.');
    e.cancelled = true;
    return e;
  };
  const CODECS = [
    { type: 'image/webp', mime: 'image/webp', qualities: [0.92, 0.82, 0.7, 0.58] },
    { type: 'image/jpeg', mime: 'image/jpeg', qualities: [0.9, 0.8, 0.7, 0.58, 0.48] },
  ];

  onStage({ stage: 'compressing', detail: 'Encoding PNG…' });
  const png = await canvasToBlob(canvas, 'image/png');
  const original = png.size;
  if (png.size <= PNG_KEEP_BYTES) {
    onStage({ stage: 'compressing', detail: `PNG ${formatBytes(png.size)} — already web-ready` });
    return { blob: png, mime: 'image/png', width: canvas.width, height: canvas.height, original };
  }
  if (isCancelled()) throw fail();

  let bestUnderHard = null;
  let scale = 1;
  for (;;) {
    if (isCancelled()) throw fail();
    const target = scale < 0.999 ? downscale(canvas, scale) : canvas;
    for (const codec of CODECS) {
      for (const q of codec.qualities) {
        if (isCancelled()) throw fail();
        const blob = await canvasToBlob(target, codec.type, q);
        // Browsers that cannot encode a type hand back a PNG; skip those.
        if (blob.type !== codec.type) break;
        onStage({
          stage: 'compressing',
          detail:
            (scale < 0.999
              ? `${codec.mime === 'image/webp' ? 'WebP' : 'JPEG'} q${Math.round(q * 100)} · ${target.width}×${target.height} · ${formatBytes(blob.size)}`
              : `${codec.mime === 'image/webp' ? 'WebP' : 'JPEG'} q${Math.round(q * 100)} · ${formatBytes(blob.size)}`),
        });
        if (blob.size <= WEB_TARGET_BYTES) {
          return { blob, mime: codec.mime, width: target.width, height: target.height, original, quality: q };
        }
        if (!bestUnderHard && blob.size <= WEB_HARD_LIMIT_BYTES) {
          bestUnderHard = {
            blob,
            mime: codec.mime,
            width: target.width,
            height: target.height,
            original,
            quality: q,
          };
        }
      }
    }
    if (scale <= 0.3) break;
    scale *= 0.82;
  }
  if (bestUnderHard) return bestUnderHard;
  throw new Error('Couldn’t compress the screenshot under 5 MB.');
}

export function blobToBase64(blob) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const s = String(reader.result || '');
      resolve(s.slice(s.indexOf(',') + 1));
    };
    reader.onerror = () => reject(new Error('The screenshot could not be read.'));
    reader.readAsDataURL(blob);
  });
}

export function validateApiKey(key) {
  const k = String(key || '').trim();
  if (!k) return 'Paste your imgbb API key first.';
  if (k.length < 16) return 'That key looks too short — imgbb keys are 32 characters.';
  if (!/^[A-Za-z0-9_-]+$/.test(k)) return 'That key has characters imgbb keys don’t use.';
  return null;
}

export async function getEndpoint() {
  try {
    const { imgbbEndpoint } = await chrome.storage.local.get('imgbbEndpoint');
    return imgbbEndpoint || IMGBB_ENDPOINT;
  } catch {
    return IMGBB_ENDPOINT;
  }
}

/**
 * Uploads the base64 image to imgbb with XHR so the UI can show real upload
 * progress and cancel the transfer. Resolves with `{ url, viewerUrl, deleteUrl }`.
 */
export function uploadPrepared({ endpoint, key, base64, onProgress = () => {} }) {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open('POST', endpoint);
    xhr.setRequestHeader('Content-Type', 'application/x-www-form-urlencoded; charset=utf-8');
    xhr.timeout = 180000;
    xhr.upload.onprogress = (e) => {
      if (e.lengthComputable) onProgress(e.loaded, e.total);
    };
    xhr.onload = () => {
      let json = null;
      try {
        json = JSON.parse(xhr.responseText);
      } catch {}
      if (xhr.status >= 200 && xhr.status < 300 && json && json.success && json.data) {
        const url = json.data.url || json.data.display_url;
        if (url) {
          resolve({ url, viewerUrl: json.data.url_viewer || url, deleteUrl: json.data.delete_url || null });
        } else {
          reject(new Error('imgbb accepted the upload but returned no link.'));
        }
        return;
      }
      const message = (json && json.error && json.error.message) || `imgbb rejected the upload (HTTP ${xhr.status}).`;
      const err = new Error(message);
      err.status = xhr.status;
      err.invalidKey = xhr.status === 400 || /key/i.test(message);
      reject(err);
    };
    xhr.onerror = () => reject(new Error('Couldn’t reach imgbb. Check your connection and try again.'));
    xhr.ontimeout = () => reject(new Error('The upload timed out. Try again.'));
    xhr.onabort = () => {
      const err = new Error('Cancelled.');
      err.cancelled = true;
      reject(err);
    };
    const body = 'key=' + encodeURIComponent(key) + '&image=' + encodeURIComponent(base64);
    xhr.send(body);
    uploadPrepared.abortCurrent = () => xhr.abort();
  });
}

export function abortUpload() {
  if (typeof uploadPrepared.abortCurrent === 'function') {
    uploadPrepared.abortCurrent();
    uploadPrepared.abortCurrent = null;
  }
}
