"""Cac phan con lai: cai dat lan dau, keo lai vung, doi/sua/xoa ghi chu, form cum ghim, hoan tac, du lieu dai, khay, mo lai app.
Dung: python scripts/kiem/man_phu.py <exe> <thu muc tam>"""
from may import *


def lan_dau(app, form, check):
    app.wait_window(SETTINGS)
    app.shot(SETTINGS, "1_cai_dat_lan_dau")
    check("lan dau mo Cai dat va bao phim PrtSc", app.control(SETTINGS, 6) is not None)
    for number, keys in ((1, "Ctrl+Alt+F9"), (2, "Ctrl+Alt+F10"), (3, "Ctrl+Alt+F11")):
        app.press(SETTINGS, number); app.keys(keys); time.sleep(0.1)
    until(lambda: app.settings()["hotkey_board"] == "Ctrl+Alt+F11", "luu phim moi")
    s = app.settings()
    check("doi ca ba phim tat", (s["hotkey_region"], s["hotkey_screen"]) == ("Ctrl+Alt+F9", "Ctrl+Alt+F10"))
    check("het canh bao khi phim dung duoc", app.control(SETTINGS, 6) is None)
    app.press(SETTINGS, 1); app.keys("K"); time.sleep(0.1); app.shot(SETTINGS, "2_phim_don_bi_tu_choi")
    app.keys("Ctrl+Alt+F11"); time.sleep(0.1); app.keys("Esc")
    check("phim don va phim trung bi tu choi", app.settings()["hotkey_region"] == "Ctrl+Alt+F9")
    # Doi thu muc dong bo qua hop chon thu muc that cua Windows
    pick_folder(app, 14, app.drive)
    until(lambda: app.settings()["sync_dir"] == str(app.drive), "luu thu muc dong bo")
    check("chon thu muc dong bo bang hop thoai Windows", True)
    until(lambda: (app.drive / "SnapBoard/thiet_bi").exists(), "dong bo lan dau", 9); time.sleep(0.2)
    app.shot(SETTINGS, "3_da_dong_bo")
    user.SetWindowPos(P(app.window(SETTINGS)), None, 100, 60, 200, 900, 0x14); time.sleep(0.15)
    width = rect(app.window(SETTINGS))[2]
    app.shot(SETTINGS, "4_cai_dat_hep")
    inside = all(rect(app.control(SETTINGS, n))[0] + rect(app.control(SETTINGS, n))[2] < 100 + width for n in (1, 2, 3, 7, 8, 9, 11, 12, 13, 14))
    check("Cai dat hep khong tran ngang", inside and width >= 630, f"rong {width}")


def pick_folder(app, button, folder):
    app.press(SETTINGS, button)
    script = f"(Get-CimInstance Win32_Process -Filter 'ParentProcessId={app.pid}').ProcessId"
    child = int(until(lambda: subprocess.run(["powershell", "-NoProfile", "-c", script], capture_output=True, text=True).stdout.strip(), "tien trinh chon thu muc")[0])
    app.friends.add(child)
    until(lambda: windows(child) and pid_of(user.GetForegroundWindow()) == child, "hop chon thu muc", 8); time.sleep(0.5)
    app.type(str(folder)); app.keys("Enter")
    def closed():
        if windows(child):
            app.keys("Enter"); time.sleep(0.4)
        return not windows(child)
    until(closed, "dong hop chon thu muc", 6)


