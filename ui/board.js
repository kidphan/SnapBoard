// Bang chon nhanh: lich su clipboard, cum ghim, anh chup. Con tro luon nam o o tim, danh sach di bang phim.
import { $, ago, el, fillIcons, icon, invoke, keyLabels, listen, picture } from './base.js';

const query = $('#query'), items = $('#items'), empty = $('#empty'), actions = $('#actions'), editor = $('#editor'), toast = $('#toast');
const PLACEHOLDER = { clips: 'Tìm trong clipboard', snippets: 'Tìm cụm ghim', shots: 'Tìm ảnh theo ngày, ví dụ 24/12' };
let tab = 'clips', rows = [], selected = 0, editing = null, loadNumber = 0, toastTimer;

fillIcons();

async function load({ keep = false } = {}) {
  const number = ++loadNumber, current = keep ? rows[selected]?.id : null;
  let found = await invoke(`list_${tab}`, tab === 'shots' ? {} : { query: query.value.trim() });
  if (number !== loadNumber) return; // da co lan tim moi hon
  if (tab === 'shots') {
    const text = query.value.trim();
    found = found.filter((s) => dayOf(s.created_at).includes(text));
  }
  rows = found;
  const again = rows.findIndex((r) => r.id === current);
  selected = again >= 0 ? again : keep ? Math.min(selected, Math.max(rows.length - 1, 0)) : 0;
  draw();
}

const dayOf = (ms) => { const d = new Date(ms); return `${d.getDate()}/${d.getMonth() + 1}/${d.getFullYear()} ${d.toTimeString().slice(0, 5)}`; };
const fileName = (path) => path.split('\\').pop();

function clipRow(clip) {
  if (clip.kind === 'image') {
    return [el('span', { className: 'tile' }, el('img', { src: picture(`/clip/${clip.id}`), alt: '', loading: 'lazy' })), `Ảnh ${clip.width} × ${clip.height}`];
  }
  if (clip.kind === 'files') {
    const files = clip.preview.split('\n');
    return [el('span', { className: 'tile' }, icon('file')), files.length > 1 ? `${files.length} tệp: ${files.map(fileName).join(', ')}` : fileName(files[0])];
  }
  return [el('span', { className: 'tile' }, icon('text')), clip.preview.replace(/\s+/g, ' ').trim()];
}

function draw() {
  for (const button of document.querySelectorAll('[role=tab]')) button.setAttribute('aria-selected', button.dataset.tab === tab);
  $('#add').hidden = tab !== 'snippets';
  query.placeholder = PLACEHOLDER[tab];
  items.classList.toggle('grid', tab === 'shots');
  let group = null;
  const nodes = [];
  rows.forEach((row, index) => {
    const pick = { role: 'option', id: `row${index}`, onclick: () => select(index), ondblclick: () => paste(false) };
    if (tab === 'shots') {
      nodes.push(el('div', { className: 'shot', ...pick },
        el('img', { src: picture(`/thumb/${row.id}?v=${row.updated_at}`), alt: `Ảnh chụp ${dayOf(row.created_at)}`, loading: 'lazy' }),
        el('span', {}, el('span', { textContent: ago(row.created_at) }), el('span', { textContent: `${row.width} × ${row.height}` }))));
      return;
    }
    if (tab === 'snippets' && row.group !== group) {
      group = row.group;
      if (group) nodes.push(el('p', { className: 'group', textContent: group }));
    }
    const hint = index < 9 && el('kbd', { textContent: `Ctrl ${index + 1}` });
    const [tile, main, sub] = tab === 'clips'
      ? [...clipRow(row), [row.source, ago(row.used_at)].filter(Boolean).join(' · ')]
      : [null, row.title, row.content.replace(/\s+/g, ' ').trim()];
    nodes.push(el('div', { className: 'row', ...pick }, tile,
      el('div', { className: 'body' }, el('p', { className: 'main', textContent: main }), el('p', { className: 'sub', textContent: sub })), hint));
  });
  items.replaceChildren(...nodes);
  items.hidden = !rows.length;
  empty.hidden = !!rows.length;
  if (!rows.length) drawEmpty();
  select(selected);
}

