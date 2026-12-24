"""Chay SnapBoard that voi du lieu thu, dieu khien bang chuot va phim that, chup lai man hinh.

Chi gui phim/chuot khi cua so dang dung truoc la cua SnapBoard thu hoac cua so mau, de khong dung vao app khac.
"""
import ctypes, json, os, sqlite3, struct, subprocess, sys, time, zlib
from ctypes import wintypes as W
from pathlib import Path

sys.stdout.reconfigure(encoding="utf-8")
user, gdi, kernel = (ctypes.WinDLL(n, use_last_error=True) for n in ("user32", "gdi32", "kernel32"))
psapi = ctypes.WinDLL("psapi")
user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
P = ctypes.c_void_p
for name, result, args in [
    ("GetForegroundWindow", P, []), ("FindWindowW", P, [W.LPCWSTR] * 2), ("GetDlgItem", P, [P, ctypes.c_int]),
    ("GetWindowDC", P, [P]), ("GetDC", P, [P]), ("ReleaseDC", ctypes.c_int, [P, P]), ("IsWindowVisible", W.BOOL, [P]),
    ("IsWindowEnabled", W.BOOL, [P]),
    ("GetWindowRect", W.BOOL, [P, P]), ("GetWindowThreadProcessId", W.DWORD, [P, P]), ("PostMessageW", W.BOOL, [P, W.UINT, P, P]),
    ("GetWindowTextW", ctypes.c_int, [P, W.LPWSTR, ctypes.c_int]), ("SetWindowPos", W.BOOL, [P, P] + [ctypes.c_int] * 4 + [W.UINT]),
    ("SendMessageTimeoutW", P, [P, W.UINT, P, P, W.UINT, W.UINT, P]),
]:
    f = getattr(user, name); f.restype, f.argtypes = result, args
for name, result, args in [
    ("CreateCompatibleDC", P, [P]), ("CreateCompatibleBitmap", P, [P, ctypes.c_int, ctypes.c_int]), ("SelectObject", P, [P, P]),
    ("BitBlt", W.BOOL, [P] + [ctypes.c_int] * 4 + [P, ctypes.c_int, ctypes.c_int, W.DWORD]),
    ("GetDIBits", ctypes.c_int, [P, P, W.UINT, W.UINT, P, P, W.UINT]), ("DeleteObject", W.BOOL, [P]), ("DeleteDC", W.BOOL, [P]),
]:
    f = getattr(gdi, name); f.restype, f.argtypes = result, args
kernel.OpenProcess.restype, kernel.OpenProcess.argtypes = P, [W.DWORD, W.BOOL, W.DWORD]
psapi.GetProcessMemoryInfo.argtypes = [P, P, W.DWORD]

HERE = Path(__file__).resolve().parent
VK = dict(Ctrl=0x11, Shift=0x10, Alt=0x12, Enter=0x0D, Esc=0x1B, Tab=0x09, Delete=0x2E, Backspace=0x08, PrintScreen=0x2C,
          Up=0x26, Down=0x28, Left=0x25, Right=0x27, PgUp=0x21, PgDn=0x22, End=0x23, Home=0x24, F4=0x73, F9=0x78, F10=0x79, F11=0x7A, F12=0x7B)
EXTENDED = {0x2E, 0x26, 0x28, 0x25, 0x27, 0x21, 0x22, 0x23, 0x24, 0x2C}


def until(check, what, timeout=5.0):
    start = time.perf_counter()
    while True:
        value = check()
        if value:
            return value, round((time.perf_counter() - start) * 1000)
        if time.perf_counter() - start > timeout:
            raise AssertionError(f"Qua {timeout} s ma chua: {what}")
        time.sleep(0.005)


class _Key(ctypes.Structure):
    _fields_ = [("vk", W.WORD), ("scan", W.WORD), ("flags", W.DWORD), ("time", W.DWORD), ("extra", ctypes.c_size_t)]
class _Mouse(ctypes.Structure):
    _fields_ = [("dx", W.LONG), ("dy", W.LONG), ("data", W.DWORD), ("flags", W.DWORD), ("time", W.DWORD), ("extra", ctypes.c_size_t)]
class _Any(ctypes.Union):
    _fields_ = [("key", _Key), ("mouse", _Mouse)]
