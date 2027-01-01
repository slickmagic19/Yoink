// Yoink — result page: preview the stitched screenshot, copy/save it, or upload
// it to imgbb with compression, progress and a copied link.

import {
  abortUpload,
  blobToBase64,
  canvasToBlob,
  formatBytes,
  getEndpoint,
  prepareForUpload,
  uploadPrepared,
} from './capture.js';
import { getStoredKey, openKeyDialog } from './keydialog.js';

const $ = (id) => document.getElementById(id);

const state = {
  result: null,
  canvas: null,
  originalCanvas: null,
  cropped: false,
  uploading: false,
  cancelled: false,
  lastStage: 'Preparing…',
};

let toastTimer = 0;
function toast(text) {
  const el = $('toast');
  el.textContent = text;
  el.classList.add('show');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.classList.remove('show'), 2200);
}

function timestamp() {
  const d = new Date();
  const p = (n) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}_${p(d.getHours())}-${p(d.getMinutes())}-${p(d.getSeconds())}`;
}

async function imageFromDataUrl(dataUrl) {
  const img = new Image();
  img.src = dataUrl;
  await img.decode();
  const canvas = document.createElement('canvas');
  canvas.width = img.naturalWidth;
  canvas.height = img.naturalHeight;
  canvas.getContext('2d').drawImage(img, 0, 0);
  return canvas;
}

function setEnabled(enabled) {
  for (const id of ['btnCrop', 'btnCopy', 'btnSave', 'btnUpload', 'railCrop', 'railCopy', 'railSave', 'railUpload']) {
    $(id).disabled = !enabled;
  }
}

/** The floating rail answers "is the screenshot taller than the window?" */
function refreshSideRail() {
  const rail = $('sideRail');
  if (!rail) return;
  const tall = document.documentElement.scrollHeight > window.innerHeight + 120;
  const cropping = $('cropOverlay') && !$('cropOverlay').classList.contains('hidden');
  rail.classList.toggle('show', tall && !cropping && !$('previewWrap').classList.contains('hidden'));
}
window.addEventListener('scroll', refreshSideRail, { passive: true });
window.addEventListener('resize', refreshSideRail);

async function init() {
  const id = new URLSearchParams(location.search).get('id') || '';
  let result = null;
  try {
    const response = await chrome.runtime.sendMessage({ type: 'yoink-take-result', id });
    result = response && response.result;
  } catch {}
  if (!result || !result.dataUrl) {
    $('loading').classList.add('hidden');
    $('expired').classList.remove('hidden');
    return;
  }
  state.result = result;
  $('shot').src = result.dataUrl;
  $('sizePill').textContent = `${result.width} × ${result.height} px`;
  $('modePill').textContent = result.mode === 'visible' ? 'Visible area' : 'Full page';
  if (result.scaled) {
    const pill = $('scalePill');
    pill.textContent = `Scaled ${Math.round(result.scale * 100)}% to fit canvas limits`;
    pill.classList.remove('hidden');
  }
  const sourceLine = $('sourceLine');
  sourceLine.textContent = result.title || result.url || 'Screenshot';
  sourceLine.title = result.url || result.title || '';
  document.title = `Yoink — ${result.title || 'Screenshot'}`;

  try {
    state.canvas = await imageFromDataUrl(result.dataUrl);
  } catch {
    $('loading').classList.add('hidden');
    $('expired').classList.remove('hidden');
    return;
  }
  state.originalCanvas = state.canvas;
  $('loading').classList.add('hidden');
  $('previewWrap').classList.remove('hidden');
  setEnabled(true);
  refreshSideRail();
}

// ---- Crop ------------------------------------------------------------------

const imgEl = $('shot');
const overlay = $('cropOverlay');
const cropBox = $('cropBox');
const cropBadge = $('cropBadge');
const cropBar = $('cropBar');
const cropDoneBar = $('cropDoneBar');
const btnCropApply = $('btnCropApply');

const crop = { active: false, rect: null, mode: null, startX: 0, startY: 0, orig: null };

function dispSize() {
  const r = imgEl.getBoundingClientRect();
  return { w: r.width, h: r.height };
}

function scaleToNatural() {
  const d = dispSize();
  return {
    sx: state.canvas.width / Math.max(d.w, 1),
    sy: state.canvas.height / Math.max(d.h, 1),
  };
}

function clampRect(r) {
  const d = dispSize();
  const min = 4;
  const x = Math.min(Math.max(0, r.x), Math.max(0, d.w - min));
  const y = Math.min(Math.max(0, r.y), Math.max(0, d.h - min));
  const w = Math.min(Math.max(min, r.w), d.w - x);
  const h = Math.min(Math.max(min, r.h), d.h - y);
  return { x, y, w, h };
}

function paintCrop() {
  if (!crop.rect) {
    cropBox.classList.add('hidden');
    btnCropApply.disabled = true;
    return;
  }
  cropBox.classList.remove('hidden');
  const r = crop.rect;
  cropBox.style.left = r.x + 'px';
  cropBox.style.top = r.y + 'px';
  cropBox.style.width = r.w + 'px';
  cropBox.style.height = r.h + 'px';
  const { sx, sy } = scaleToNatural();
  cropBadge.textContent = `${Math.max(1, Math.round(r.w * sx))} × ${Math.max(1, Math.round(r.h * sy))} px`;
  btnCropApply.disabled = r.w < 6 || r.h < 6;
}

function startCrop() {
  if (!state.canvas || crop.active || state.uploading) return;
  crop.active = true;
  crop.mode = null;
  crop.rect = null; // selection starts empty: the user drags the area to keep
  overlay.classList.remove('hidden');
  cropBar.classList.remove('hidden');
  cropDoneBar.classList.add('hidden');
  document.body.classList.add('cropping');
  setEnabled(false);
  $('btnCrop').disabled = true;
  paintCrop();
}

function endCrop() {
  crop.active = false;
  crop.mode = null;
  overlay.classList.add('hidden');
  cropBar.classList.add('hidden');
  document.body.classList.remove('cropping');
  setEnabled(true);
}

function updateShot() {
  $('shot').src = state.canvas.toDataURL('image/png');
  $('sizePill').textContent = `${state.canvas.width} × ${state.canvas.height} px`;
}

function applyCrop() {
  if (!crop.active || !crop.rect || crop.rect.w < 6 || crop.rect.h < 6) return;
  const { sx, sy } = scaleToNatural();
  const r = crop.rect;
  const cx = Math.max(0, Math.min(state.canvas.width - 1, Math.round(r.x * sx)));
  const cy = Math.max(0, Math.min(state.canvas.height - 1, Math.round(r.y * sy)));
  const cw = Math.max(1, Math.min(state.canvas.width - cx, Math.round(r.w * sx)));
  const ch = Math.max(1, Math.min(state.canvas.height - cy, Math.round(r.h * sy)));
  const out = document.createElement('canvas');
  out.width = cw;
  out.height = ch;
  out.getContext('2d').drawImage(state.canvas, cx, cy, cw, ch, 0, 0, cw, ch);
  state.canvas = out;
  state.cropped = true;
  $('cropNote').textContent = `Cropped to ${cw} × ${ch} px — copy, save and upload use the cropped image.`;
  endCrop();
  updateShot();
  cropDoneBar.classList.remove('hidden');
  toast(`Cropped to ${cw} × ${ch} px`);
}

function resetCrop() {
  if (!state.originalCanvas) return;
  state.canvas = state.originalCanvas;
  state.cropped = false;
  cropDoneBar.classList.add('hidden');
  updateShot();
  toast('Crop reset');
}

function evPos(e) {
  const r = imgEl.getBoundingClientRect();
  return { x: e.clientX - r.left, y: e.clientY - r.top };
}

overlay.addEventListener('pointerdown', (e) => {
  if (!crop.active) return;
  e.preventDefault();
  try {
    overlay.setPointerCapture(e.pointerId);
  } catch {}
  const p = evPos(e);
  const handle = e.target && e.target.dataset ? e.target.dataset.h : null;
  crop.startX = p.x;
  crop.startY = p.y;
  if (handle) {
    crop.mode = 'resize:' + handle;
    crop.orig = { ...crop.rect };
  } else if (e.target === cropBox) {
    crop.mode = 'move';
    crop.orig = { ...crop.rect };
  } else {
    crop.mode = 'create';
    crop.rect = clampRect({ x: p.x, y: p.y, w: 1, h: 1 });
    cropBox.classList.remove('hidden');
    paintCrop();
  }
});

overlay.addEventListener('pointermove', (e) => {
  if (!crop.active || !crop.mode) return;
  const p = evPos(e);
  const d = dispSize();
  if (crop.mode === 'create') {
    const x = Math.min(crop.startX, p.x);
    const y = Math.min(crop.startY, p.y);
    crop.rect = clampRect({ x, y, w: Math.abs(p.x - crop.startX), h: Math.abs(p.y - crop.startY) });
  } else if (crop.mode === 'move') {
    const dx = p.x - crop.startX;
    const dy = p.y - crop.startY;
    crop.rect = clampRect({
      x: Math.min(Math.max(0, crop.orig.x + dx), d.w - crop.orig.w),
      y: Math.min(Math.max(0, crop.orig.y + dy), d.h - crop.orig.h),
      w: crop.orig.w,
      h: crop.orig.h,
    });
  } else if (crop.mode.startsWith('resize:')) {
    const h = crop.mode.slice(7);
    let { x, y, w, h: rh } = crop.orig;
    let x2 = x + w;
    let y2 = y + rh;
    if (h.includes('w')) x = Math.min(Math.max(0, x + (p.x - crop.startX)), x2 - 8);
    if (h.includes('e')) x2 = Math.max(Math.min(d.w, x2 + (p.x - crop.startX)), x + 8);
    if (h.includes('n')) y = Math.min(Math.max(0, y + (p.y - crop.startY)), y2 - 8);
    if (h.includes('s')) y2 = Math.max(Math.min(d.h, y2 + (p.y - crop.startY)), y + 8);
    crop.rect = clampRect({ x, y, w: x2 - x, h: y2 - y });
  }
  paintCrop();
});

const endCropPointer = () => {
  crop.mode = null;
};
overlay.addEventListener('pointerup', endCropPointer);
overlay.addEventListener('pointercancel', endCropPointer);

// ---- Copy / Save -----------------------------------------------------------

async function copyImage() {
  if (!state.canvas) return;
  try {
    const blob = await canvasToBlob(state.canvas, 'image/png');
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })]);
    toast('Image copied to clipboard');
  } catch (err) {
    toast('Couldn’t copy the image — Save PNG works everywhere');
  }
}

async function savePng() {
  if (!state.canvas) return;
  try {
    const blob = await canvasToBlob(state.canvas, 'image/png');
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `Yoink_${timestamp()}.png`;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 5000);
    toast('Saved as PNG');
  } catch (err) {
    toast('Couldn’t save the screenshot');
  }
}

// ---- Upload modal ----------------------------------------------------------

const modal = $('modal');

function showModal(which) {
  modal.classList.remove('hidden');
  $('modalProgress').classList.toggle('hidden', which !== 'progress');
  $('modalSuccess').classList.toggle('hidden', which !== 'success');
  $('modalError').classList.toggle('hidden', which !== 'error');
}

function hideModal() {
  modal.classList.add('hidden');
}

function setModalProgress(title, percent, detail) {
  $('modalTitle').textContent = title;
  $('modalBar').style.width = Math.max(2, Math.min(100, Math.round(percent * 100))) + '%';
  $('modalDetail').textContent = detail || '\u00a0';
}

async function startUpload(key) {
  if (!state.canvas || state.uploading) return;
  state.uploading = true;
  state.cancelled = false;
  setEnabled(false);
  showModal('progress');
  $('modalCancel').disabled = false;
  setModalProgress('Uploading to imgbb', 0.02, 'Preparing the image…');

  try {
    const prepared = await prepareForUpload(state.canvas, {
      onStage: (s) => {
        state.lastStage = s.detail;
        setModalProgress('Compressing the image', 0.12, s.detail);
      },
      isCancelled: () => state.cancelled,
    });

    setModalProgress('Uploading to imgbb', 0.2, `Uploading ${formatBytes(prepared.blob.size)} (${prepared.mime.split('/')[1].toUpperCase()})…`);
    const base64 = await blobToBase64(prepared.blob);
    const endpoint = await getEndpoint();
    const uploaded = await uploadPrepared({
      endpoint,
      key,
      base64,
      onProgress: (loaded, total) => {
        const fraction = total > 0 ? loaded / total : 0;
        setModalProgress(
          'Uploading to imgbb',
          0.2 + fraction * 0.78,
          `${Math.round(fraction * 100)}% · ${formatBytes(loaded)} of ${formatBytes(total)}`,
        );
      },
    });

    // Copy the link straight away, then show the success card.
    let copied = false;
    try {
      await navigator.clipboard.writeText(uploaded.url);
      copied = true;
    } catch {}
    $('resultUrl').value = uploaded.url;
    $('modalSuccess').querySelector('p').textContent = copied ? 'The link is on your clipboard.' : 'Copy the link below.';
    showModal('success');
    $('btnDone').focus();
    if (copied) toast('Link copied to clipboard');
    state.uploading = false;
    setEnabled(true);
  } catch (err) {
    state.uploading = false;
    setEnabled(true);
    if (err && err.cancelled) {
      hideModal();
      toast('Upload cancelled');
      return;
    }
    if (err && err.invalidKey) {
      hideModal();
      openKeyDialog({
        initialError: 'imgbb rejected that key. Check it and try again.',
        onSaved: (newKey) => startUpload(newKey),
      });
      return;
    }
    $('modalErrorText').textContent = (err && err.message) || 'Something went wrong.';
    showModal('error');
  }
}

async function onUploadClicked() {
  const key = await getStoredKey();
  if (!key) {
    openKeyDialog({ onSaved: (newKey) => startUpload(newKey) });
    return;
  }
  startUpload(key);
}

// ---- Wiring ----------------------------------------------------------------

$('btnCrop').addEventListener('click', startCrop);
$('btnCropCancel').addEventListener('click', endCrop);
$('btnCropApply').addEventListener('click', applyCrop);
$('btnCropReset').addEventListener('click', resetCrop);
$('btnCopy').addEventListener('click', copyImage);
$('btnSave').addEventListener('click', savePng);
$('btnUpload').addEventListener('click', onUploadClicked);
// Floating rail mirrors the toolbar for long screenshots.
$('railCrop').addEventListener('click', startCrop);
$('railCopy').addEventListener('click', copyImage);
$('railSave').addEventListener('click', savePng);
$('railUpload').addEventListener('click', onUploadClicked);
$('btnKey').addEventListener('click', () => openKeyDialog({ onRemoved: () => toast('imgbb key removed') }));
$('btnClose').addEventListener('click', () => window.close());
$('modalCancel').addEventListener('click', () => {
  state.cancelled = true;
  abortUpload();
});
$('btnCopyAgain').addEventListener('click', async () => {
  try {
    await navigator.clipboard.writeText($('resultUrl').value);
    toast('Link copied to clipboard');
  } catch {
    $('resultUrl').select();
    toast('Press Ctrl+C to copy the link');
  }
});
$('btnOpenLink').addEventListener('click', () => {
  window.open($('resultUrl').value, '_blank', 'noopener');
});
$('btnDone').addEventListener('click', hideModal);
$('btnErrClose').addEventListener('click', hideModal);
$('btnErrRetry').addEventListener('click', async () => {
  const key = await getStoredKey();
  if (key) startUpload(key);
  else openKeyDialog({ onSaved: (newKey) => startUpload(newKey) });
});
document.addEventListener('keydown', (e) => {
  if (crop.active) {
    if (e.key === 'Escape') {
      e.preventDefault();
      endCrop();
    } else if (e.key === 'Enter') {
      e.preventDefault();
      applyCrop();
    }
    return;
  }
  if (e.key === 'Escape' && !modal.classList.contains('hidden') && !state.uploading) hideModal();
  else if ((e.key === 'c' || e.key === 'C') && !e.ctrlKey && !e.metaKey && !e.altKey && modal.classList.contains('hidden')) {
    startCrop();
  }
});

init();