async function drawEmpty() {
  const texts = {
    clips: ['Chưa có gì trong clipboard', 'Copy chữ, ảnh hay tệp ở bất kỳ đâu, chúng sẽ hiện ở đây.'],
    snippets: ['Chưa có cụm nào', 'Bấm “Thêm cụm”, hoặc sang Clipboard chọn một dòng rồi bấm Ghim.'],
    shots: ['Chưa có ảnh nào', ''],
  };
  let [title, text] = query.value.trim() ? [`Không thấy “${query.value.trim()}”`, 'Thử từ ngắn hơn. Gõ không dấu vẫn tìm được.'] : texts[tab];
  if (!text && tab === 'shots') text = `Bấm ${keyLabels((await invoke('get_settings')).settings.hotkey_region).join(' + ') || 'phím chụp'} để chụp vùng màn hình đầu tiên.`;
  if (tab === 'shots' && query.value.trim()) text = 'Gõ ngày chụp, ví dụ 24/12.';
  $('h2', empty).textContent = title;
  $('p', empty).textContent = text;
}

function select(index) {
  selected = Math.max(0, Math.min(index, rows.length - 1));
  for (const node of items.querySelectorAll('[role=option]')) node.setAttribute('aria-selected', node.id === `row${selected}`);
  items.querySelector(`#row${selected}`)?.scrollIntoView({ block: 'nearest' });
  query.setAttribute('aria-activedescendant', rows.length ? `row${selected}` : '');
  drawActions();
}

function drawActions() {
  const row = rows[selected];
  if (!row) return void actions.replaceChildren(el('span', { className: 'spacer' }));
  const button = (name, label, keys, run, extra = 'ghost square') =>
    el('button', { className: `button ${extra}`, title: keys ? `${label} (${keys})` : label, 'aria-label': label, onclick: run }, icon(name), extra === 'primary' && label);
  actions.replaceChildren(...[
    button('paste', 'Dán', 'Enter', () => paste(false), 'primary'),
    button('copy', 'Copy', 'Ctrl+C', copy),
    tab === 'clips' && row.kind !== 'image' && button('pin', 'Ghim thành cụm hay dùng', 'Ctrl+P', pin),
    tab !== 'clips' && button('edit', tab === 'shots' ? 'Sửa tiếp ghi chú' : 'Sửa cụm', 'Ctrl+E', edit),
    tab === 'shots' && button('folder', 'Mở thư mục chứa ảnh', '', () => run(() => invoke('reveal_shot', { id: row.id }))),
    button('trash', 'Xoá', 'Delete', remove, 'danger square'),
  ].filter(Boolean));
}

function say(text, undo) {
  clearTimeout(toastTimer);
  $('span', toast).textContent = text;
  const button = $('button', toast);
  button.hidden = !undo;
  button.onclick = () => { toast.hidden = true; undo(); query.focus(); };
  toast.hidden = false;
  toastTimer = setTimeout(() => { toast.hidden = true; }, undo ? 7000 : 2500);
}
async function run(action) {
  try { return await action(); } catch (error) { say(String(error)); return undefined; }
}

const target = () => ({ kind: tab, id: rows[selected].id });
const paste = (plain) => rows[selected] && run(() => invoke('paste_item', { ...target(), plain }));
const copy = () => rows[selected] && run(async () => { await invoke('copy_item', { ...target(), plain: false }); say('Đã copy'); });

function remove() {
  if (!rows[selected]) return;
  const gone = target();
  run(async () => {
    await invoke('delete_item', gone);
    await load({ keep: true });
    if (gone.kind === 'shots') say('Ảnh đã vào Thùng rác');
    else say(gone.kind === 'clips' ? 'Đã xoá khỏi lịch sử' : 'Đã xoá cụm', () => run(async () => { await invoke('restore_item', gone); await load({ keep: true }); }));
  });
}

function edit() {
  const row = rows[selected];
  if (!row) return;
  if (tab === 'shots') run(() => invoke('edit_shot', { id: row.id }));
  else if (tab === 'snippets') openEditor(row);
}
const pin = () => rows[selected] && rows[selected].kind !== 'image' && run(async () => {
  const [title, content] = await invoke('clip_text', { id: rows[selected].id });
  openEditor({ title, content, group: '' });
});