def ghi_chu(app, form, check):
    begin_capture(app, form)
    app.drag(300, 300, 900, 700); until(app.newest_shot, "luu vung dau"); app.wait_window(BAR)
    app.keys("N"); app.click(500, 500); app.drag(300, 300, 200, 160)
    until(lambda: app.newest_shot()["width"] == 700, "luu sau khi keo goc")
    shot_ = app.newest_shot()
    check("keo goc doi vung chup", (shot_["width"], shot_["height"]) == (700, 540), f"{shot_['width']}x{shot_['height']}")
    app.keys("T"); app.click(420, 260); app.type("Dòng một"); app.keys("Enter"); app.type("dòng hai"); app.keys("Esc")
    wait_marks(app, 2, "luu chu hai dong")
    check("Enter xuong dong trong o chu", app.marks()[1]["text"].splitlines() == ["Dòng một", "dòng hai"], repr(app.marks()[1]["text"]))
    app.keys("V"); old = app.marks()[1]; app.drag(470, 285, 550, 600)
    until(lambda: abs(app.marks()[1]["y"] - old["y"] - 315) < 3, "doi chu xuong")
    check("keo doi chu dung khoang cach", abs(app.marks()[1]["x"] - old["x"] - 80) < 3)
    app.click(550, 600, times=2); time.sleep(0.1); app.type(" thêm"); app.shot(CAPTURE, "5_sua_lai_chu"); app.keys("Ctrl+Enter")
    until(lambda: app.marks()[1]["text"].endswith("thêm"), "sua lai chu")
    check("bam dup de sua chu, Ctrl+Enter xong", True)
    app.click(500, 500); app.press(BAR, 21)
    until(lambda: app.marks()[0]["color"] == "#fbbf24", "doi mau so buoc")
    check("doi mau net dang chon", True)
    app.press(BAR, 32); until(lambda: app.marks()[0]["size"] == 3, "doi co net")
    app.keys("Delete"); wait_marks(app, 1, "Delete xoa net")
    app.press(BAR, 40); wait_marks(app, 2, "nut Hoan tac")
    check("Delete roi nut Hoan tac", True)
    app.press(BAR, 42); app.wait_gone(CAPTURE)
    count = len(app.rows("SELECT id FROM shots"))
    begin_capture(app, form); app.keys("Esc"); app.wait_gone(CAPTURE)
    begin_capture(app, form); app.mouse(700, 700, 8); app.mouse(700, 700, 16); app.wait_gone(CAPTURE)
    check("Esc hay chuot phai khi chua chon vung thi khong luu", len(app.rows("SELECT id FROM shots")) == count)
    begin_capture(app, form); app.drag(400, 200, 1000, 500); app.keys("Esc"); app.wait_gone(CAPTURE)
    quick = app.newest_shot()
    check("dong ngay sau khi khoanh thi anh van luu", (quick["width"], quick["height"]) == (600, 300) and (app.home / "anh" / quick["file"]).exists())
    until((app.drive / "SnapBoard/anh" / quick["file"]).exists, "anh dong nhanh len Drive", 9)
    check("anh dong nhanh van len Drive", True)
    begin_capture(app, form, "Ctrl+Alt+F10"); app.wait_window(BAR)
    until(lambda: app.newest_shot()["width"] == user.GetSystemMetrics(0), "luu ca man hinh")
    check("chup ca man hinh dung diem anh", app.newest_shot()["height"] == user.GetSystemMetrics(1))
    app.shot(CAPTURE, "6_ca_man_hinh"); app.keys("Esc"); app.wait_gone(CAPTURE)
    files = [r["file"] for r in app.rows("SELECT file FROM shots WHERE deleted_at IS NULL")]
    remote = app.drive / "SnapBoard/anh"
    same = lambda f: (remote / f).exists() and (remote / f).read_bytes() == (app.home / "anh" / f).read_bytes()
    until(lambda: all(same(f) for f in files), "moi anh tren Drive giong het tren may", 9)
    check("moi anh tren Drive giong het tren may", len(files) == 3, f"{len(files)} anh")


