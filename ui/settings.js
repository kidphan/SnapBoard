// Cua so cai dat. Doi gi luu ngay cai do, khong co nut Luu.
import { $, ago, el, fillIcons, invoke, keyLabels, listen } from './base.js';

let view, recording = null;
const state = $('#state'), blocked = $('#blocked');
fillIcons();

function draw() {
  const { settings, hotkey_errors: errors, sync, sync_dir: syncDir } = view;
  for (const button of document.querySelectorAll('[data-hotkey]')) {
    const name = button.dataset.hotkey, active = recording === name, labels = keyLabels(settings[name]);
    button.classList.toggle('recording', active);
    button.classList.toggle('bad', !active && !!errors[name]);
    button.replaceChildren(...(active ? ['Bấm tổ hợp phím…'] : labels.length ? labels.map((text) => el('kbd', { textContent: text })) : ['Chưa đặt']));
    button.title = active ? 'Esc để huỷ, Backspace để bỏ phím tắt' : 'Bấm để đổi';
  }
  const failed = Object.keys(errors);
  blocked.hidden = !failed.length;
  if (failed.length) {
    const printScreen = failed.some((name) => settings[name] === 'PrintScreen');
    const others = failed.filter((name) => settings[name] !== 'PrintScreen').map((name) => keyLabels(settings[name]).join(' + '));
    $('p', blocked).textContent = [
      printScreen && 'Windows đang dành phím PrtSc cho Snipping Tool. Bấm Mở cài đặt bàn phím, tắt mục “Use the Print screen key to open…”, rồi quay lại đây.',
      others.length && `${others.join(', ')} đang bị ứng dụng khác dùng.`,
      'Muốn dùng phím khác thì bấm vào ô phím ở trên.',
    ].filter(Boolean).join(' ');
    $('#windows-keys').hidden = !printScreen;
  }
  for (const box of document.querySelectorAll('[data-toggle]')) box.checked = settings[box.dataset.toggle];
  $('#image-dir').textContent = settings.image_dir;
  const limit = $('#limit'), value = String(settings.clip_limit);
  if (![...limit.options].some((o) => o.value === value)) limit.append(el('option', { textContent: value }));
  limit.value = value;
  if (document.activeElement !== $('#ignored')) $('#ignored').value = settings.ignored_apps.join(', ');
  for (const line of document.querySelectorAll('[data-sync]')) line.hidden = !settings.sync_enabled;
  $('#sync-dir').textContent = syncDir ?? 'Chưa tìm thấy Google Drive trên máy này';
  drawSync(sync);
}

function drawSync(sync) {
  const title = { ok: 'Đã đồng bộ', syncing: 'Đang đồng bộ…', error: 'Chưa đồng bộ được', off: 'Đang tắt' }[sync.state];
  $('#sync-state').textContent = title;
  $('#sync-note').textContent = sync.state === 'ok' ? `Lần cuối: ${ago(sync.at)}` : sync.message;
}

function say(text, bad = false) {
  state.textContent = text; state.classList.toggle('bad', bad);
  if (!bad) setTimeout(() => { if (state.textContent === text) state.textContent = ''; }, 2000);
}

async function save(patch) {
  try {
    view = await invoke('set_settings', { settings: { ...view.settings, ...patch } });
    say('Đã lưu');
  } catch (error) { say(String(error), true); }
  draw();
}
async function refresh() { view = await invoke('get_settings'); draw(); }

// ---- Ghi phim tat ----
async function record(name) {
  recording = name;
  await invoke('pause_hotkeys', { paused: !!name });
  if (name) draw(); else await refresh();
}
for (const button of document.querySelectorAll('[data-hotkey]')) button.onclick = () => record(recording === button.dataset.hotkey ? null : button.dataset.hotkey);

const ALONE = /^(PrintScreen|Pause|ScrollLock|Insert|F([1-9]|1\d|2[0-4]))$/;
async function onKey(event) {
  if (!recording) return;
  event.preventDefault(); event.stopPropagation();
  const name = recording, code = event.code;
  // Windows chi bao PrintScreen luc nha phim, cac phim khac lay luc bam xuong.
  if ((event.type === 'keyup') !== (code === 'PrintScreen')) return;
  if (code === 'Escape') return void record(null);
  if (/^(Control|Shift|Alt|Meta)/.test(code) || !code) return;
  const held = [event.ctrlKey && 'Ctrl', event.altKey && 'Alt', event.shiftKey && 'Shift', event.metaKey && 'Super'].filter(Boolean);
  let keys = [...held, code].join('+');
  if (code === 'Backspace' && !held.length) keys = '';
  else if (!ALONE.test(code) && !held.some((k) => k !== 'Shift')) return say('Cần kèm Ctrl, Alt hoặc Win', true);
  const twin = Object.keys(view.settings).find((k) => k.startsWith('hotkey_') && k !== name && keys && view.settings[k] === keys);
  if (twin) return say('Tổ hợp này đã dùng cho việc khác', true);
  recording = null;
  await save({ [name]: keys });
}
document.addEventListener('keydown', onKey, true);
document.addEventListener('keyup', onKey, true);
addEventListener('blur', () => { if (recording) record(null); });

// ---- Cac muc con lai ----
for (const box of document.querySelectorAll('[data-toggle]')) box.onchange = () => save({ [box.dataset.toggle]: box.checked });
$('#limit').onchange = (event) => save({ clip_limit: Number(event.target.value) });
$('#ignored').onchange = (event) => save({ ignored_apps: event.target.value.split(',').map((s) => s.trim()).filter(Boolean) });
const pick = (key, title) => async () => {
  const folder = await window.__TAURI__.dialog.open({ directory: true, title, defaultPath: view.settings[key] ?? undefined });
  if (folder) await save({ [key]: folder });
};
$('#pick-images').onclick = pick('image_dir', 'Chọn thư mục lưu ảnh');
$('#pick-sync').onclick = pick('sync_dir', 'Chọn thư mục trên Google Drive');
$('#sync-now').onclick = () => invoke('sync_now');
$('#windows-keys').onclick = () => invoke('open_keyboard_settings');
$('#retry').onclick = async () => { await invoke('pause_hotkeys', { paused: false }); await refresh(); };
$('#clear').onclick = () => $('#confirm').showModal();
$('#confirm').onclose = async () => {
  if ($('#confirm').returnValue !== 'yes') return;
  try { await invoke('clear_history'); say('Đã xoá lịch sử'); } catch (error) { say(String(error), true); }
};

listen('sync', ({ payload }) => { if (view) { view.sync = payload; drawSync(payload); } });
listen('changed', refresh);
addEventListener('focus', () => { if (!recording) refresh(); });
refresh();