class _Input(ctypes.Structure):
    _fields_ = [("type", W.DWORD), ("u", _Any)]


def _send(items):
    array = (_Input * len(items))(*items)
    if user.SendInput(len(items), array, ctypes.sizeof(_Input)) != len(items):
        raise AssertionError("Windows khong nhan phim/chuot gia lap")


def pid_of(window):
    pid = W.DWORD()
    user.GetWindowThreadProcessId(window, ctypes.byref(pid))
    return pid.value


def rect(window):
    r = W.RECT()
    user.GetWindowRect(window, ctypes.byref(r))
    return r.left, r.top, r.right - r.left, r.bottom - r.top


def windows(pid):
    found = []
    @ctypes.WINFUNCTYPE(W.BOOL, P, P)
    def each(window, _):
        if pid_of(window) == pid and user.IsWindowVisible(window):
            text = ctypes.create_unicode_buffer(200)
            user.GetWindowTextW(window, text, 200)
            found.append((text.value, window))
        return True
    user.EnumWindows(each, None)
    return found


def shot(area, path):
    x, y, w, h = area
    screen = user.GetDC(None); memory = gdi.CreateCompatibleDC(screen); bitmap = gdi.CreateCompatibleBitmap(screen, w, h)
    old = gdi.SelectObject(memory, bitmap)
    gdi.BitBlt(memory, 0, 0, w, h, screen, x, y, 0x00CC0020)
    gdi.SelectObject(memory, old)
    head = ctypes.create_string_buffer(struct.pack("<IiiHHIIiiII", 40, w, -h, 1, 32, 0, 0, 0, 0, 0, 0))
    data = ctypes.create_string_buffer(w * h * 4)
    gdi.GetDIBits(memory, bitmap, 0, h, data, head, 0)
    gdi.DeleteObject(bitmap); gdi.DeleteDC(memory); user.ReleaseDC(None, screen)
    raw = data.raw
    if path:
        rgb = bytearray(w * h * 3)
        rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
        rows = b"".join(b"\0" + rgb[i:i + w * 3] for i in range(0, len(rgb), w * 3))
        chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
        Path(path).write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
                               + chunk(b"IDAT", zlib.compress(rows, 1)) + chunk(b"IEND", b""))
    return raw


class Counters(ctypes.Structure):
    _fields_ = [("cb", W.DWORD), ("faults", W.DWORD)] + [(n, ctypes.c_size_t) for n in (
        "peak_ws", "ws", "a", "b", "c", "d", "pagefile", "peak_pagefile", "private", "private_ws")] + [("shared", ctypes.c_uint64)]


def memory(pid):
    """(RAM rieng nhu cot Memory cua Task Manager, bo nho rieng da cap, dinh da cap), MB."""
    process = kernel.OpenProcess(0x1000 | 0x0010, False, pid)
    c = Counters(); c.cb = ctypes.sizeof(c)
    ok = psapi.GetProcessMemoryInfo(process, ctypes.byref(c), c.cb)
    kernel.CloseHandle(P(process))
    if not ok:
        raise AssertionError("khong doc duoc bo nho")
    return tuple(round(v / 1048576, 1) for v in (c.private_ws, c.private, c.peak_pagefile))


