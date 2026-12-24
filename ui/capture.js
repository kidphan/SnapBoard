// Lop phu chup man hinh: khoanh vung -> anh tu luu -> ghi chu -> Copy. Cung lop nay mo lai anh cu de sua tiep.
import { $, el, fillIcons, invoke, listen, picture } from './base.js';
import { COLORS, boundsOf, drawMarks, fontSize, hit, inkOf, move } from './marks.js';

const stage = $('#stage'), ctx = stage.getContext('2d'), bar = $('#bar'), hint = $('#hint'), sizeTag = $('#size'), writer = $('#writer'), saved = $('#saved');
const TOOL_KEYS = { KeyV: 'select', KeyA: 'arrow', KeyR: 'box', KeyT: 'text', KeyN: 'step', KeyB: 'blur' };
const style = { tool: 'arrow', color: COLORS[0].value, size: 2 };
let source = null, view, crop, phase = 'idle', shot = null, reopened = false;
let marks = [], past = [], future = [], active = null, drag = null, pointer = null;
let dirty = false, saveTimer, saving = Promise.resolve(), starting = Promise.resolve(), session = 0;

fillIcons();
for (const { name, value } of COLORS) {
  const dot = el('i'); dot.style.background = value;
  $('#colors').append(el('button', { title: name, 'aria-label': name, 'data-color': value }, dot));
}

// ---- Bat dau va ket thuc ----
const loadImage = (path) => new Promise((resolve, reject) => {
  const image = new Image();
  image.crossOrigin = 'anonymous';
  image.onload = () => resolve(image);
  image.onerror = () => reject(new Error('Không mở được ảnh'));
  image.src = picture(path);
});

function reset() {
  clearTimeout(saveTimer);
  session++;
  source = shot = active = drag = pointer = crop = null;
  marks = []; past = []; future = []; dirty = false; reopened = false; phase = 'idle';
  bar.hidden = hint.hidden = sizeTag.hidden = writer.hidden = true;
  stage.width = stage.height = 1; // tra lai bo nho cua khung hinh 4K khi app nam o khay
}

function fitStage(screen) {
  if (screen) { stage.width = screen.width; stage.height = screen.height; }
  stage.style.width = `${stage.width / devicePixelRatio}px`;
  stage.style.height = `${stage.height / devicePixelRatio}px`;
}
addEventListener('resize', () => { fitStage(); if (source) render(); });

listen('capture', async ({ payload }) => {
  reset();
  const mine = session;
  const image = await loadImage(payload.url);
  if (mine !== session) return;
  source = image;
  fitStage(payload);
  view = { x: 0, y: 0, scale: 1 };
  phase = 'select';
  hint.hidden = payload.whole;
  render();
  await invoke('capture_ready');
  if (mine !== session) return;
  if (payload.whole) await takeShot({ x: 0, y: 0, width: image.width, height: image.height });
});

listen('edit', async ({ payload }) => {
  reset();
  const mine = session;
  const image = await loadImage(payload.url);
  if (mine !== session) return;
  source = image; shot = payload.shot; reopened = true;
  fitStage(payload.screen);
  // Chua cho cho thanh cong cu o duoi; anh nho giu dung co that.
  const margin = 48 * devicePixelRatio, foot = 96 * devicePixelRatio;
  const scale = Math.min(1, (stage.width - margin * 2) / image.width, (stage.height - margin - foot) / image.height);
  view = { scale, x: Math.round((stage.width - image.width * scale) / 2), y: Math.round(margin + (stage.height - margin - foot - image.height * scale) / 2) };
  crop = { x: 0, y: 0, width: image.width, height: image.height };
  marks = JSON.parse(payload.marks);
  phase = 'mark';
  showBar();
  note('Đã tự lưu');
  await invoke('capture_ready');
});

async function takeShot(rect) {
  crop = rect; phase = 'mark'; hint.hidden = true;
  showBar();
  note('Đang lưu…');
  starting = invoke('begin_shot', { rect });
  try { shot = await starting; note('Đã tự lưu'); if (dirty) queueSave(); } catch (error) { note(String(error), true); }
}

