// Cau noi voi Rust va vai ham dung chung cho ca ba cua so.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
export { invoke, listen };
export const $ = (selector, root = document) => root.querySelector(selector);
export const picture = (path) => `http://snap.localhost${path}`;

/** Tao phan tu. Chu luon di qua textContent nen noi dung clipboard khong bao gio thanh HTML. */
export function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (key.startsWith('on')) node.addEventListener(key.slice(2), value);
    else if (key in node && key !== 'list') node[key] = value;
    else node.setAttribute(key, value);
  }
  node.append(...children.filter((c) => c !== null && c !== undefined && c !== false));
  return node;
}

const PATHS = {
  search: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14M20 20l-4-4',
  settings: 'M4 7h9M17 7h3M4 17h3M11 17h9M15 5v4M9 15v4',
  pin: 'M9 4h6l-1 6 3 3H7l3-3zM12 13v7',
  trash: 'M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13',
  copy: 'M9 9h11v11H9zM5 15H4V4h11v1',
  edit: 'M4 20l1-4L16 5l3 3L8 19zM14 7l3 3',
  folder: 'M3 6h6l2 2h10v11H3z',
  plus: 'M12 5v14M5 12h14',
  back: 'M15 6l-6 6 6 6',
  file: 'M6 3h8l4 4v14H6zM14 3v4h4',
  text: 'M5 6h14M5 11h14M5 16h9',
  paste: 'M8 5H5v16h14V5h-3M9 3h6v4H9z',
  close: 'M6 6l12 12M18 6L6 18',
  undo: 'M8 5L4 9l4 4M4 9h10a6 6 0 0 1 0 12h-3',
  redo: 'M16 5l4 4-4 4M20 9H10a6 6 0 0 0 0 12h3',
  select: 'M6 4l13 7-6 2-2 6z',
  arrow: 'M5 19L19 5M10 5h9v9',
  box: 'M4 6h16v12H4z',
  letter: 'M5 7V5h14v2M12 5v14M9 19h6',
  step: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M10.5 9.5L12.5 8v8',
  blur: 'M3 3h6v6H3zM15 3h6v6h-6zM9 9h6v6H9zM3 15h6v6H3zM15 15h6v6h-6z',
  check: 'M5 12l5 5L20 7',
};
export function icon(name) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('class', name === 'blur' ? 'icon solid' : 'icon');
  svg.setAttribute('aria-hidden', 'true');
  const path = document.createElementNS(svg.namespaceURI, 'path');
  path.setAttribute('d', PATHS[name]);
  svg.append(path);
  return svg;
}
/** Dien icon vao cac cho co data-icon trong HTML. */
export function fillIcons(root = document) {
  for (const spot of root.querySelectorAll('[data-icon]')) spot.prepend(icon(spot.dataset.icon));
}

const KEY_NAMES = { Backquote: '`', PrintScreen: 'PrtSc', Super: 'Win', Minus: '-', Equal: '=', Comma: ',', Period: '.', Slash: '/', Semicolon: ';', Quote: "'", BracketLeft: '[', BracketRight: ']', Backslash: '\\' };
/** "Ctrl+Backquote" -> ["Ctrl", "`"] */
export const keyLabels = (keys) => keys.split('+').filter(Boolean).map((k) => KEY_NAMES[k] ?? k.replace(/^(Key|Digit)/, ''));

export function ago(ms) {
  const minutes = Math.floor((Date.now() - ms) / 60000);
  if (minutes < 1) return 'vừa xong';
  if (minutes < 60) return `${minutes} phút trước`;
  const then = new Date(ms), today = new Date();
  const time = then.toLocaleTimeString('vi-VN', { hour: '2-digit', minute: '2-digit' });
  const days = Math.round((new Date(today).setHours(0, 0, 0, 0) - new Date(then).setHours(0, 0, 0, 0)) / 86400000);
  if (days === 0) return time;
  if (days === 1) return `Hôm qua ${time}`;
  return `${then.getDate()}/${then.getMonth() + 1}${then.getFullYear() === today.getFullYear() ? '' : `/${then.getFullYear()}`} ${time}`;
}

// Day la app, khong phai trang web: bo menu chuot phai va cac phim tat cua trinh duyet.
document.addEventListener('contextmenu', (event) => { if (!event.target.closest('input, textarea')) event.preventDefault(); });
document.addEventListener('keydown', (event) => {
  if (['F3', 'F5', 'F7'].includes(event.key) || (event.ctrlKey && ['KeyF', 'KeyG', 'KeyJ', 'KeyP', 'KeyR', 'KeyS', 'KeyU'].includes(event.code))) event.preventDefault();
}, true);
