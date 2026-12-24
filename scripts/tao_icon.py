"""Tao logo va bo icon tu mot ban ve duy nhat. Chay: python scripts/tao_icon.py
Dung Edge co san de ve SVG nen khong can cai them gi."""
import pathlib, struct, subprocess, tempfile

GOC = pathlib.Path(__file__).resolve().parent.parent
EDGE = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
MAU = "#4f46e5"
# Bang kep giay: than la bon goc khung ngam, kep o tren, cham giua la nut chup.
GOC_NGAM = ("M3.5 9V7.5A2.75 2.75 0 0 1 6.25 4.75M17.75 4.75A2.75 2.75 0 0 1 20.5 7.5V9"
            "M20.5 16.5V18a2.75 2.75 0 0 1-2.75 2.75H16.5M7.5 20.75H6.25A2.75 2.75 0 0 1 3.5 18V16.5")

def dau(mau):
    return (f'<g fill="none" stroke="{mau}" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"><path d="{GOC_NGAM}"/>'
            f'<rect x="8.9" y="2.6" width="6.2" height="4.3" rx="1.5" fill="{mau}" stroke="none"/>'
            f'<circle cx="12" cy="12.9" r="3.1" fill="{mau}" stroke="none"/></g>')

def logo():
    return ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="8" '
            f'fill="{MAU}"/><g transform="translate(3.4 3.6) scale(1.05)">{dau("#fff")}</g></svg>')

def chup(svg, co, dich, tam):
    trang = tam / f"{co}.html"
    trang.write_text(f'<body style="margin:0">{svg.replace("<svg ", f"<svg width={co} height={co} style=display:block ", 1)}', encoding="utf8")
    # Edge khong nhan cua so qua nho, nen chup o khung 256 roi cat bang clip cua chinh trang.
    return subprocess.Popen([EDGE, "--headless", "--disable-gpu", "--hide-scrollbars", f"--user-data-dir={tam / ('p' + str(co))}",
                             "--default-background-color=00000000", f"--window-size={co},{co}", f"--screenshot={dich}", trang.as_uri()],
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

def main():
    (GOC / "app/icons/logo.svg").write_text(logo(), encoding="utf8")
    (GOC / "app/icons/dau.svg").write_text(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{dau("currentColor")}</svg>', encoding="utf8")
    icons = GOC / "app/icons"
    icons.mkdir(parents=True, exist_ok=True)
    co = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as t:
        tam = pathlib.Path(t)
        for p in [chup(logo(), c, tam / f"{c}.png", tam) for c in co]:
            p.wait(60)
        anh = {c: (tam / f"{c}.png").read_bytes() for c in co}
    for c, b in anh.items():
        assert struct.unpack(">II", b[16:24]) == (c, c), f"sai co {c}"
    for c in (32, 128):
        (icons / f"{c}x{c}.png").write_bytes(anh[c])
    dau_file, than = struct.pack("<HHH", 0, 1, len(co)), b""
    for c in co:
        dau_file += struct.pack("<BBBBHHII", c % 256, c % 256, 0, 0, 1, 32, len(anh[c]), 6 + 16 * len(co) + len(than))
        than += anh[c]
    (icons / "icon.ico").write_bytes(dau_file + than)
    print("xong:", ", ".join(f"{c}px" for c in co))

if __name__ == "__main__":
    main()
