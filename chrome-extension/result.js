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
  for (const id of ['btnCopy', 'btnSave', 'btnUpload']) $(id).disabled = !enabled;
}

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
  $('sourceLine').textContent = result.title || result.url || 'Screenshot';
  document.title = `Yoink — ${result.title || 'Screenshot'}`;

  try {
    state.canvas = await imageFromDataUrl(result.dataUrl);
  } catch {
    $('loading').classList.add('hidden');
    $('expired').classList.remove('hidden');
    return;
  }
  $('loading').classList.add('hidden');
  $('previewWrap').classList.remove('hidden');
  setEnabled(true);
}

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

$('btnCopy').addEventListener('click', copyImage);
$('btnSave').addEventListener('click', savePng);
$('btnUpload').addEventListener('click', onUploadClicked);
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
  if (e.key === 'Escape' && !modal.classList.contains('hidden') && !state.uploading) hideModal();
});

init();
