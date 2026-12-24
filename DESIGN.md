# DESIGN

- **Phong cách:** flat, chỉ nền sáng. Bóng chỉ dùng cho lớp nổi (thanh công cụ, thông báo).
- **Màu nhấn:** Chàm `#4f46e5`. Đổi ở bốn biến `--primary*` đầu `ui/base.css`. Lớp chụp vẽ bằng canvas nên màu viền vùng chọn nằm riêng trong `ui/capture.js`.
- **Font:** Segoe UI Variable, có sẵn trên Windows, đủ dấu tiếng Việt.
- **Vòng focus:** luôn giữ, vì app dùng bằng bàn phím là chính.
- **Màu ghi chú:** đỏ, vàng, xanh lá, xanh dương, đen (`ui/marks.js`). Nét có viền trắng để nổi trên mọi nền.
- **Bố cục:** bảng chọn nhanh 440 × 600, mở cạnh con trỏ. Thanh công cụ nằm dưới vùng chụp, hết chỗ thì lên trên.
- **Logo:** khung ngắm kết hợp kẹp giấy của bảng clipboard. Logo và icon sinh từ một bản vẽ duy nhất trong `scripts/tao_icon.py`.
