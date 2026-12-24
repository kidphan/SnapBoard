"""Do RAM va toc do cua app that. Dung: python scripts/kiem/do_bo_nho.py <exe> <thu muc tam>
Cot 1: RAM rieng nhu cot Memory cua Task Manager. Cot 2: bo nho rieng da xin Windows."""
import threading
from may import *


class Peak:
    """Lay mau lien tuc, vi dinh chi ton tai vai chuc mili giay."""
    def __init__(self, app):
        self.app, self.top, self.stop = app, (0, 0), False
        self.thread = threading.Thread(target=self.watch); self.thread.start()
    def watch(self):
        while not self.stop:
            now = self.app.memory()
            self.top = max(self.top[0], now[0]), max(self.top[1], now[1])
            time.sleep(0.003)
    def done(self):
        self.stop = True; self.thread.join(); return self.top


def line(name, value, extra=""):
    print(f"{name:<44}{value[0]:>7.1f} MB{value[1]:>9.1f} MB   {extra}", flush=True)


def timed(app, combo, title):
    start = time.perf_counter(); app.guard()
    codes = [VK[k] for k in combo.split("+")]
    make = lambda c, up: _Input(1, _Any(key=_Key(c, user.MapVirtualKeyW(c, 0), up, 0, 0)))
    _send([make(c, 0) for c in codes] + [make(c, 2) for c in reversed(codes)])
    app.wait_window(title)
    return f"{(time.perf_counter() - start) * 1000:.0f} ms tu luc bam phim"


def capture_round(app, form, name):
    form.say("len_truoc")
    peak = Peak(app); took = timed(app, "Ctrl+Alt+F10", CAPTURE); app.wait_window(BAR)
    until(lambda: app.newest_shot() and app.newest_shot()["id"] not in app.seen, "luu"); time.sleep(0.8)
    line(f"{name}: chup va tu luu, dinh", peak.done(), took); app.seen.add(app.newest_shot()["id"])
    line(f"{name}: dang mo de ghi chu", app.memory())
    peak = Peak(app)
    app.keys("A"); app.drag(400, 300, 2600, 1700, 40)
    app.keys("B"); app.drag(1200, 900, 2400, 1300, 40)
    app.keys("N"); app.click(3000, 400)
    wait_marks(app, 3, "luu ghi chu"); time.sleep(0.5)
    line(f"{name}: ve 3 net va tu luu, dinh", peak.done())
    peak = Peak(app); start = time.perf_counter(); app.keys("Enter"); app.wait_gone(CAPTURE, 10)
    took = f"{(time.perf_counter() - start) * 1000:.0f} ms"
    time.sleep(0.5); line(f"{name}: copy ca anh, dinh", peak.done(), took)
    line(f"{name}: dong xong 1 giay", (time.sleep(0.5), app.memory())[1])


from may import _Any, _Input, _Key, _send
app, form = setup({})
try:
    app.seen = set()
    line("Nam yen o khay", app.memory())
    capture_round(app, form, "Man 4K thuong")
    form.say("nen_nhieu", 20)
    capture_round(app, form, "Man 4K day nhieu")
    form.say("len_truoc"); peak = Peak(app); took = timed(app, "Ctrl+Alt+F11", BOARD); app.keys("Tab"); app.keys("Tab"); time.sleep(0.8)
    line("Mo bang, xem tab Anh chup, dinh", peak.done(), took)
    app.press(BOARD, 2); app.wait_window(SETTINGS); time.sleep(0.4); line("Mo Cai dat", app.memory())
    app.keys("Alt+F4"); app.wait_gone(SETTINGS); time.sleep(2.5)
    line("Nam yen tro lai", app.memory())
    for lot in (1, 2):
        for _ in range(25):
            form.say("len_truoc"); app.keys("Ctrl+Alt+F9"); app.wait_window(CAPTURE)
            until(lambda: user.GetForegroundWindow() == app.window(CAPTURE), "lop chup nhan ban phim")
            app.keys("Esc"); app.wait_gone(CAPTURE)
        time.sleep(0.6); line(f"Sau them {25 * lot} lan mo lop chup", app.memory(), "hai lan do phai gan bang nhau")
finally:
    app.stop(); form.stop()
