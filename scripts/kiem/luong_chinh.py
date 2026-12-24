"""Luong chinh: phim tat -> khoanh vung -> ghi chu -> Copy; copy -> bang chon nhanh -> dan; dong bo; sua tiep.
Dung: python scripts/kiem/luong_chinh.py <exe> <thu muc tam>"""
from may import *


def chup(app, form, check):
    check("cua so mau dung truoc", form.say("len_truoc") == "True")
    ms = begin_capture(app, form)
    check("phim tat mo lop chup", True, f"{ms} ms")
    x, y, w, h = rect(app.window(CAPTURE))
    check("lop chup phu dung man hinh that", (w, h) == (user.GetSystemMetrics(0), user.GetSystemMetrics(1)), f"{w}x{h}")
    app.drag(190, 150, 1190, 800)
    until(app.newest_shot, "tu luu sau khi tha chuot")
    first = app.first = app.newest_shot()
    app.first_file = file = app.home / "anh" / first["file"]
    check("tha chuot la co file, dung kich thuoc", file.exists() and (first["width"], first["height"]) == (1000, 650), f"{first['width']}x{first['height']}")
    before = file.stat().st_size
    app.wait_window(BAR)
    app.drag(900, 620, 560, 330)                                                  # mui ten
    app.keys("R"); app.drag(215, 400, 1000, 460)                                  # khung
    app.keys("N"); app.click(1100, 310); app.click(1100, 370)                     # hai so buoc
    app.keys("B"); app.drag(460, 520, 720, 580)                                   # che mo
    app.keys("T"); app.click(700, 640); app.type("Gọi lại khách này trước 5 giờ")
    app.shot(CAPTURE, "1_dang_go_chu")
    app.keys("Esc")
    wait_marks(app, 6, "tu luu 6 net ghi chu")
    marks = app.marks()
    check("phim tat chon dung cong cu", [m["type"] for m in marks] == ["arrow", "box", "step", "step", "blur", "text"], [m["type"] for m in marks])
    check("go chu tieng Viet dung dau", marks[5]["text"] == "Gọi lại khách này trước 5 giờ", marks[5]["text"])
    app.keys("Ctrl+Z"); wait_marks(app, 5, "Ctrl+Z")
    app.keys("Ctrl+Y"); wait_marks(app, 6, "Ctrl+Y")
    check("Ctrl+Z va Ctrl+Y", True)
    check("ghi chu tu luu vao file", file.stat().st_size != before)
    app.shot(CAPTURE, "2_ghi_chu")
    time.sleep(2.6)
    check("dang ghi chu thi chua len Drive", not (app.drive / "SnapBoard/anh" / first["file"]).exists())
    app.keys("Enter"); app.wait_gone(CAPTURE)
    pasted = form.say("clipboard")
    check("Enter copy anh vao clipboard", pasted.startswith("anh 1000x650"), pasted)
    check("tra lai app cu", form.say("dang_truoc") == "True")


def clipboard(app, form, check):
    def newest(test, what):
        def look():
            row = app.rows("SELECT * FROM clips WHERE deleted_at IS NULL ORDER BY used_at DESC LIMIT 1")
            return row and test(row[0]) and row[0]
        return until(look, what)[0]
    form.say("chu Kính gửi anh Đặng, em báo giá bạt 3x2 m")
    row = newest(lambda r: r["text"].startswith("Kính gửi"), "ghi chu vua copy")
    check("ghi lai chu vua copy", True, f"nguon: {row['source']}")
    check("anh cua chinh SnapBoard khong vao lich su", not app.rows("SELECT id FROM clips WHERE kind='image'"))
    form.say("anh"); newest(lambda r: r["kind"] == "image" and r["width"] == 320, "ghi anh vua copy")
    form.say(f"tep {app.first_file}"); newest(lambda r: r["kind"] == "files", "ghi tep vua copy")
    check("ghi lai anh va tep", True)
    count = len(app.rows("SELECT id FROM clips"))
    form.say("rieng_tu MatKhau123"); time.sleep(0.4)
    check("bo qua noi dung rieng tu", len(app.rows("SELECT id FROM clips")) == count)


