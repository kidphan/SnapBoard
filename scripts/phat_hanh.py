"""Dung ban phat hanh thanh file zip trong dist/phat_hanh. Chay: python scripts/phat_hanh.py
Khac dong_goi.ps1: build rieng, khong de lai duong dan may trong exe, va kem thong bao ban quyen cua cac thu vien.
Script chi tao file tren may, khong dang gi len mang."""
import hashlib, json, os, pathlib, re, subprocess, sys, zipfile

GOC = pathlib.Path(__file__).resolve().parent.parent
TARGET = "x86_64-pc-windows-gnu"
NHA = pathlib.Path.home()
GACH = "=" * 78

def chay(*lenh, **them):
    return subprocess.run(lenh, cwd=GOC, check=True, **them)

def doc_metadata():
    ra = chay("cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET, capture_output=True).stdout
    return json.loads(ra)

def thu_vien_trong_exe(meta):
    """Cac crate duoc lien ket vao exe, bo phan chi dung luc build, luc test va proc-macro."""
    goi = {p["id"]: p for p in meta["packages"]}
    nut = {n["id"]: n for n in meta["resolve"]["nodes"]}
    macro = {i for i, p in goi.items() if any("proc-macro" in t["kind"] for t in p["targets"])}
    cho, da = [i for i, p in goi.items() if p["name"] == "snapboard"], set()
    while cho:
        i = cho.pop()
        if i in da or i in macro:
            continue
        da.add(i)
        cho += [d["pkg"] for d in nut[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    return sorted((goi[i] for i in da if goi[i]["source"]), key=lambda p: (p["name"], p["version"]))

def gom_giay_phep(ds):
    """Moi van ban giay phep chi in mot lan, kem danh sach thu vien dung no."""
    van_ban = {}
    for p in ds:
        thu_muc = pathlib.Path(p["manifest_path"]).parent
        file = [f for f in sorted(thu_muc.iterdir()) if f.is_file() and f.name.upper().startswith(("LICEN", "COPY", "NOTICE", "UNLICENSE"))]
        if not file:
            sys.exit(f"{p['name']} khong kem file giay phep, can xem tay")
        for f in file:
            chu = f.read_text("utf8", errors="replace").replace("\r\n", "\n").strip()
            van_ban.setdefault(" ".join(chu.split()), (chu, []))[1].append(f"{p['name']} {p['version']}")
    dong = ["SnapBoard is released under the MIT License (see LICENSE.txt).", "",
            "snapboard.exe also contains the libraries below, each under its own license.", "",
            *(f"  {p['name']} {p['version']}  -  {p['license']}  -  {p['repository'] or 'https://crates.io/crates/' + p['name']}" for p in ds), "",
            "SQLite (https://sqlite.org), compiled in through libsqlite3-sys, is in the public domain.",
            "The Rust standard library is covered by RUST_LIBRARY_COPYRIGHT.html.",
            "Startup code comes from mingw-w64 (https://www.mingw-w64.org) and libgcc (GPL-3.0 with the GCC Runtime Library Exception)."]
    for chu, ten in van_ban.values():
        dong += ["", GACH, "Applies to: " + ", ".join(ten), GACH, "", chu]
    return "\n".join(dong) + "\n"

def kiem_exe(exe):
    than = exe.read_bytes()
    for dau in {str(NHA), NHA.as_posix(), str(GOC), GOC.as_posix()}:
        if dau.lower().encode() in than.lower():
            sys.exit(f"exe con chua duong dan may: {dau}")
    # Doc bang nhap that (objdump co san trong MinGW), khong tim chuoi: MinGW de lai ten libgcc trong exe du khong can no.
    bang = chay("objdump", "-p", str(exe), capture_output=True, text=True).stdout
    dll = set(re.findall(r"DLL Name: (\S+)", bang))
    system32 = pathlib.Path(os.environ["SystemRoot"]) / "System32"
    la = {d for d in dll if not d.lower().startswith("api-ms-win-") and not (system32 / d).exists()}
    if la or not dll:
        sys.exit(f"exe can DLL ngoai Windows: {la or 'khong doc duoc bang nhap'}")

def main():
    if chay("git", "status", "--porcelain", capture_output=True).stdout.strip():
        sys.exit("Con thay doi chua commit. Commit truoc de ban phat hanh khop voi ma nguon.")
    meta = doc_metadata()
    so = next(p["version"] for p in meta["packages"] if p["name"] == "snapboard")
    rust = pathlib.Path(chay("rustc", "--print", "sysroot", capture_output=True, text=True).stdout.strip())
    cargo = pathlib.Path(os.environ.get("CARGO_HOME", NHA / ".cargo"))
    doi = [(str(GOC), "snapboard"), (str(cargo), "cargo"), (str(rust), "rust")]
    moi_truong = os.environ | {
        "CARGO_ENCODED_RUSTFLAGS": "\x1f".join(f"--remap-path-prefix={a}={b}" for a, b in doi),
        "CARGO_TARGET_DIR": str(GOC / "target" / "phat_hanh"),
    }
    chay("cargo", "build", "--release", "--locked", "-p", "snapboard", env=moi_truong)
    exe = GOC / "target" / "phat_hanh" / "release" / "snapboard.exe"
    kiem_exe(exe)

    ra = GOC / "dist" / "phat_hanh"
    ra.mkdir(parents=True, exist_ok=True)
    ten = f"SnapBoard_{so}_win_x64"
    zip_file = ra / f"{ten}.zip"
    with zipfile.ZipFile(zip_file, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        z.write(exe, f"{ten}/snapboard.exe")
        z.write(GOC / "LICENSE", f"{ten}/LICENSE.txt")
        z.writestr(f"{ten}/THIRD_PARTY_LICENSES.txt", gom_giay_phep(thu_vien_trong_exe(meta)))
        z.write(rust / "share/doc/rust/COPYRIGHT-library.html", f"{ten}/RUST_LIBRARY_COPYRIGHT.html")
    bam = hashlib.sha256(zip_file.read_bytes()).hexdigest()
    (ra / f"{ten}.zip.sha256").write_text(f"{bam}  {zip_file.name}\n", "ascii", newline="\n")
    print(f"xong: {zip_file} ({zip_file.stat().st_size / 1e6:.1f} MB)\nsha256: {bam}")

if __name__ == "__main__":
    main()