async function finish(copy) {
  if (phase === 'closing') return;
  commitText();
  if (phase === 'select') { await invoke('close_capture'); return reset(); }
  phase = 'closing';
  try {
    // Bam rat nhanh thi anh goc co the chua ghi xong.
    shot ??= await starting.catch((error) => { if (copy) throw error; return null; });
    if (!shot) { await invoke('close_capture'); return reset(); }
    await flush();
    if (copy) await invoke('copy_item', { kind: 'shots', id: shot.id, plain: false });
    await invoke('close_capture');
    reset();
  } catch (error) { phase = 'mark'; note(String(error), true); }
}

// ---- Luu ----
function note(text, bad = false) { saved.textContent = text; saved.title = bad ? text : ''; saved.classList.toggle('bad', bad); }

function queueSave() {
  dirty = true;
  note('Đang lưu…');
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => flush().catch((error) => note(String(error), true)), 600);
}

/** Cac lan luu noi duoi nhau, nen ban cu khong bao gio ghi de len ban moi. */
function flush() {
  clearTimeout(saveTimer);
  saving = saving.catch(() => {}).then(async () => {
    if (!dirty || !shot) return;
    dirty = false;
    const id = shot.id;
    try {
      const { x, y, width, height } = crop, out = document.createElement('canvas');
      out.width = width; out.height = height;
      const o = out.getContext('2d');
      o.translate(-x, -y);
      o.drawImage(source, 0, 0);
      drawMarks(o, source, marks);
      const local = structuredClone(marks);
      for (const mark of local) move(mark, -x, -y);
      const head = new TextEncoder().encode(JSON.stringify(local));
      const png = new Uint8Array(await (await new Promise((done) => out.toBlob(done, 'image/png'))).arrayBuffer());
      const body = new Uint8Array(4 + head.length + png.length);
      new DataView(body.buffer).setUint32(0, head.length, true);
      body.set(head, 4); body.set(png, 4 + head.length);
      await invoke('save_shot', body, { headers: { 'x-shot': id } });
      if (!dirty) note('Đã tự lưu');
    } catch (error) { dirty = true; throw error; }
  });
  return saving;
}

// ---- Lich su thao tac ----
function change(edit) {
  past.push(structuredClone(marks)); future = [];
  edit();
  queueSave(); render(); syncBar();
}
function travel(from, to) {
  if (!from.length) return;
  to.push(structuredClone(marks));
  marks = from.pop(); active = null;
  queueSave(); render(); syncBar();
}
const undo = () => travel(past, future), redo = () => travel(future, past);
const removeActive = () => { if (active !== null) change(() => { marks.splice(active, 1); active = null; }); };

// ---- Thanh cong cu ----
function showBar() { bar.hidden = false; syncBar(); render(); }
function syncBar() {
  const mark = marks[active];
  const color = mark?.color ?? style.color, size = mark?.size ?? style.size;
  for (const b of $('#tools').children) b.setAttribute('aria-pressed', b.dataset.tool === style.tool);
  for (const b of $('#colors').children) b.setAttribute('aria-pressed', b.dataset.color === color);
  for (const b of $('#sizes').children) b.setAttribute('aria-pressed', Number(b.dataset.size) === size);
  $('#undo').disabled = !past.length; $('#redo').disabled = !future.length;
}
function setTool(tool) { commitText(); style.tool = tool; if (tool !== 'select') active = null; syncBar(); render(); }
function setStyle(key, value) {
  style[key] = value;
  if (!writer.hidden) { writing[key] = value; placeWriter(); }
  else if (active !== null && marks[active].type !== 'blur') return change(() => { marks[active][key] = value; });
  syncBar();
}
bar.addEventListener('mousedown', (event) => event.preventDefault()); // giu con tro o o dang go chu
bar.addEventListener('click', (event) => {
  const { tool, color, size } = event.target.closest('button')?.dataset ?? {};
  if (tool) setTool(tool); else if (color) setStyle('color', color); else if (size) setStyle('size', Number(size));
});
$('#undo').onclick = undo; $('#redo').onclick = redo;
$('#close').onclick = () => finish(false); $('#copy').onclick = () => finish(true);

// ---- Ve man hinh ----
const toScreen = (r) => ({ x: view.x + r.x * view.scale, y: view.y + r.y * view.scale, w: (r.width ?? r.w) * view.scale, h: (r.height ?? r.h) * view.scale });
const css = (value) => `${value / devicePixelRatio}px`;