def bang(app, form, check):
    db = sqlite3.connect(app.home / "kho.db"); now = int(time.time() * 1000)
    texts = ["x" * 4000, "Công ty TNHH Một Thành Viên Thương Mại Dịch Vụ Quảng Cáo In Ấn Nguyễn Thị Phương Thảo", "<img src=x onerror=alert(1)> & Co",
             "1.284.500.000 ₫", "https://img.example.com/bao-gia/2026/12/bat-hiflex-3x2m.html", "Dòng 1\r\nDòng 2\r\nDòng 3"] + [f"Mục số {i}" for i in range(60)]
    for i, text in enumerate(texts):
        db.execute("INSERT INTO clips VALUES(?,'text',?,NULL,NULL,NULL,0,0,?,?,?,?,NULL)", (f"thu{i}", text, f"thu{i}", "powershell.exe" * (i % 2), text.lower(), now - i * 1000))
    db.commit(); db.close()
    open_board(app, form); app.shot(BOARD, "7_du_lieu_dai", 12)
    x, y, w, h = rect(app.window(BOARD)); app.wheel(x + w // 2, y + h // 2, -10); app.shot(BOARD, "8_cuon", 12)
    for _ in range(4):
        app.keys("PgDn")
    app.keys("Up"); app.shot(BOARD, "9_phim_xuong", 12)
    app.type("khongcogi"); time.sleep(0.1); app.shot(BOARD, "10_khong_thay", 12)
    app.keys("Esc"); check("Esc lan dau chi xoa o tim", app.window(BOARD) and app.text(BOARD, 1) == "")
    alive = lambda: len(app.rows("SELECT id FROM clips WHERE deleted_at IS NULL")); total = alive()
    app.keys("Delete"); until(lambda: alive() == total - 1, "Delete xoa mot muc"); app.shot(BOARD, "11_hoan_tac", 12)
    app.press(BOARD, 16); until(lambda: alive() == total, "Hoan tac")
    check("Delete roi Hoan tac trong bang", True)
    app.keys("Ctrl+P"); time.sleep(0.1); app.shot(BOARD, "12_ghim_cum", 12)
    form.say("len_truoc"); time.sleep(0.2)
    check("dang dien form thi bang khong tu dong", app.window(BOARD) is not None)
    app.keys("Ctrl+Alt+F11"); time.sleep(0.2); app.keys("Ctrl+Alt+F11"); app.wait_gone(BOARD)
    app.keys("Ctrl+Alt+F11"); app.wait_window(BOARD); time.sleep(0.2)
    check("an roi mo lai thi form con nguyen", len(app.text(BOARD, 30)) > 0 and app.control(BOARD, 22) is not None)
    x, y, w, h = rect(app.control(BOARD, 32)); app.click(x + 20, y + h // 2); app.type("Mẫu trả lời"); app.press(BOARD, 22)
    until(lambda: app.rows("SELECT id FROM snippets WHERE group_name='Mẫu trả lời'"), "ghim tu clipboard")
    check("ghim tu clipboard thanh cum", True)
    app.press(BOARD, 6); app.press(BOARD, 22); app.shot(BOARD, "13_noi_dung_trong", 12)
    check("noi dung trong thi bao loi, khong luu", app.control(BOARD, 22) is not None and len(app.rows("SELECT id FROM snippets")) == 1)
    app.type("Cụm thứ hai"); app.press(BOARD, 23); time.sleep(0.3)
    shot((x - 60, y - 200, 720, 500), app.shots / "14_menu_nhom.png")
    app.keys("Down"); app.keys("Enter"); time.sleep(0.1)
    check("menu chon nhom co san", app.text(BOARD, 32) == "Mẫu trả lời", app.text(BOARD, 32))
    app.keys("Enter"); until(lambda: len(app.rows("SELECT id FROM snippets")) == 2, "Enter luu cum")
    app.keys("Esc"); app.wait_gone(BOARD)


def cai_dat(app, form, check):
    open_board(app, form); app.press(BOARD, 2); app.wait_window(SETTINGS); app.wait_gone(BOARD)
    moved, old = app.work / "anh moi", Path(app.settings()["image_dir"]); moved.mkdir()
    check("Cai dat dang mo san thi noi len truoc", user.GetForegroundWindow() == app.window(SETTINGS))
    pick_folder(app, 7, moved)
    until(lambda: app.settings()["image_dir"] == str(moved), "doi thu muc anh")
    files = [r["file"] for r in app.rows("SELECT file FROM shots WHERE deleted_at IS NULL")]
    check("doi thu muc thi anh cu di theo", all((moved / f).exists() and not (old / f).exists() for f in files), f"{len(files)} anh")
    app.press(SETTINGS, 9); time.sleep(0.2); app.shot(SETTINGS, "15_chon_so_muc"); app.keys("Down"); app.keys("Enter")
    until(lambda: app.settings()["clip_limit"] == 100, "doi so muc giu lai")
    check("doi so muc giu lai", True)
    app.press(SETTINGS, 8); until(lambda: not app.settings()["watch_clipboard"], "tat ghi clipboard")
    app.press(SETTINGS, 8); until(lambda: app.settings()["watch_clipboard"], "bat lai")
    child = app.control(SETTINGS, 10); x, y, w, h = rect(child); app.click(x + 30, y + h // 2); app.type("KeePass, 1Password"); app.keys("Enter")
    until(lambda: app.settings()["ignored_apps"] == ["KeePass", "1Password"], "app bo qua")
    check("cong tac va app bo qua luu ngay", True)
    app.press(SETTINGS, 11); time.sleep(0.4); shot(rect(user.GetForegroundWindow()), app.shots / "16_hoi_xoa.png")
    app.keys("Esc"); time.sleep(0.2); check("Esc khong xoa lich su", len(app.rows("SELECT id FROM clips")) > 0)
    app.press(SETTINGS, 11); time.sleep(0.4); app.keys("Left"); app.keys("Enter")
    until(lambda: not app.rows("SELECT id FROM clips"), "xoa lich su")
    check("xoa lich su, cum ghim con nguyen", len(app.rows("SELECT id FROM snippets")) == 2)
    app.keys("Alt+F4")
    app.wait_gone(SETTINGS)


def khay(app, form, check):
    again = subprocess.run([app.exe], env=os.environ | {"SNAPBOARD_HOME": str(app.home)}, timeout=5)
    app.wait_window(BOARD)
    check("mo app lan hai thi hien bang cua ban dang chay", again.returncode == 0)
    app.keys("Esc"); app.wait_gone(BOARD)
    found = []
    @ctypes.WINFUNCTYPE(W.BOOL, P, P)
    def each(window, _):
        name = ctypes.create_unicode_buffer(40); user.GetClassNameW(P(window), name, 40)
        if pid_of(window) == app.pid and name.value == "SnapBoardWindow":
            found.append(window)
        return True
    user.EnumWindows(each, None)
    main = found[0]
    user.PostMessageW(main, user.RegisterWindowMessageW("TaskbarCreated"), None, None)
    counts = lambda: [len(app.rows(f"SELECT id FROM {t} WHERE deleted_at IS NULL")) for t in ("clips", "snippets", "shots")]
    before = counts()
    user.PostMessageW(main, 0x8002, None, P(0x0205)); time.sleep(0.4)
    app.keys("Up"); app.keys("Enter")
    until(lambda: app.process.poll() is not None, "Thoat tu khay")
    check("menu khay, chon Thoat", app.process.returncode == 0, f"ma {app.process.returncode}")
    app.args = ["--nen"]; app.start()
    check("mo lai app con nguyen du lieu", counts() == before and not windows(app.pid), before)


if __name__ == "__main__":
    app, form = setup(None)
    run(app, form, Report(), lan_dau, ghi_chu, bang, cai_dat, khay)
