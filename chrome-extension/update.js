// Yoink — the update page. Runs in a real tab (not the popup) because Chrome
// closes a popup as soon as a folder picker takes focus, which made
// showDirectoryPicker abort. Here the picker works, the release zip is written
// into the linked extension folder and the extension reloads itself.

import {
  applyUpdate,
  checkForUpdate,
  ensureWritePermission,
  loadDirHandle,
  pickExtensionFolder,
} from './updater.js';

const $ = (id) => document.getElementById(id);
const views = ['checking', 'available', 'busy', 'uptodate', 'failed'];

function show(view) {
  for (const v of views) $(v).classList.toggle('hidden', v !== view);
}

const current = chrome.runtime.getManifest().version;
let latest = null;

async function init() {
  try {
    latest = await checkForUpdate();
  } catch (err) {
    $('title').textContent = 'Could not check for updates';
    $('failedText').textContent = 'GitHub could not be reached: ' + (err && err.message ? err.message : err);
    show('failed');
    $('btnGo').classList.add('hidden');
    return;
  }
  if (!latest) {
    $('title').textContent = "You're up to date";
    $('uptodateText').textContent = `Yoink v${current} is the newest extension build.`;
    show('uptodate');
    return;
  }
  $('title').textContent = `Yoink v${latest.version} is available`;
  $('currentPill').textContent = `v${current}`;
  $('latestPill').textContent = `v${latest.version}`;
  show('available');
  $('btnGo').classList.remove('hidden');
}

$('btnLater').addEventListener('click', () => window.close());

$('btnGo').addEventListener('click', async () => {
  if (!latest) return;
  $('btnGo').disabled = true;
  show('busy');
  try {
    let handle = await loadDirHandle();
    if (!handle) {
      $('busyText').textContent = 'Pick the folder you loaded Yoink from (the one with manifest.json)…';
      handle = await pickExtensionFolder();
    } else if (!(await ensureWritePermission(handle))) {
      throw new Error('Chrome needs permission to write into the linked folder.');
    }
    $('busyText').textContent = `Downloading v${latest.version}…`;
    const files = await applyUpdate(latest, handle);
    $('busyText').textContent = `Updated ${files} files — reloading Yoink…`;
    setTimeout(() => {
      chrome.runtime.reload();
      window.close();
    }, 700);
  } catch (err) {
    const message = err && err.message ? err.message : String(err);
    $('title').textContent = 'Update failed';
    $('failedText').textContent = /abort/i.test(message)
      ? 'Folder selection was cancelled.'
      : `${message} — you can still grab the zip from ${latest.pageUrl}`;
    show('failed');
    $('btnGo').disabled = false;
    $('btnGo').classList.remove('hidden');
  }
});

init();
