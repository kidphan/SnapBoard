// Chay SnapBoard that voi du lieu thu va dieu khien qua cong go loi cua WebView2.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const PORT = 9343;
export const root = path.resolve(import.meta.dirname, '../..');
export const wait = (ms) => new Promise((done) => setTimeout(done, ms));
export async function until(check, what, timeout = 5000) {
  const start = performance.now();
  for (;;) {
    const value = await check();
    if (value) return { value, ms: Math.round(performance.now() - start) };
    if (performance.now() - start > timeout) throw new Error(`Qua ${timeout} ms ma chua: ${what}`);
    await wait(8);
  }
}

export async function start({ exe, work, settings = {} }) {
  const home = path.join(work, 'home'), drive = path.join(work, 'drive'), shots = path.join(work, 'anh_man_hinh');
  for (const dir of [home, drive, shots]) fs.mkdirSync(dir, { recursive: true });
  if (settings) fs.writeFileSync(path.join(home, 'cai_dat.json'), JSON.stringify({ image_dir: path.join(home, 'anh'), sync_dir: drive, autostart: false, updated_at: 1, hotkey_region: 'Ctrl+Alt+F9', ...settings }));
  const app = spawn(exe, [], { env: { ...process.env, SNAPBOARD_HOME: home, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` }, stdio: ['ignore', 'inherit', 'inherit'] });
  const pages = {};
  async function page(name) {
    if (pages[name]) return pages[name];
    const { value: info } = await until(async () => {
      try { return (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).find((p) => p.url.includes(`${name}.html`)); } catch { return null; }
    }, `mo cua so ${name}`, 15000);
    const socket = new WebSocket(info.webSocketDebuggerUrl), waiting = new Map(), errors = [];
    await new Promise((done) => { socket.onopen = done; });
    let id = 0;
    socket.onmessage = ({ data }) => {
      const m = JSON.parse(data);
      if (m.id) waiting.get(m.id)?.(m);
      else if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text);
      else if (m.method === 'Log.entryAdded' && m.params.entry.level === 'error') errors.push(`${m.params.entry.text} ${m.params.entry.url ?? ''}`);
      else if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push(m.params.args.map((a) => a.value ?? a.description).join(' '));
    };
    const send = (method, params = {}) => new Promise((done) => { const n = ++id; waiting.set(n, done); socket.send(JSON.stringify({ id: n, method, params })); });
    await send('Runtime.enable'); await send('Log.enable');
    const run = async (code) => {
      const { result } = await send('Runtime.evaluate', { expression: `(async()=>{${code}\n})()`, awaitPromise: true, returnByValue: true, userGesture: true });
      if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description ?? result.exceptionDetails.exception?.value ?? result.exceptionDetails.text);
      return result.result.value;
    };
    await until(() => run("return !!window.__TAURI__ && document.readyState === 'complete'"), `nap xong ${name}`, 10000);
    const mouse = (type, x, y, extra = {}) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1, ...extra });
    pages[name] = {
      send, run, errors,
      invoke: (command, args = {}) => run(`return await window.__TAURI__.core.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)})`),
      visible: () => run('return await window.__TAURI__.window.getCurrentWindow().isVisible()'),
      shot: async (file) => { const { result } = await send('Page.captureScreenshot', { format: 'png' }); fs.writeFileSync(path.join(shots, `${file}.png`), Buffer.from(result.data, 'base64')); },
      drag: async (x1, y1, x2, y2) => { await mouse('mousePressed', x1, y1); await mouse('mouseMoved', (x1 + x2) / 2, (y1 + y2) / 2); await mouse('mouseMoved', x2, y2); await mouse('mouseReleased', x2, y2); },
      click: async (x, y) => { await mouse('mousePressed', x, y); await mouse('mouseReleased', x, y); },
      type: (text) => send('Input.insertText', { text }),
      key: async (key, code, modifiers = 0, vk = 0) => { for (const type of ['rawKeyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, key, code, modifiers, windowsVirtualKeyCode: vk }); },
      size: (width, height, scale = 1.5) => send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: scale, mobile: false }),
    };
    return pages[name];
  }
  return { home, drive, shots, page, pages, stop: () => app.kill() };
}

/** Cua so mau, xem cua_so_mau.ps1. */
export async function host(work) {
  const child = spawn('powershell.exe', ['-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', path.join(import.meta.dirname, 'cua_so_mau.ps1'), '-Dir', work], { stdio: ['ignore', 'inherit', 'inherit'] });
  const gone = new Promise((done) => child.on('exit', done));
  const reply = path.join(work, 'tra_loi.txt');
  const say = async (line) => {
    fs.rmSync(reply, { force: true });
    fs.writeFileSync(path.join(work, 'lenh.tmp'), line); fs.renameSync(path.join(work, 'lenh.tmp'), path.join(work, 'lenh.txt'));
    await until(() => fs.existsSync(reply), `tra loi "${line}"`, 8000);
    return fs.readFileSync(reply, 'utf8');
  };
  return { say, stop: async () => { try { await say('thoat'); } catch { child.kill(); } await gone; } };
}

export function report() {
  const failed = [];
  return {
    check: (name, ok, detail = '') => { console.log(`${ok ? 'DAT ' : 'HONG'} ${name}${detail === '' ? '' : ` (${detail})`}`); if (!ok) failed.push(name); },
    done: () => { console.log(failed.length ? `\n${failed.length} muc HONG` : '\nTat ca deu dat'); process.exitCode = failed.length ? 1 : 0; },
  };
}
