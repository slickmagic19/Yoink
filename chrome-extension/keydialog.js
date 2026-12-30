// Yoink — the shared "Connect imgbb" key dialog used by the popup and the result page.

import { validateApiKey } from './capture.js';

export const KEY_STORAGE = 'yoinkImgbbKey';

export async function getStoredKey() {
  try {
    const o = await chrome.storage.local.get(KEY_STORAGE);
    return o[KEY_STORAGE] || '';
  } catch {
    return '';
  }
}

/**
 * Opens the modal to add / replace / remove the imgbb API key.
 * `onSaved(key)` fires after the key is stored, `onRemoved()` after it is deleted,
 * `initialError` shows an inline message.
 */
export function openKeyDialog({ onSaved, onRemoved, initialError = '', saveLabel = 'Save & upload' } = {}) {
  const backdrop = document.createElement('div');
  backdrop.className = 'modal-backdrop';
  backdrop.innerHTML = `
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="keyDialogTitle">
      <h2 id="keyDialogTitle">Connect imgbb</h2>
      <p>Yoink uploads screenshots to imgbb and copies the link to your clipboard. Your API key is stored locally in this Chrome profile and never leaves it.</p>
      <label class="field-label" for="keyInput">imgbb API key</label>
      <div class="input-wrap">
        <input id="keyInput" class="input" type="password" placeholder="Paste your API key" autocomplete="off" spellcheck="false" />
        <button id="keyShow" class="link" type="button" aria-label="Toggle key visibility">Show</button>
      </div>
      <div id="keyError" class="field-error"></div>
      <div class="modal-actions">
        <div class="left">
          <a class="link" href="https://api.imgbb.com/" target="_blank" rel="noopener noreferrer">Get a free API key</a>
          <button id="keyRemove" class="link link-danger hidden" type="button">Remove key</button>
        </div>
        <div class="right">
          <button id="keyCancel" class="btn btn-secondary" type="button">Cancel</button>
          <button id="keySave" class="btn btn-primary" type="button"></button>
        </div>
      </div>
    </div>`;
  document.body.appendChild(backdrop);

  const input = backdrop.querySelector('#keyInput');
  const show = backdrop.querySelector('#keyShow');
  const error = backdrop.querySelector('#keyError');
  const save = backdrop.querySelector('#keySave');
  const cancel = backdrop.querySelector('#keyCancel');
  const remove = backdrop.querySelector('#keyRemove');
  save.textContent = saveLabel;

  getStoredKey().then((existing) => {
    if (existing) {
      input.value = existing;
      remove.classList.remove('hidden');
    }
    input.focus();
    input.select();
  });
  if (initialError) error.textContent = initialError;

  const close = () => {
    document.removeEventListener('keydown', onKey);
    backdrop.remove();
  };
  const submit = async () => {
    const value = input.value.trim();
    const problem = validateApiKey(value);
    if (problem) {
      error.textContent = problem;
      input.focus();
      return;
    }
    await chrome.storage.local.set({ [KEY_STORAGE]: value });
    close();
    if (onSaved) onSaved(value);
  };
  const onKey = (e) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      close();
    } else if (e.key === 'Enter') {
      e.preventDefault();
      submit();
    }
  };

  show.addEventListener('click', () => {
    const hidden = input.type === 'password';
    input.type = hidden ? 'text' : 'password';
    show.textContent = hidden ? 'Hide' : 'Show';
  });
  cancel.addEventListener('click', close);
  save.addEventListener('click', submit);
  remove.addEventListener('click', async () => {
    await chrome.storage.local.remove(KEY_STORAGE);
    close();
    if (onRemoved) onRemoved();
  });
  backdrop.addEventListener('mousedown', (e) => {
    if (e.target === backdrop) close();
  });
  document.addEventListener('keydown', onKey);
  return backdrop;
}