def bang(app, form, check):
    form.say("xoa_o")
    check("phim tat mo bang", True, f"{open_board(app, form)} ms")
    time.sleep(0.3); app.shot(BOARD, "3_clipboard", 12)
    app.type("bao gia bat"); time.sleep(0.1); app.shot(BOARD, "4_tim_khong_dau", 12)
    app.keys("Enter")
    until(lambda: form.say("o_chu").startswith("Kính gửi anh Đặng"), "dan vao app cu")
    check("tim khong dau roi Enter dan vao app cu", True)
    app.wait_gone(BOARD)
    # Them cum ghim bang form
    open_board(app, form); app.keys("Tab"); app.press(BOARD, 6)
    app.type("VCB 0071 000 999"); app.keys("Tab"); app.type("Số tài khoản"); app.keys("Tab"); app.type("Báo giá")
    app.shot(BOARD, "5_form", 12)
    app.keys("Ctrl+Enter")
    until(lambda: app.rows("SELECT * FROM snippets WHERE title='Số tài khoản' AND group_name='Báo giá'"), "luu cum ghim")
    check("them cum ghim bang ban phim", True)
    time.sleep(0.1); app.shot(BOARD, "6_cum_ghim", 12)
    app.keys("Esc"); app.wait_gone(BOARD)
    form.say("xoa_o"); open_board(app, form); app.keys("Tab"); app.keys("Ctrl+1")
    until(lambda: "0071 000 999" in form.say("o_chu"), "dan cum ghim")
    check("Ctrl+1 dan cum ghim", True)
    app.wait_gone(BOARD)
    # Copy tu bang khong dong bang, bam dup thi dan
    form.say("xoa_o"); open_board(app, form); x, y, w, h = rect(app.window(BOARD))
    app.type("bao gia bat"); app.click(x + w // 2, y + 190, times=2)
    until(lambda: form.say("o_chu").startswith("Kính gửi"), "bam dup dan")
    check("bam dup mot dong thi dan", True)
    app.wait_gone(BOARD)
    open_board(app, form); form.say("len_truoc"); app.wait_gone(BOARD)
    check("bam ra ngoai thi bang tu dong", True)


def dong_bo(app, form, check):
    target = app.drive / "SnapBoard/anh" / app.first["file"]
    until(target.exists, "anh len Drive sau khi dong", 9)
    device = next((app.drive / "SnapBoard/thiet_bi").iterdir())
    until(lambda: "0071 000 999" in device.read_text(encoding="utf-8"), "cum ghim len Drive", 9)
    check("anh va cum ghim len Drive", target.read_bytes() == app.first_file.read_bytes())
    check("lich su clipboard khong len Drive", "Kính gửi" not in device.read_text(encoding="utf-8"))


def sua_tiep(app, form, check):
    open_board(app, form); app.keys("Tab"); app.keys("Tab"); time.sleep(0.5); app.shot(BOARD, "7_anh_chup", 12)
    app.keys("Ctrl+E"); app.wait_window(CAPTURE); app.wait_window(BAR); time.sleep(0.2)
    app.shot(CAPTURE, "8_sua_tiep")
    check("mo lai anh cu de sua, bang tu dong", not app.window(BOARD))
    app.keys("V"); app.keys("N")
    x, y, w, h = rect(app.window(CAPTURE)); app.click(x + w // 2, y + h // 2 - 40)
    wait_marks(app, 7, "them net vao anh cu")
    check("them net vao anh cu", app.marks()[6]["type"] == "step")
    app.keys("Esc"); app.wait_gone(CAPTURE)


if __name__ == "__main__":
    app, form = setup({})
    run(app, form, Report(), chup, clipboard, bang, dong_bo, sua_tiep)
