# SnapBoard

App khay hệ thống Windows: Rust, giao diện Win32 thuần, không WebView. Đọc `README.md`, `DESIGN.md`, `docs/dong_bo.md` trước khi sửa.

Repo công khai, giấy phép MIT: không đưa email, đường dẫn máy cá nhân hay dữ liệu thật vào mã, test và commit. Sửa `README.md` thì sửa cả `README.en.md`.

## Mục tiêu bộ nhớ, không được làm hỏng

Vừa mở khoảng 1,5 MB RAM riêng, dùng một lúc rồi nằm yên 2,5 đến 4 MB, đang ghi chú trên màn 4K khoảng 2,5 MB (ảnh nhiều chi tiết 14 MB). Đã đo 225 lần chụp liên tiếp, không tăng dần. Đo lại bằng `scripts/kiem/do_bo_nho.py` sau mỗi thay đổi lớn. Các luật giữ được con số này:

- Không giữ ảnh cả màn hình ở dạng thô. Khung hình luôn là `TileFrame` (ô 128 × 128 đã nén), PNG đọc ghi theo từng dòng.
- Các ô nằm trong khối 1 MB (`Store`), không phải mỗi ô một lần cấp phát. Heap của Windows giữ lại hàng trăm mảnh nhỏ: đã đo 14 MB không trả sau khi đóng lớp chụp. Lỗi này chỉ lộ trên màn hình nhiều chi tiết và sau khoảng 100 lần chụp.
- Không có bộ đệm vẽ cỡ cửa sổ. `ui::paint` vẽ từng dải nhỏ của đúng vùng cần vẽ rồi bỏ.
- Bảng, lớp chụp, Cài đặt tạo lúc mở và huỷ lúc đóng.
- Hộp chọn thư mục và Thùng rác của Windows kéo theo hàng chục MB thư viện, nên chạy ở tiến trình phụ (`win::run_helper`).
- Copy ảnh cần tạm một bản thô (4K là 25 MB) để giao cho Windows, xong là trả ngay.

## Cấu trúc

- `crates/snapboard_core`: kho SQLite, khung hình theo ô, PNG, đồng bộ, cài đặt. Không biết Win32, nên test được nhanh.
- `app/src/win.rs`: chụp, clipboard, dán, Google Drive, tiến trình phụ. `state.rs`: nghiệp vụ, không biết cửa sổ.
- `shell.rs`: vòng lặp tin nhắn, phím tắt, khay, luồng nền; `on_ui` đưa việc từ luồng khác về luồng giao diện.
- `canvas.rs`: vẽ hình (tiny-skia) và chữ (GDI). `ui.rs`: nút, ô nhập, menu, cuộn.
- `capture.rs`, `board.rs`, `settings_window.rs`: ba cửa sổ. `marks.rs`: nét ghi chú, dùng chung cho màn hình và file lưu.

## Luật riêng tư, không được phá

- Lịch sử clipboard, ảnh gốc chưa che mờ và nét vẽ KHÔNG lên Drive.
- Ảnh đang mở để ghi chú chưa được lên Drive. `begin_shot` đánh dấu `editing` TRƯỚC khi ghi vào kho, và đồng bộ hỏi lại `editing` cho từng ảnh.
- Tên file đến từ Drive là dữ liệu ngoài: luôn qua `safe_relative`.
- Bỏ qua clipboard có dấu riêng tư của trình quản lý mật khẩu.

## Bẫy đã gặp

- `RegisterHotKey` với PrtSc báo thành công kể cả khi Snipping Tool giữ phím. Phải xem registry, xem `win::print_screen_taken`.
- Bộ gõ tiếng Việt của Windows nuốt phím một chữ cái (tới app là mã `E5`). Cửa sổ và nút phải tắt bộ gõ bằng `ImmAssociateContext`; chỉ ô nhập mới để.
- `DrawTextW` với chuỗi rỗng làm sập app. Luôn vẽ chữ qua `Canvas::text`.
- Chú thích nổi (tooltip) thay hàm xử lý của nút, nên không nhận diện nút bằng `GWLP_WNDPROC`. Nút gửi lệnh bằng `PostMessage`, vì lệnh có thể huỷ luôn cửa sổ chứa nút.
- Không giữ `RefCell::borrow` khi gọi hàm Win32 có gửi tin nhắn (SetFocus, DestroyWindow, SetWindowText…): Windows gọi ngược lại ngay.
- Sập không để lại dòng nào (mã `C000041D`): chạy bản debug dưới `gdb` có sẵn trong WinLibs rồi gõ `bt`.
- Cảnh báo linker `.rsrc merge failure: multiple non-default manifests` không ảnh hưởng: đã đọc lại exe, manifest bên trong đúng là của mình.
- Chạy từ phiên Claude thì ghi vào `%LOCALAPPDATA%` và HKCU là bản riêng của app Claude. Luôn đặt `SNAPBOARD_HOME` khi chạy thử; biến này cũng tắt tự tìm Drive và tắt mở cùng Windows.

## Kiểm thử

`cargo test --release --workspace -- --include-ignored`, rồi `luong_chinh.py`, `man_phu.py`, `do_bo_nho.py` trong `scripts/kiem` trên bản phát hành. Ba bộ này chiếm màn hình và phím nên chạy lần lượt. Bộ kiểm dùng `Ctrl+Alt+F9/F10/F11`, chạy được cả khi SnapBoard của người dùng đang mở; vài dòng chữ thử sẽ lọt vào lịch sử clipboard của bản đó.
