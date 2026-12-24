# SnapBoard

App Windows chụp màn hình, ghi chú lên ảnh và nhớ những gì đã copy. Viết bằng Rust, giao diện gọi thẳng Win32 nên chỉ có một file exe khoảng 4,5 MB và dùng vài MB RAM.

## Dùng

Mở `SnapBoard.lnk`. App nằm ở khay hệ thống cạnh đồng hồ.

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

Cần Rust toolchain GNU (đã ghim trong `rust-toolchain.toml`) và Python 3.11 trở lên để chạy bộ kiểm (không cần cài thêm gói nào).

```powershell
cargo test --workspace                                   # test loi va app
powershell -ExecutionPolicy Bypass -File scripts/dong_goi.ps1   # build vao dist\SnapBoard, tao loi tat
python scripts/kiem/luong_chinh.py target/release/snapboard.exe <thu_muc_tam>
python scripts/kiem/man_phu.py target/release/snapboard.exe <thu_muc_tam>
python scripts/kiem/do_bo_nho.py target/release/snapboard.exe <thu_muc_tam>
```

Ba bộ cuối mở app thật, bấm phím và chuột giả trên màn hình, mỗi bộ 15 đến 30 giây, phải chạy lần lượt. Đừng động vào máy lúc đó. Dữ liệu thử nằm riêng trong thư mục tạm, không đụng dữ liệu thật.