// ---- Form cum ghim ----
async function openEditor(snippet = { title: '', content: '', group: '' }) {
  editing = snippet;
  await invoke('keep_board', { keep: true });
  $('h1', editor).textContent = snippet.id ? 'Sửa cụm' : 'Ghim cụm mới';
  $('#content').value = snippet.content;
  $('#title').value = snippet.title;
  $('#group').value = snippet.group;
  $('.error', editor).hidden = true;
  const groups = new Set((await invoke('list_snippets', { query: '' })).map((s) => s.group).filter(Boolean));
  $('#groups').replaceChildren(...[...groups].map((value) => el('option', { value })));
  $('#browse').hidden = true; editor.hidden = false; toast.hidden = true;
  (snippet.content ? $('#title') : $('#content')).focus();
}
async function closeEditor() {
  editing = null;
  await invoke('keep_board', { keep: false });
  editor.hidden = true; $('#browse').hidden = false;
  query.focus();
}
editor.addEventListener('submit', async (event) => {
  event.preventDefault();
  try {
    const id = await invoke('save_snippet', { id: editing.id ?? null, title: $('#title').value, group: $('#group').value, content: $('#content').value });
    query.value = '';
    tab = 'snippets';
    await closeEditor();
    await load();
    select(rows.findIndex((r) => r.id === id));
    say('Đã lưu cụm');
  } catch (error) {
    $('.error', editor).textContent = String(error);
    $('.error', editor).hidden = false;
    $('#content').focus();
  }
});
$('#back').onclick = closeEditor;
$('#cancel').onclick = closeEditor;
$('#add').onclick = () => openEditor();
$('#settings').onclick = () => run(async () => { await invoke('open_settings'); await invoke('hide_board'); });

function switchTab(next) {
  if (tab !== next) { tab = next; query.value = ''; }
  load(); query.focus();
}
for (const button of document.querySelectorAll('[role=tab]')) button.onclick = () => switchTab(button.dataset.tab);
query.addEventListener('input', () => load());
// Bam vao danh sach khong lay mat con tro khoi o tim.
$('#browse').addEventListener('mousedown', (event) => { if (event.target !== query) event.preventDefault(); });

document.addEventListener('keydown', (event) => {
  if (event.isComposing) return;
  if (!editor.hidden) {
    if (event.key === 'Escape') { event.preventDefault(); closeEditor(); }
    if (event.key === 'Enter' && event.ctrlKey) { event.preventDefault(); editor.requestSubmit(); }
    return;
  }
  const step = tab === 'shots' ? 2 : 1, tabs = ['clips', 'snippets', 'shots'];
  const atEnd = query.selectionStart === query.value.length && query.selectionEnd === query.value.length;
  const keys = {
    ArrowDown: () => select(selected + step),
    ArrowUp: () => select(selected - step),
    PageDown: () => select(selected + 8),
    PageUp: () => select(selected - 8),
    Enter: () => paste(event.shiftKey),
    Escape: () => (query.value ? (query.value = '', load()) : invoke('hide_board')),
    Tab: () => switchTab(tabs[(tabs.indexOf(tab) + (event.shiftKey ? 2 : 1)) % 3]),
    ...(atEnd && { Delete: remove }),
    ...(tab === 'shots' && !query.value && { ArrowRight: () => select(selected + 1), ArrowLeft: () => select(selected - 1) }),
  };
  const hasSelection = query.selectionStart !== query.selectionEnd;
  const withCtrl = { KeyP: pin, KeyE: edit, ...(!hasSelection && { KeyC: copy }) };
  let action = event.ctrlKey ? withCtrl[event.code] : keys[event.key];
  const digit = event.ctrlKey && /^(?:Digit|Numpad)([1-9])$/.exec(event.code);
  if (digit) action = () => { if (rows[digit[1] - 1]) { select(digit[1] - 1); paste(event.shiftKey); } };
  if (action) { event.preventDefault(); action(); }
});

listen('opened', () => {
  toast.hidden = true;
  if (!editor.hidden) return;
  query.value = '';
  tab = 'clips';
  load();
  query.focus();
});
listen('changed', ({ payload }) => { if (editor.hidden && (payload === tab || payload === 'all')) load({ keep: true }); });
load();
query.focus();