function render() {
  const { width: W, height: H } = stage, dpr = devicePixelRatio;
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.clearRect(0, 0, W, H);
  ctx.setTransform(view.scale, 0, 0, view.scale, view.x, view.y);
  ctx.drawImage(source, 0, 0);
  const area = crop ?? drag?.rect;
  if (phase !== 'select' && crop) {
    ctx.save();
    ctx.beginPath(); ctx.rect(crop.x, crop.y, crop.width, crop.height); ctx.clip();
    drawMarks(ctx, source, drag?.draft ? [...marks, drag.draft] : marks);
    ctx.restore();
  }
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  const box = area && toScreen(area);
  if (!reopened) {
    ctx.fillStyle = 'rgb(0 0 0 / .5)';
    ctx.beginPath(); ctx.rect(0, 0, W, H);
    if (box) ctx.rect(box.x, box.y, box.w, box.h);
    ctx.fill('evenodd');
  }
  if (box) {
    ctx.strokeStyle = '#4f46e5'; ctx.lineWidth = 2 * dpr;
    ctx.strokeRect(box.x - dpr, box.y - dpr, box.w + 2 * dpr, box.h + 2 * dpr);
    if (phase === 'mark' && !reopened) {
      ctx.fillStyle = '#fff'; ctx.lineWidth = 1.5 * dpr;
      for (const [hx, hy] of handles(box)) { ctx.beginPath(); ctx.arc(hx, hy, 4.5 * dpr, 0, Math.PI * 2); ctx.fill(); ctx.stroke(); }
    }
  } else if (phase === 'select' && pointer) {
    ctx.strokeStyle = 'rgb(255 255 255 / .75)'; ctx.lineWidth = 1;
    ctx.beginPath(); ctx.moveTo(pointer.x + .5, 0); ctx.lineTo(pointer.x + .5, H); ctx.moveTo(0, pointer.y + .5); ctx.lineTo(W, pointer.y + .5); ctx.stroke();
  }
  if (active !== null && marks[active] && writer.hidden) {
    const b = toScreen(boundsOf(marks[active])), pad = 4 * dpr;
    ctx.setLineDash([5 * dpr, 4 * dpr]); ctx.lineWidth = 1.5 * dpr;
    for (const [color, offset] of [['#fff', 0], ['#4f46e5', 5 * dpr]]) { ctx.strokeStyle = color; ctx.lineDashOffset = offset; ctx.strokeRect(b.x - pad, b.y - pad, b.w + pad * 2, b.h + pad * 2); }
    ctx.setLineDash([]);
  }
  layout(area, box);
}

function layout(area, box) {
  sizeTag.hidden = !area;
  if (!area) return;
  const gap = 10, W = stage.width / devicePixelRatio, H = stage.height / devicePixelRatio;
  const [x, y, w, h] = [box.x, box.y, box.w, box.h].map((v) => v / devicePixelRatio);
  sizeTag.textContent = `${area.width} × ${area.height}`;
  sizeTag.style.left = `${Math.max(8, x)}px`;
  sizeTag.style.top = `${y - 30 >= 8 ? y - 30 : y + 8}px`;
  if (bar.hidden) return;
  const { offsetWidth: bw, offsetHeight: bh } = bar;
  const below = y + h + gap, above = y - bh - gap;
  bar.style.left = `${Math.max(8, Math.min(x + w - bw, W - bw - 8))}px`;
  bar.style.top = `${below + bh <= H - 8 ? below : above >= 8 ? above : H - bh - 16}px`;
}

const handles = ({ x, y, w, h }) => [[x, y], [x + w / 2, y], [x + w, y], [x + w, y + h / 2], [x + w, y + h], [x + w / 2, y + h], [x, y + h], [x, y + h / 2]];
const CURSORS = ['nwse', 'ns', 'nesw', 'ew', 'nwse', 'ns', 'nesw', 'ew'];
function handleAt(p) {
  if (phase !== 'mark' || reopened) return -1;
  return handles(toScreen(crop)).findIndex(([x, y]) => Math.hypot(p.x - x, p.y - y) <= 10 * devicePixelRatio);
}

