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
  baseCanvas: null,
  cropOffset: { x: 0, y: 0 },
  annotations: [],
  tool: null,
  ink: '#E3193B',
  text: null,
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
  syncAnnotUI();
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
    const imgCanvas = await imageFromDataUrl(result.dataUrl);
    state.originalCanvas = imgCanvas;
    state.baseCanvas = imgCanvas;
    state.canvas = imgCanvas;
  } catch {
    $('loading').classList.add('hidden');
    $('expired').classList.remove('hidden');
    return;
  }
  state.annotations = [];
  state.cropOffset = { x: 0, y: 0 };
  $('loading').classList.add('hidden');
  $('previewWrap').classList.remove('hidden');
  setEnabled(true);
  renderOverlay();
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
  refreshSideRail();
  paintCrop();
}

function endCrop() {
  crop.active = false;
  crop.mode = null;
  overlay.classList.add('hidden');
  cropBar.classList.add('hidden');
  document.body.classList.remove('cropping');
  setEnabled(true);
  refreshSideRail();
}

function updateShot() {
  if (!state.baseCanvas) return;
  $('shot').src = state.baseCanvas.toDataURL('image/png');
  $('sizePill').textContent = `${state.baseCanvas.width} × ${state.baseCanvas.height} px`;
  renderOverlay();
  renderExport();
}

function applyCrop() {
  if (!crop.active || !crop.rect || crop.rect.w < 6 || crop.rect.h < 6) return;
  const { sx, sy } = scaleToNatural();
  const r = crop.rect;
  const base = state.baseCanvas;
  const cx = Math.max(0, Math.min(base.width - 1, Math.round(r.x * sx)));
  const cy = Math.max(0, Math.min(base.height - 1, Math.round(r.y * sy)));
  const cw = Math.max(1, Math.min(base.width - cx, Math.round(r.w * sx)));
  const ch = Math.max(1, Math.min(base.height - cy, Math.round(r.h * sy)));
  const out = document.createElement('canvas');
  out.width = cw;
  out.height = ch;
  out.getContext('2d').drawImage(base, cx, cy, cw, ch, 0, 0, cw, ch);
  state.baseCanvas = out;
  // Keep the annotations already drawn, re-based on the cropped image.
  state.cropOffset = { x: state.cropOffset.x + cx, y: state.cropOffset.y + cy };
  state.annotations = state.annotations.map((a) => translateAnnotation(a, -cx, -cy));
  state.cropped = true;
  $('cropNote').textContent = `Cropped to ${cw} × ${ch} px — copy, save and upload use the cropped image.`;
  endCrop();
  updateShot();
  cropDoneBar.classList.remove('hidden');
  toast(`Cropped to ${cw} × ${ch} px`);
}

