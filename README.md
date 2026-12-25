# SnapBoard

**Tiếng Việt** | [English](README.en.md)

App Windows chụp màn hình, ghi chú lên ảnh và nhớ những gì đã copy. Viết bằng Rust, giao diện gọi thẳng Win32 nên chỉ có một file exe khoảng 4,5 MB và dùng vài MB RAM.

## Cài

1. Tải file `SnapBoard_…_win_x64.zip` ở mục [Releases](https://github.com/kidphan/SnapBoard/releases/latest).
2. Giải nén vào một thư mục cố định rồi mở `snapboard.exe`. Không cần cài thêm gì.

File exe chưa được ký số nên lần đầu mở, Windows có thể hiện "Windows protected your PC". Muốn chạy thì bấm More info > Run anyway. Mã SHA-256 để đối chiếu file tải về nằm cạnh file zip.

Đã chạy thử trên Windows 11, chưa thử trên Windows 10.

### Tự build từ mã nguồn

1. Cài [Rust](https://rustup.rs) và một bộ MinGW-w64 có `gcc`, `windres` trong `PATH`, ví dụ `winget install BrechtSanders.WinLibs.POSIX.UCRT`.
2. Tải mã nguồn rồi chạy `powershell -ExecutionPolicy Bypass -File scripts/dong_goi.ps1`.

Script đặt app vào `dist\SnapBoard` và tạo lối tắt `SnapBoard.lnk` ở thư mục gốc.

## Dùng

Mở `snapboard.exe` (tự build thì mở `SnapBoard.lnk`). App nằm ở khay hệ thống cạnh đồng hồ.

| Phím | Việc |
| --- | --- |
| `PrtSc` | Khoanh vùng để chụp. Thả chuột là ảnh đã lưu |
| `Ctrl + PrtSc` | Chụp cả màn hình |
| ``Ctrl + ` `` | Mở bảng chọn nhanh: Clipboard, Cụm ghim, Ảnh chụp |

Ba phím này đổi được trong Cài đặt.

**Phím PrtSc:** Windows 11 mặc định dành phím này cho Snipping Tool. Vào Settings > Accessibility > Keyboard, tắt mục "Use the Print screen key to open…". Màn Cài đặt của SnapBoard có nút mở thẳng tới đó.

**Khi ghi chú:** `A` mũi tên, `R` khung, `T` chữ, `N` số bước, `B` che mờ, `V` chọn và di chuyển. `Ctrl+Z` / `Ctrl+Y` hoàn tác, làm lại. `Enter` copy ảnh rồi đóng. `Esc` đóng, ảnh vẫn lưu.

**Trong bảng chọn nhanh:** gõ để tìm (không dấu cũng được), `Enter` dán vào app đang dùng, `Shift+Enter` dán chữ thuần, `Ctrl+1`…`9` dán theo số, `Tab` đổi tab, `Ctrl+P` ghim thành cụm, `Ctrl+E` sửa, `Delete` xoá.

## Dữ liệu nằm ở đâu

| Thứ | Nơi lưu | Lên Google Drive |
| --- | --- | --- |
| Ảnh chụp | `Pictures\SnapBoard` (đổi được) | Có |
| Cụm ghim, cài đặt phím tắt | `%LOCALAPPDATA%\SnapBoard` | Có |
| Lịch sử clipboard | `%LOCALAPPDATA%\SnapBoard` | Không |
| Ảnh gốc trước khi che mờ, nét vẽ còn sửa được | `%LOCALAPPDATA%\SnapBoard\goc` và `kho.db` | Không |

Chi tiết đồng bộ: `docs/dong_bo.md`.

## Phát triển

Cần bộ công cụ như mục "Tự build từ mã nguồn" (toolchain Rust GNU đã ghim trong `rust-toolchain.toml`, rustup tự tải), thêm Python 3.11 trở lên để chạy bộ kiểm (không cần cài thêm gói nào).

```powershell
cargo test --workspace                                   # test loi va app
powershell -ExecutionPolicy Bypass -File scripts/dong_goi.ps1   # build vao dist\SnapBoard, tao loi tat
python scripts/kiem/luong_chinh.py target/release/snapboard.exe <thu_muc_tam>
python scripts/kiem/man_phu.py target/release/snapboard.exe <thu_muc_tam>
python scripts/kiem/do_bo_nho.py target/release/snapboard.exe <thu_muc_tam>
python scripts/phat_hanh.py                              # tao file zip phat hanh trong dist\phat_hanh
```

Ba bộ trong `scripts/kiem` mở app thật, bấm phím và chuột giả trên màn hình, mỗi bộ 15 đến 30 giây, phải chạy lần lượt. Đừng động vào máy lúc đó. Dữ liệu thử nằm riêng trong thư mục tạm. Nếu SnapBoard của bạn đang mở, vài dòng chữ thử sẽ lọt vào lịch sử clipboard của nó, nên thoát app trước khi chạy.

## Đóng góp

Mọi người đều có thể dùng, sửa và phát triển tiếp. Báo lỗi hay góp ý thì mở Issue, sửa mã thì gửi Pull Request. Trước khi sửa nên đọc `CLAUDE.md`: trong đó có cấu trúc mã, mục tiêu bộ nhớ, luật riêng tư và các bẫy đã gặp. Việc còn dang dở nằm trong `plans/lo_trinh.md`.

## Giấy phép

[MIT](LICENSE). Các thư viện Rust đi kèm giữ giấy phép riêng của chúng (MIT, Apache-2.0, BSD, Zlib, Unicode-3.0). File zip phát hành có kèm thông báo bản quyền của chúng (`THIRD_PARTY_LICENSES.txt`); ai tự phát hành file exe cũng cần kèm theo.