// ---- Chuot ----
const at = (event) => {
  const x = event.clientX * devicePixelRatio, y = event.clientY * devicePixelRatio;
  return { x, y, sx: (x - view.x) / view.scale, sy: (y - view.y) / view.scale };
};
const inCrop = (p) => p.sx >= crop.x && p.sy >= crop.y && p.sx <= crop.x + crop.width && p.sy <= crop.y + crop.height;
const span = (a, b) => ({ x: Math.min(a.sx, b.sx), y: Math.min(a.sy, b.sy), w: Math.abs(a.sx - b.sx), h: Math.abs(a.sy - b.sy) });
const clamp = (v, low, high) => Math.max(low, Math.min(high, v));
function pixelRect(a, b) {
  const x1 = clamp(Math.round(Math.min(a.sx, b.sx)), 0, source.width), x2 = clamp(Math.round(Math.max(a.sx, b.sx)), 0, source.width);
  const y1 = clamp(Math.round(Math.min(a.sy, b.sy)), 0, source.height), y2 = clamp(Math.round(Math.max(a.sy, b.sy)), 0, source.height);
  return { x: x1, y: y1, width: x2 - x1, height: y2 - y1 };
}
const topMark = (p) => marks.findLastIndex((m) => hit(m, p.sx, p.sy, 5 * devicePixelRatio / view.scale));

stage.addEventListener('pointerdown', (event) => {
  if (!source || phase === 'closing') return;
  if (event.button === 2 && phase === 'select') return void finish(false);
  if (event.button !== 0) return;
  const p = at(event);
  stage.setPointerCapture(event.pointerId);
  if (phase === 'select') { hint.hidden = true; drag = { from: p }; return; }
  if (!writer.hidden) return void commitText();
  const handle = handleAt(p);
  if (handle >= 0) { drag = { handle, start: { ...crop } }; return; }
  if (!inCrop(p)) { active = null; syncBar(); return render(); }
  const base = { x: p.sx, y: p.sy, color: style.color, size: style.size, unit: devicePixelRatio / view.scale };
  if (style.tool === 'select') {
    const found = topMark(p);
    active = found < 0 ? null : found;
    if (active !== null) drag = { moving: true, last: p, before: structuredClone(marks), moved: false };
    syncBar(); render();
  } else if (style.tool === 'step') change(() => { marks.push({ type: 'step', ...base }); active = marks.length - 1; });
  else if (style.tool === 'text') startText({ type: 'text', text: '', ...base });
  else drag = { from: p, base };
});

stage.addEventListener('pointermove', (event) => {
  if (!source || phase === 'closing') return;
  const p = pointer = at(event);
  if (!drag) {
    const handle = handleAt(p);
    stage.style.cursor = phase === 'select' ? 'crosshair' : handle >= 0 ? `${CURSORS[handle]}-resize` : !inCrop(p) ? 'default' : style.tool === 'select' ? (topMark(p) >= 0 ? 'move' : 'default') : style.tool === 'text' ? 'text' : 'crosshair';
    if (phase === 'select') render();
    return;
  }
  if (phase === 'select') drag.rect = pixelRect(drag.from, p);
  else if (drag.handle !== undefined) crop = resized(drag, p);
  else if (drag.moving) { move(marks[active], p.sx - drag.last.sx, p.sy - drag.last.sy); drag.last = p; drag.moved = true; }
  else drag.draft = style.tool === 'arrow' ? { type: 'arrow', ...drag.base, x2: p.sx, y2: p.sy } : { type: style.tool, ...drag.base, ...clipped(span(drag.from, p)) };
  render();
});

stage.addEventListener('pointerup', async () => {
  const done = drag;
  drag = null;
  if (!done || !source) return;
  if (phase === 'select') {
    if (done.rect?.width >= 8 && done.rect.height >= 8) return takeShot(done.rect);
    hint.hidden = false; return render();
  }
  if (done.handle !== undefined) {
    if (!shot) return;
    try { await invoke('recrop_shot', { id: shot.id, rect: crop }); queueSave(); } catch (error) { crop = done.start; note(String(error), true); render(); }
  } else if (done.moving) {
    if (done.moved) { past.push(done.before); future = []; queueSave(); syncBar(); }
  } else if (done.draft) {
    const b = boundsOf(done.draft), small = 6 * done.base.unit;
    const enough = done.draft.type === 'arrow' ? Math.hypot(done.draft.x2 - done.draft.x, done.draft.y2 - done.draft.y) >= small * 2 : b.w >= small && b.h >= small;
    if (enough) change(() => { marks.push(done.draft); active = marks.length - 1; }); else render();
  }
});

