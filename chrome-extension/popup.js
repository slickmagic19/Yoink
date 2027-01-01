// Yoink — popup: starts a capture, shows progress, stitches the tiles and
// hands the finished screenshot to the result page.

import { stitchCapture } from './capture.js';
import { getStoredKey, openKeyDialog } from './keydialog.js';
import {
  applyUpdate,
  checkForUpdateThrottled,
  ensureWritePermission,
  loadDirHandle,
  pickExtensionFolder,
} from './updater.js';

const $ = (id) => document.getElementById(id);

const stateIdle = $('stateIdle');
const stateProgress = $('stateProgress');
const stateError = $('stateError');
const progressLabel = $('progressLabel');
const progressFill = $('progressFill');
const progressDetail = $('progressDetail');
const errorText = $('errorText');
const keyStatus = $('keyStatus');
const appVersion = $('appVersion');

let busy = false;
let lastMode = 'full';
let cancelled = false;

function show(view) {
  stateIdle.classList.toggle('hidden', view !== 'idle');
  stateProgress.classList.toggle('hidden', view !== 'progress');
  stateError.classList.toggle('hidden', view !== 'error');
}

function setProgress(label, percent, detail = '') {
  progressLabel.textContent = label;
  progressFill.style.width = Math.max(2, Math.min(100, Math.round(percent * 100))) + '%';
  progressDetail.textContent = detail || '\u00a0';
}

function showError(message) {
  busy = false;
  errorText.textContent = message;
  show('error');
}

function refreshKeyStatus() {
  getStoredKey().then((key) => {
    keyStatus.innerHTML = key
      ? '<span class="key-dot on"></span>imgbb key saved'
      : '<span class="key-dot"></span>imgbb key not set';
  });
}

chrome.runtime.onMessage.addListener((msg) => {
  if (!msg || msg.type !== 'yoink-progress') return;
  if (msg.phase === 'preparing') {
    setProgress('Preparing page…', 0.04, 'Measuring the page and scrolling to the top.');
  } else if (msg.phase === 'capturing') {
    setProgress(`Capturing ${msg.index} of ${msg.total}`, msg.percent, msg.index === 1 ? 'Grabbing the viewport tile by tile.' : 'Scrolling and stitching as we go.');
  }
});

async function startCapture(mode) {
  if (busy) return;
  busy = true;
  cancelled = false;
  lastMode = mode;
  show('progress');
  setProgress('Preparing page…', 0.03);

  let response;
  try {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
    if (!tab || !tab.id) throw new Error('No active tab to capture.');
    response = await chrome.runtime.sendMessage({
      type: 'yoink-start-capture',
      tabId: tab.id,
      windowId: tab.windowId,
      mode,
    });
  } catch (err) {
    response = { ok: false, error: String(err && err.message ? err.message : err) };
  }

  if (cancelled || (response && response.cancelled)) {
    busy = false;
    show('idle');
    return;
  }
  if (!response || !response.ok) {
    showError((response && response.error) || 'The capture didn’t finish. Try again.');
    return;
  }

  setProgress('Stitching the screenshot…', 0.93, 'Putting the tiles together.');
  try {
    const stitched = await stitchCapture(response.capture);
    if (cancelled) {
      busy = false;
      show('idle');
      return;
    }
    const stored = await chrome.runtime.sendMessage({
      type: 'yoink-store-result',
      result: {
        dataUrl: stitched.canvas.toDataURL('image/png'),
        width: stitched.width,
        height: stitched.height,
        scaled: stitched.scaled,
        scale: stitched.scale,
        originalWidth: stitched.originalWidth,
        originalHeight: stitched.originalHeight,
        mode: response.capture.mode,
        title: response.capture.title,
        url: response.capture.url,
      },
    });
    const url = chrome.runtime.getURL('result.html') + '?id=' + encodeURIComponent(stored.id);
    await chrome.tabs.create({ url, active: true });
    window.close();
  } catch (err) {
    showError('Could not finish the capture: ' + (err && err.message ? err.message : err));
  }
}

$('btnFull').addEventListener('click', () => startCapture('full'));
$('btnVisible').addEventListener('click', () => startCapture('visible'));
$('btnRetry').addEventListener('click', () => startCapture(lastMode));
$('btnCancel').addEventListener('click', async () => {
  cancelled = true;
  try {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
    if (tab && tab.id) await chrome.runtime.sendMessage({ type: 'yoink-cancel-capture', tabId: tab.id });
  } catch {}
  busy = false;
  show('idle');
});
$('btnKey').addEventListener('click', () => {
  openKeyDialog({ onSaved: refreshKeyStatus, onRemoved: refreshKeyStatus, saveLabel: 'Save' });
});

refreshKeyStatus();
// The footer version always matches the shipped manifest — never hardcoded.
appVersion.textContent = `v${chrome.runtime.getManifest().version} · Yoink`;

// ---- Self-update ----------------------------------------------------------
// Chrome never updates an unpacked extension on its own, so the popup checks
// GitHub and, with one click, writes the new build straight into the folder you
// linked the first time and reloads itself.
const updateBar = $('updateBar');
const updateText = $('updateText');
const btnUpdate = $('btnUpdate');
let pendingUpdate = null;

async function refreshUpdate() {
  try {
    // Always ask on popup open: a cached "no update" would hide a release
    // published minutes later for the whole cache window.
    const latest = await checkForUpdateThrottled({ force: true });
    pendingUpdate = latest || null;
    if (latest) {
      updateText.textContent = `Update v${latest.version} is available`;
      updateBar.classList.remove('hidden');
    } else {
      updateBar.classList.add('hidden');
    }
  } catch {
    updateBar.classList.add('hidden');
  }
}

btnUpdate.addEventListener('click', async () => {
  if (!pendingUpdate || btnUpdate.disabled) return;
  btnUpdate.disabled = true;
  updateText.textContent = 'Updating…';
  try {
    let handle = await loadDirHandle();
    if (!handle) {
      handle = await pickExtensionFolder();
    } else if (!(await ensureWritePermission(handle))) {
      updateText.textContent = 'Allow folder access, then click Update again';
      btnUpdate.disabled = false;
      return;
    }
    const files = await applyUpdate(pendingUpdate, handle);
    updateText.textContent = `Updated ${files} files — reloading…`;
    setTimeout(() => chrome.runtime.reload(), 700);
  } catch (err) {
    updateText.textContent = 'Update failed: ' + (err && err.message ? err.message : err);
    btnUpdate.disabled = false;
  }
});

refreshUpdate();