class App:
    def __init__(self, exe, work, settings=None, args=("--nen",)):
        self.exe, self.work, self.args = str(exe), Path(work), list(args)
        self.home, self.drive, self.shots = (self.work / n for n in ("home", "drive", "anh_man_hinh"))
        for folder in (self.home, self.drive, self.shots):
            folder.mkdir(parents=True, exist_ok=True)
        if settings is not None:
            base = dict(image_dir=str(self.home / "anh"), sync_dir=str(self.drive), autostart=False, updated_at=1,
                        hotkey_region="Ctrl+Alt+F9", hotkey_screen="Ctrl+Alt+F10", hotkey_board="Ctrl+Alt+F11")
            (self.home / "cai_dat.json").write_text(json.dumps(base | settings), encoding="utf-8")
        self.log = open(self.work / "app.log", "a", encoding="utf-8")
        self.friends = set()
        self.start()

    def start(self):
        env = os.environ | {"SNAPBOARD_HOME": str(self.home)}
        self.process = subprocess.Popen([self.exe, *self.args], env=env, stdout=self.log, stderr=self.log)
        self.pid = self.process.pid
        self.friends.add(self.pid)
        until(lambda: (self.home / "kho.db").exists(), "app khoi dong", 8)
        time.sleep(0.4)

    def stop(self):
        self.process.kill(); self.process.wait()

    # ---- Cua so ----
    def window(self, title):
        if self.process.poll() is not None:
            raise AssertionError(f"app da thoat, ma {self.process.returncode}")
        return next((w for t, w in windows(self.pid) if t == title), None)

    def wait_window(self, title, timeout=5):
        return until(lambda: self.window(title), f"hien cua so {title}", timeout)

    def wait_gone(self, title, timeout=5):
        return until(lambda: not self.window(title), f"dong cua so {title}", timeout)

    def control(self, title, number):
        child = user.GetDlgItem(self.window(title), number)
        return child if child and user.IsWindowVisible(child) else None

    def press(self, title, number):
        child = self.control(title, number)
        assert child, f"khong thay nut {number} o {title}"
        left, top, width, height = rect(self.window(title))
        for _ in range(30):
            x, y, w, h = rect(child)
            if top + 60 <= y and y + h <= top + height - 12 or title != SETTINGS:
                break
            self.wheel(left + width // 2, top + height // 2, 1 if y < top + 60 else -1)
        assert top <= y + h // 2 < top + height, f"khong cuon toi duoc nut {number}"
        self.click(x + w // 2, y + h // 2)
        time.sleep(0.12)

    def text(self, title, number):
        child, text = user.GetDlgItem(self.window(title), number), ctypes.create_unicode_buffer(9000)
        done = ctypes.c_size_t()
        user.SendMessageTimeoutW(child, 0x0D, 9000, ctypes.cast(text, P), 2, 1000, ctypes.byref(done))
        return text.value

    def shot(self, title, name, pad=0):
        x, y, w, h = rect(self.window(title))
        shot((x - pad, y - pad, w + pad * 2, h + pad * 2), self.shots / f"{name}.png")

    # ---- Chuot va phim ----
    def guard(self):
        front = pid_of(user.GetForegroundWindow())
        assert front in self.friends, f"cua so dung truoc la cua tien trinh {front}, dung lai cho an toan"

    def keys(self, combo, guard=True):
        if guard:
            self.guard()
        codes = [VK.get(k) or ord(k.upper()) for k in combo.split("+")]
        flag = lambda c: 1 if c in EXTENDED else 0
        make = lambda c, up: _Input(1, _Any(key=_Key(c, user.MapVirtualKeyW(c, 0), flag(c) | up, 0, 0)))
        _send([make(c, 0) for c in codes] + [make(c, 2) for c in reversed(codes)])
        time.sleep(0.04)

    def type(self, text):
        self.guard()
        for unit in struct.unpack(f"<{len(text.encode('utf-16-le')) // 2}H", text.encode("utf-16-le")):
            _send([_Input(1, _Any(key=_Key(0, unit, 4 | up, 0, 0))) for up in (0, 2)])
        time.sleep(0.08)

    def mouse(self, x, y, flags=0, data=0):
        w, h = user.GetSystemMetrics(0), user.GetSystemMetrics(1)
        _send([_Input(0, _Any(mouse=_Mouse((x * 65536 + 32768) // w, (y * 65536 + 32768) // h, data & 0xFFFFFFFF, 0x8001 | flags, 0, 0)))])

    def click(self, x, y, times=1):
        self.guard()
        self.mouse(x, y); time.sleep(0.02)
        for _ in range(times):
            self.mouse(x, y, 2); self.mouse(x, y, 4)
        time.sleep(0.05)

    def drag(self, x1, y1, x2, y2, steps=12, before_release=None):
        self.guard()
        self.mouse(x1, y1); time.sleep(0.02); self.mouse(x1, y1, 2)
        for i in range(1, steps + 1):
            self.mouse(x1 + (x2 - x1) * i // steps, y1 + (y2 - y1) * i // steps); time.sleep(0.008)
        if before_release:
            time.sleep(0.08); before_release()
        self.mouse(x2, y2, 4); time.sleep(0.05)

    def wheel(self, x, y, notches):
        self.guard(); self.mouse(x, y); self.mouse(x, y, 0x0800, notches * 120); time.sleep(0.12)

    # ---- Du lieu ----
    def rows(self, sql, *args):
        db = sqlite3.connect(f"file:{(self.home / 'kho.db').as_posix()}?mode=ro", uri=True)
        db.row_factory = sqlite3.Row
        try:
            return [dict(r) for r in db.execute(sql, args)]
        finally:
            db.close()

    def newest_shot(self):
        found = self.rows("SELECT * FROM shots WHERE deleted_at IS NULL ORDER BY created_at DESC LIMIT 1")
        return found[0] if found else None

    def marks(self):
        return json.loads(self.newest_shot()["marks"])

    def settings(self):
        return json.loads((self.home / "cai_dat.json").read_text(encoding="utf-8"))

    def memory(self):
        return memory(self.pid)


class Host:
    """Cua so mau phu kin man hinh, xem cua_so_mau.ps1."""

    def __init__(self, work):
        self.work = Path(work); self.work.mkdir(parents=True, exist_ok=True)
        for name in ("lenh.txt", "tra_loi.txt"):
            (self.work / name).unlink(missing_ok=True)
        script = ["powershell.exe", "-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File", str(HERE / "cua_so_mau.ps1"), "-Dir", str(self.work)]
        self.process = subprocess.Popen(script)
        self.pid = self.process.pid
        self.say("dang_truoc", 15)

    def say(self, line, timeout=8):
        reply, order = self.work / "tra_loi.txt", self.work / "lenh.tmp"
        reply.unlink(missing_ok=True)
        order.write_bytes(line.encode("utf-8")); order.replace(self.work / "lenh.txt")
        until(reply.exists, f"tra loi {line!r}", timeout)
        for _ in range(50):
            try:
                return reply.read_text(encoding="utf-8")
            except PermissionError:
                time.sleep(0.01)
        raise AssertionError("khong doc duoc tra loi")

    def stop(self):
        try:
            self.say("thoat")
        except AssertionError:
            self.process.kill()
        self.process.wait()


class Report:
    def __init__(self):
        self.failed, self.count = [], 0

    def check(self, name, ok, detail=""):
        self.count += 1
        print(("DAT  " if ok else "HONG ") + name + (f" ({detail})" if detail != "" else ""), flush=True)
        if not ok:
            self.failed.append(name)

    def done(self):
        print(f"\n{self.count - len(self.failed)}/{self.count} muc dat")
        sys.exit(1 if self.failed else 0)


CAPTURE, BAR, BOARD, SETTINGS = "SnapBoard - Chụp", "Công cụ ghi chú", "SnapBoard", "Cài đặt SnapBoard"


def setup(settings):
    """Dung cua so mau va app thu tu dong lenh `<exe> <thu muc tam>`; thu muc tam bi xoa trang truoc."""
    import shutil
    exe, work = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve() / Path(sys.argv[0]).stem
    shutil.rmtree(work, ignore_errors=True)
    form = Host(work)
    try:
        app = App(exe, work, settings, args=("--nen",) if settings is not None else ())
    except BaseException:
        form.stop()
        raise
    app.friends.add(form.pid)
    return app, form


def run(app, form, report, *parts):
    """Chay lan luot; hong thi chup lai man hinh va van don sach."""
    try:
        for part in parts:
            part(app, form, report.check)
    except Exception as error:
        import traceback
        traceback.print_exc()
        report.check(f"{type(error).__name__}: {error}", False)
        shot((0, 0, user.GetSystemMetrics(0), user.GetSystemMetrics(1)), app.shots / "loi.png")
    finally:
        app.stop()
        form.stop()
    log = (app.work / "app.log").read_text(encoding="utf-8").strip()
    report.check("app khong ghi loi nao", not log, log[:400])
    report.done()


def begin_capture(app, form, keys="Ctrl+Alt+F9"):
    form.say("len_truoc")
    app.keys(keys)
    _, ms = app.wait_window(CAPTURE)
    time.sleep(0.12)
    return ms


def open_board(app, form):
    form.say("len_truoc")
    app.keys("Ctrl+Alt+F11")
    _, ms = app.wait_window(BOARD)
    time.sleep(0.15)
    return ms


def wait_marks(app, count, what):
    return until(lambda: len(app.marks()) == count, what)
