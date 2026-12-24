# SnapBoard

App khay hệ thống Windows: Tauri 2 + Rust, giao diện Vanilla JS. Đọc `README.md`, `DESIGN.md`, `docs/dong_bo.md` trước khi sửa.

## Cấu trúc

- `crates/snapboard_core`: kho SQLite, xử lý ảnh, đồng bộ, cài đặt. Không biết Tauri hay Win32, nên test được nhanh.
- `app/src/win.rs`: mọi lời gọi Win32 (chụp, clipboard, dán, tìm Google Drive).
- `app/src/state.rs`: nghiệp vụ. `shell.rs`: cửa sổ, phím tắt, khay, luồng nền. `commands.rs`: chỉ gọi lại hai file trên.
- `ui/`: ba cửa sổ `capture`, `board`, `settings`. `marks.js` vẽ ghi chú cho cả màn hình lẫn file lưu.

## Luật riêng tư, không được phá

- Lịch sử clipboard, ảnh gốc chưa che mờ và nét vẽ KHÔNG lên Drive.
- Ảnh đang mở để ghi chú chưa được lên Drive. `begin_shot` đánh dấu `editing` TRƯỚC khi ghi vào kho, và đồng bộ hỏi lại `editing` cho từng ảnh.
- Tên file đến từ Drive là dữ liệu ngoài: luôn qua `safe_relative`.
- Bỏ qua clipboard có dấu riêng tư của trình quản lý mật khẩu.

## Bẫy đã gặp

- `RegisterHotKey` với PrtSc báo thành công kể cả khi Snipping Tool giữ phím. Phải xem registry, xem `win::print_screen_taken`.
- `ui/` nhúng vào exe: sửa xong phải build lại, và phải thoát app trước vì Windows khoá file.
- Exe cần `WebView2Loader.dll` nằm cạnh.
- Cảnh báo linker `.rsrc merge failure: multiple non-default manifests` không ảnh hưởng: đã kiểm app nhận đúng 3840x2160 ở tỉ lệ 150%.
- Tiến trình GPU của WebView2 giữ 400-650 MB bộ nhớ riêng sau khi chụp màn 4K (RAM đang chiếm khoảng 135 MB), không tăng dần. Đã thử `MemoryUsageTargetLevel` thấp và canvas CPU: không bớt, canvas CPU còn rớt khung hình.
- Chạy từ phiên Claude thì ghi vào `%LOCALAPPDATA%` và HKCU là bản riêng của app Claude. Luôn đặt `SNAPBOARD_HOME` khi chạy thử; biến này cũng tắt tự tìm Drive và tắt mở cùng Windows.

## Kiểm thử

`cargo test --workspace`, rồi `scripts/kiem/luong_chinh.mjs` và `man_phu.mjs` trên bản phát hành. Hai bộ này chiếm màn hình và phím nên không chạy cùng lúc. Bộ kiểm dùng `Ctrl+Alt+F9` thay cho PrtSc.
