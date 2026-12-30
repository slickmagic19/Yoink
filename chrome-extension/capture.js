// Yoink — shared capture helpers: stitch tiles into one canvas, compress for
// imgbb's 32 MB limit, and upload with progress.

export const IMGBB_ENDPOINT = 'https://api.imgbb.com/1/upload';
export const UPLOAD_TARGET_BYTES = 30 * 1024 * 1024; // safe margin under imgbb's 32 MB cap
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
 * Compresses the stitched screenshot so the payload never exceeds imgbb's 32 MB
 * limit: PNG while it fits, then a JPEG quality ladder, then progressive downscale.
 */
export async function prepareForUpload(canvas, { onStage = () => {}, isCancelled = () => false } = {}) {
  const fail = () => {
    const e = new Error('Cancelled.');
    e.cancelled = true;
    return e;
  };
  onStage({ stage: 'compressing', detail: 'Encoding PNG…' });
  const png = await canvasToBlob(canvas, 'image/png');
  const original = png.size;
  if (png.size <= UPLOAD_TARGET_BYTES) {
    onStage({ stage: 'compressing', detail: `PNG ${formatBytes(png.size)} — under the limit` });
    return { blob: png, mime: 'image/png', width: canvas.width, height: canvas.height, original };
  }
  if (isCancelled()) throw fail();

  for (const q of [0.93, 0.85, 0.75, 0.65, 0.55, 0.45]) {
    if (isCancelled()) throw fail();
    const blob = await canvasToBlob(canvas, 'image/jpeg', q);
    onStage({ stage: 'compressing', detail: `JPEG q${Math.round(q * 100)} · ${formatBytes(blob.size)}` });
    if (blob.size <= UPLOAD_TARGET_BYTES) {
      return { blob, mime: 'image/jpeg', width: canvas.width, height: canvas.height, original, quality: q };
    }
  }

  let scale = 0.85;
  while (scale > 0.08) {
    if (isCancelled()) throw fail();
    const scaled = downscale(canvas, scale);
    for (const q of [0.85, 0.7, 0.55]) {
      if (isCancelled()) throw fail();
      const blob = await canvasToBlob(scaled, 'image/jpeg', q);
      onStage({
        stage: 'compressing',
        detail: `JPEG q${Math.round(q * 100)} · ${scaled.width}×${scaled.height} · ${formatBytes(blob.size)}`,
      });
      if (blob.size <= UPLOAD_TARGET_BYTES) {
        return { blob, mime: 'image/jpeg', width: scaled.width, height: scaled.height, original, quality: q };
      }
    }
    scale *= 0.82;
  }
  throw new Error('Couldn’t compress the screenshot under the 32 MB imgbb limit.');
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