stage.addEventListener('dblclick', (event) => {
  if (phase !== 'mark' || style.tool !== 'select') return;
  const found = topMark(at(event));
  if (marks[found]?.type === 'text') startText(marks[found], found);
});

/** Vung che va khung khong tran ra ngoai anh. */
function clipped({ x, y, w, h }) {
  const x1 = Math.max(x, crop.x), y1 = Math.max(y, crop.y);
  return { x: x1, y: y1, w: Math.max(0, Math.min(x + w, crop.x + crop.width) - x1), h: Math.max(0, Math.min(y + h, crop.y + crop.height) - y1) };
}

function resized({ handle, start }, p) {
  let [x1, y1, x2, y2] = [start.x, start.y, start.x + start.width, start.y + start.height];
  if ([0, 6, 7].includes(handle)) x1 = clamp(Math.round(p.sx), 0, x2 - 8);
  if ([2, 3, 4].includes(handle)) x2 = clamp(Math.round(p.sx), x1 + 8, source.width);
  if ([0, 1, 2].includes(handle)) y1 = clamp(Math.round(p.sy), 0, y2 - 8);
  if ([4, 5, 6].includes(handle)) y2 = clamp(Math.round(p.sy), y1 + 8, source.height);
  return { x: x1, y: y1, width: x2 - x1, height: y2 - y1 };
}

// ---- Go chu ----
let writing = null, rewriting = -1;
function startText(mark, index = -1) {
  writing = structuredClone(mark); rewriting = index;
  active = null;
  writer.value = writing.text;
  writer.hidden = false;
  placeWriter(); syncBar();
  // Doi het su kien chuot, khong thi trinh duyet keo tieu diem ve canvas.
  setTimeout(() => writer.focus());
}
function placeWriter() {
  writing.text = writer.value;
  const b = boundsOf(writing), s = toScreen(b), px = fontSize(writing) * view.scale;
  Object.assign(writer.style, {
    left: css(s.x), top: css(s.y), width: css(s.w + px * 0.3), height: css(s.h), padding: `${css(px * 0.3)} 0 0 ${css(px * 0.5)}`,
    font: `600 ${css(px)}/${css(px * 1.35)} "Segoe UI Variable Text", "Segoe UI", sans-serif`,
    background: writing.color, color: inkOf(writing.color), borderRadius: css(6 * writing.unit * view.scale),
  });
}
function commitText() {
  if (writer.hidden) return;
  writer.hidden = true;
  const mark = { ...writing, text: writer.value.replace(/\s+$/, '') }, index = rewriting;
  if (index >= 0 && mark.text === marks[index].text && mark.color === marks[index].color && mark.size === marks[index].size) return render();
  if (index < 0 && !mark.text) return render();
  change(() => {
    if (index < 0) marks.push(mark); else if (mark.text) marks[index] = mark; else marks.splice(index, 1);
    active = mark.text ? (index < 0 ? marks.length - 1 : index) : null;
  });
}
writer.addEventListener('input', placeWriter);

// ---- Ban phim ----
document.addEventListener('keydown', (event) => {
  if (!source || phase === 'closing' || event.isComposing) return;
  if (!writer.hidden) {
    if (event.key === 'Escape' || (event.key === 'Enter' && event.ctrlKey)) { event.preventDefault(); commitText(); }
    return;
  }
  const ctrl = event.ctrlKey, onButton = document.activeElement?.closest?.('#bar button');
  let action;
  if (event.key === 'Escape') action = () => finish(false);
  else if (phase === 'select') { if (event.key === 'Enter') action = () => takeShot({ x: 0, y: 0, width: source.width, height: source.height }); }
  else if ((event.key === 'Enter' && !onButton) || (ctrl && event.code === 'KeyC')) action = () => finish(true);
  else if (ctrl && event.code === 'KeyZ') action = event.shiftKey ? redo : undo;
  else if (ctrl && event.code === 'KeyY') action = redo;
  else if (event.key === 'Delete' || event.key === 'Backspace') action = removeActive;
  else if (!ctrl && !event.altKey && TOOL_KEYS[event.code]) action = () => setTool(TOOL_KEYS[event.code]);
  if (action) { event.preventDefault(); action(); }
});