function resetCrop() {
  if (!state.originalCanvas) return;
  const off = state.cropOffset;
  state.baseCanvas = state.originalCanvas;
  state.cropOffset = { x: 0, y: 0 };
  state.annotations = state.annotations.map((a) => translateAnnotation(a, off.x, off.y));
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

// ---- Annotations -----------------------------------------------------------
// The desktop app's capture tools: pen, line, arrow, rectangle and text in the
// same eight inks, drawn in image pixels so Copy / Save / Upload bake them in.

const INKS = [
  ['Red', '#E3193B'],
  ['Orange', '#F97316'],
  ['Yellow', '#F5C400'],
  ['Green', '#0D8626'],
  ['Blue', '#0064E0'],
  ['Purple', '#7C3AED'],
  ['Black', '#0A1317'],
  ['White', '#FFFFFF'],
];
const TEXT_FONT = '"Segoe UI", -apple-system, BlinkMacSystemFont, "Helvetica Neue", Arial, sans-serif';
const TOOL_KEYS = { '1': 'pen', '2': 'line', '3': 'arrow', '4': 'rect', '5': 'text' };

const drawLayer = $('drawLayer');
const annotCanvas = $('annotCanvas');
const textEditor = $('textEditor');
const paletteEl = $('palette');

state.ink = INKS[0][1];

let draft = null;
let drawStart = null;
let paletteTrigger = null;

/** Desktop stroke widths (3.5 px / 3 px) and 22 px text at the capture's pixel scale. */
function annotScale() {
  return window.devicePixelRatio || 1;
}

function toImagePos(e) {
  const r = annotCanvas.getBoundingClientRect();
  return {
    x: ((e.clientX - r.left) / Math.max(r.width, 1)) * state.baseCanvas.width,
    y: ((e.clientY - r.top) / Math.max(r.height, 1)) * state.baseCanvas.height,
  };
}

function translateAnnotation(a, dx, dy) {
  if (a.kind === 'pen') return { ...a, pts: a.pts.map((p) => ({ x: p.x + dx, y: p.y + dy })) };
  if (a.kind === 'line' || a.kind === 'arrow') {
    return { ...a, a: { x: a.a.x + dx, y: a.a.y + dy }, b: { x: a.b.x + dx, y: a.b.y + dy } };
  }
  return { ...a, x: a.x + dx, y: a.y + dy };
}

function arrowHead(a, b, width) {
  const dx = a.x - b.x;
  const dy = a.y - b.y;
  const len = Math.hypot(dx, dy);
  if (len < 0.5) return null;
  const ux = dx / len;
  const uy = dy / len;
  const head = Math.min(Math.max(width * 4.6, 11), len * 0.85);
  const sin = Math.sin(0.48);
  const cos = Math.cos(0.48);
  return [
    { x: b.x + (ux * cos - uy * sin) * head, y: b.y + (ux * sin + uy * cos) * head },
    { x: b.x + (ux * cos + uy * sin) * head, y: b.y + (-ux * sin + uy * cos) * head },
  ];
}

function drawAnnotation(ctx, a) {
  ctx.save();
  if (a.kind === 'text') {
    ctx.fillStyle = a.color;
    ctx.font = `600 ${a.size}px ${TEXT_FONT}`;
    ctx.textBaseline = 'top';
    ctx.fillText(a.text, a.x, a.y);
    ctx.restore();
    return;
  }
  ctx.strokeStyle = a.color;
  ctx.lineWidth = a.width;
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';
  if (a.kind === 'pen') {
    ctx.beginPath();
    const pts = a.pts;
    if (pts.length === 1) {
      ctx.moveTo(pts[0].x, pts[0].y);
      ctx.lineTo(pts[0].x + 0.01, pts[0].y);
    } else {
      ctx.moveTo(pts[0].x, pts[0].y);
      for (let i = 1; i < pts.length; i++) ctx.lineTo(pts[i].x, pts[i].y);
    }
    ctx.stroke();
  } else if (a.kind === 'line') {
    ctx.beginPath();
    ctx.moveTo(a.a.x, a.a.y);
    ctx.lineTo(a.b.x, a.b.y);
    ctx.stroke();
  } else if (a.kind === 'arrow') {
    ctx.beginPath();
    ctx.moveTo(a.a.x, a.a.y);
    ctx.lineTo(a.b.x, a.b.y);
    ctx.stroke();
    const head = arrowHead(a.a, a.b, a.width);
    if (head) {
      ctx.beginPath();
      ctx.moveTo(head[0].x, head[0].y);
      ctx.lineTo(a.b.x, a.b.y);
      ctx.lineTo(head[1].x, head[1].y);
      ctx.stroke();
    }
  } else if (a.kind === 'rect') {
    const radius = Math.max(0, Math.min(a.width / 2 + 1.5, a.w / 2, a.h / 2));
    ctx.beginPath();
    ctx.roundRect(a.x, a.y, a.w, a.h, radius);
    ctx.stroke();
  }
  ctx.restore();
}

function renderOverlay() {
  const base = state.baseCanvas;
  if (!base) return;
  if (annotCanvas.width !== base.width || annotCanvas.height !== base.height) {
    annotCanvas.width = base.width;
    annotCanvas.height = base.height;
  }
  const ctx = annotCanvas.getContext('2d');
  ctx.clearRect(0, 0, annotCanvas.width, annotCanvas.height);
  for (const a of state.annotations) drawAnnotation(ctx, a);
  if (draft) drawAnnotation(ctx, draft);
}

/** The canvas that Copy, Save PNG and Upload use: base image + every annotation. */
function renderExport() {
  const base = state.baseCanvas;
  if (!base) return;
  const out = document.createElement('canvas');
  out.width = base.width;
  out.height = base.height;
  const ctx = out.getContext('2d');
  ctx.drawImage(base, 0, 0);
  for (const a of state.annotations) drawAnnotation(ctx, a);
  state.canvas = out;
}

function refreshAnnotations() {
  renderOverlay();
  renderExport();
  syncAnnotUI();
}

function syncAnnotUI() {
  const enabled = !!state.baseCanvas && !crop.active && !state.uploading;
  document.querySelectorAll('[data-tool]').forEach((b) => {
    const on = b.dataset.tool === state.tool;
    b.classList.toggle('active', on);
    b.classList.toggle('tool-active', on);
    b.setAttribute('aria-pressed', String(on));
    b.disabled = !enabled;
  });
  document.querySelectorAll('[data-ink-btn]').forEach((b) => {
    b.disabled = !enabled;
    const open = paletteTrigger === b;
    b.classList.toggle('open', open);
    b.setAttribute('aria-expanded', String(open));
  });
  document.querySelectorAll('[data-undo]').forEach((b) => {
    b.disabled = !enabled || state.annotations.length === 0;
  });
  document.querySelectorAll('[data-swatch-dot]').forEach((d) => {
    d.style.background = state.ink;
  });
  paletteEl.querySelectorAll('.swatch').forEach((s) => s.classList.toggle('selected', s.dataset.ink === state.ink));
  drawLayer.classList.toggle('active', !!state.tool && enabled);
  drawLayer.classList.toggle('text-mode', state.tool === 'text');
}

function buildPalette() {
  paletteEl.replaceChildren();
  for (const [name, hex] of INKS) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'swatch';
    btn.dataset.ink = hex;
    btn.title = name;
    btn.setAttribute('aria-label', name);
    const dot = document.createElement('span');
    dot.className = 'dot';
    dot.style.background = hex;
    btn.appendChild(dot);
    btn.addEventListener('click', (e) => {
      e.stopPropagation();
      state.ink = hex;
      if (state.text) {
        state.text.color = hex;
        textEditor.style.color = hex;
        textEditor.style.borderColor = hex;
      }
      closePalette();
      syncAnnotUI();
    });
    paletteEl.appendChild(btn);
  }
}

function openPalette(trigger) {
  paletteTrigger = trigger;
  paletteEl.classList.remove('hidden');
  const r = trigger.getBoundingClientRect();
  const pw = paletteEl.offsetWidth;
  const ph = paletteEl.offsetHeight;
  let left;
  let top;
  if (trigger.closest('.side-rail')) {
    left = r.left - pw - 8;
    top = r.top + r.height / 2 - ph / 2;
  } else {
    left = r.left + r.width / 2 - pw / 2;
    top = r.bottom + 6;
  }
  left = Math.max(8, Math.min(window.innerWidth - pw - 8, left));
  top = Math.max(8, Math.min(window.innerHeight - ph - 8, top));
  paletteEl.style.left = left + 'px';
  paletteEl.style.top = top + 'px';
  syncAnnotUI();
}

function closePalette() {
  if (!paletteTrigger) return;
  paletteTrigger = null;
  paletteEl.classList.add('hidden');
  syncAnnotUI();
}

function togglePalette(trigger) {
  if (paletteTrigger === trigger) {
    closePalette();
    return;
  }
  closePalette();
  openPalette(trigger);
}

function setTool(tool) {
  state.tool = state.tool === tool ? null : tool;
  if (state.tool !== 'text' && state.text) commitText();
  closePalette();
  syncAnnotUI();
}

function openTextEditor(pos) {
  const layer = drawLayer.getBoundingClientRect();
  const kx = layer.width / Math.max(state.baseCanvas.width, 1);
  const size = 22 * annotScale();
  textEditor.value = '';
  textEditor.style.fontSize = Math.max(11, size * kx) + 'px';
  textEditor.style.color = state.ink;
  textEditor.style.borderColor = state.ink;
  textEditor.style.left = Math.max(0, pos.x * kx - 4) + 'px';
  textEditor.style.top = Math.max(0, pos.y * kx) + 'px';
  textEditor.style.width = '72px';
  textEditor.classList.remove('hidden');
  state.text = { pos, color: state.ink };
  textEditor.focus();
  requestAnimationFrame(() => {
    if (state.text && document.activeElement !== textEditor) textEditor.focus();
  });
}

function commitText() {
  const session = state.text;
  if (!session) return;
  state.text = null;
  const value = textEditor.value.trim();
  textEditor.value = '';
  textEditor.classList.add('hidden');
  if (document.activeElement === textEditor) textEditor.blur();
  if (value) {
    state.annotations.push({
      kind: 'text',
      x: session.pos.x,
      y: session.pos.y,
      text: value,
      size: 22 * annotScale(),
      color: session.color,
    });
    refreshAnnotations();
  }
}

function cancelText() {
  if (!state.text) return;
  state.text = null;
  textEditor.value = '';
  textEditor.classList.add('hidden');
  if (document.activeElement === textEditor) textEditor.blur();
}

function undoAnnotation() {
  if (state.text || !state.annotations.length) return;
  state.annotations.pop();
  refreshAnnotations();
}

function onDrawDown(e) {
  if (!state.tool || crop.active || state.uploading || !state.baseCanvas) return;
  if (e.target === textEditor) return;
  if (e.button !== 0) return;
  if (state.text) commitText();
  const p = toImagePos(e);
  if (state.tool === 'text') {
    e.preventDefault();
    openTextEditor(p);
    return;
  }
  e.preventDefault();
  try {
    drawLayer.setPointerCapture(e.pointerId);
  } catch {}
  drawStart = p;
  const s = annotScale();
  if (state.tool === 'pen') draft = { kind: 'pen', pts: [p], color: state.ink, width: 3.5 * s };
  else if (state.tool === 'line') draft = { kind: 'line', a: p, b: { ...p }, color: state.ink, width: 3.5 * s };
  else if (state.tool === 'arrow') draft = { kind: 'arrow', a: p, b: { ...p }, color: state.ink, width: 3.5 * s };
  else if (state.tool === 'rect') draft = { kind: 'rect', x: p.x, y: p.y, w: 0, h: 0, color: state.ink, width: 3 * s };
  renderOverlay();
}

function onDrawMove(e) {
  if (!draft) return;
  const p = toImagePos(e);
  if (draft.kind === 'pen') {
    const last = draft.pts[draft.pts.length - 1];
    if (Math.hypot(p.x - last.x, p.y - last.y) >= 1.2 * annotScale()) draft.pts.push(p);
  } else if (draft.kind === 'line' || draft.kind === 'arrow') {
    draft.b = p;
  } else if (draft.kind === 'rect') {
    draft.x = Math.min(drawStart.x, p.x);
    draft.y = Math.min(drawStart.y, p.y);
    draft.w = Math.abs(p.x - drawStart.x);
    draft.h = Math.abs(p.y - drawStart.y);
  }
  renderOverlay();
}

function onDrawUp() {
  const d = draft;
  draft = null;
  if (!d) return;
  let keep = false;
  if (d.kind === 'pen') {
    let len = 0;
    for (let i = 1; i < d.pts.length; i++) len += Math.hypot(d.pts[i].x - d.pts[i - 1].x, d.pts[i].y - d.pts[i - 1].y);
    keep = d.pts.length >= 2 && len > 2;
  } else if (d.kind === 'line' || d.kind === 'arrow') {
    keep = Math.hypot(d.b.x - d.a.x, d.b.y - d.a.y) > 3;
  } else if (d.kind === 'rect') {
    keep = d.w > 3 && d.h > 3;
  }
  if (keep) {
    state.annotations.push(d);
    refreshAnnotations();
  } else {
    renderOverlay();
  }
}

buildPalette();
drawLayer.addEventListener('pointerdown', onDrawDown);
drawLayer.addEventListener('pointermove', onDrawMove);
drawLayer.addEventListener('pointerup', onDrawUp);
drawLayer.addEventListener('pointercancel', onDrawUp);
textEditor.addEventListener('keydown', (e) => {
  e.stopPropagation();
  if (e.key === 'Enter') {
    e.preventDefault();
    commitText();
  } else if (e.key === 'Escape') {
    e.preventDefault();
    cancelText();
  }
});
textEditor.addEventListener('blur', commitText);
textEditor.addEventListener('input', () => {
  const s = 22 * annotScale();
  const ctx = annotCanvas.getContext('2d');
  ctx.save();
  ctx.font = `600 ${s}px ${TEXT_FONT}`;
  const w = ctx.measureText(textEditor.value || ' ').width;
  ctx.restore();
  const layerW = drawLayer.getBoundingClientRect().width;
  const kx = layerW / Math.max(state.baseCanvas.width, 1);
  const left = parseFloat(textEditor.style.left) || 0;
  textEditor.style.width = Math.min(Math.max(72, w * kx + 16), Math.max(72, layerW - left - 8)) + 'px';
});
document.querySelectorAll('[data-tool]').forEach((b) => b.addEventListener('click', () => setTool(b.dataset.tool)));
document.querySelectorAll('[data-ink-btn]').forEach((b) => b.addEventListener('click', (e) => {
  e.stopPropagation();
  togglePalette(b);
}));
document.querySelectorAll('[data-undo]').forEach((b) => b.addEventListener('click', undoAnnotation));
document.addEventListener('pointerdown', (e) => {
  if (!paletteTrigger) return;
  if (paletteEl.contains(e.target)) return;
  if (e.target.closest && e.target.closest('[data-ink-btn]')) return;
  closePalette();
});
window.addEventListener('scroll', closePalette, { passive: true });
window.addEventListener('resize', closePalette);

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
  if (e.key === 'Escape') {
    if (paletteTrigger) closePalette();
    else if (!modal.classList.contains('hidden') && !state.uploading) hideModal();
    return;
  }
  const t = e.target;
  if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable)) return;
  if (!modal.classList.contains('hidden')) return;
  if ((e.ctrlKey || e.metaKey) && !e.altKey && (e.key === 'z' || e.key === 'Z')) {
    if (state.annotations.length) {
      e.preventDefault();
      undoAnnotation();
    }
    return;
  }
  if (e.ctrlKey || e.metaKey || e.altKey) return;
  const tool = TOOL_KEYS[e.key];
  if (tool && state.baseCanvas && !state.uploading) {
    e.preventDefault();
    setTool(tool);
  } else if (e.key === 'c' || e.key === 'C') {
    startCrop();
  }
});

init();
