# Hướng dẫn cài đặt và chạy trên CachyOS / Arch Linux

## 1. Cài các gói runtime cần thiết

```bash
sudo pacman -S --needed ffmpeg pipewire pipewire-pulse libpulse v4l2loopback-dkms usbmuxd libimobiledevice avahi
```

Bật dịch vụ `usbmuxd` (cho kết nối USB) và `avahi-daemon` (nếu muốn tự quét iPhone qua Wi-Fi):

```bash
sudo systemctl enable --now usbmuxd
sudo systemctl enable --now avahi-daemon
```

> Lưu ý: Nếu máy đã có sẵn `pipewire` và `ffmpeg`, chỉ cần cài thêm các gói còn thiếu.

## 2. Nạp camera ảo `v4l2loopback`

Tạo thiết bị `/dev/video2` mang tên `Icam Camera`:

```bash
sudo modprobe v4l2loopback devices=1 video_nr=2 card_label="Icam Camera" exclusive_caps=1
```

Kiểm tra:

```bash
ls -la /dev/video*
```

Muốn tự nạp mỗi lần khởi động máy:

```bash
# Chạy trong thư mục repo hoặc thư mục đã giải nén release
sudo install -m644 packaging/icam-v4l2loopback.modules-load.conf /etc/modules-load.d/icam-v4l2loopback.conf
sudo install -m644 packaging/icam-v4l2loopback.modprobe.conf /etc/modprobe.d/icam-v4l2loopback.conf
```

Nếu bỏ qua bước này, sau khi khởi động lại máy `icam-gui` sẽ báo **Video: Thiếu** và không ứng dụng nào thấy camera.

## 3. Tải bản build từ GitHub Actions

Không cần biên dịch `gpui` trên máy cấu hình yếu:

1. Mở tab **Actions** trên GitHub của repo `Icam-server`.
2. Chọn lần chạy CI xanh mới nhất.
3. Tải artifact **`icam-server-linux-x86_64`**.
4. Giải nén và cấp quyền thực thi:

```bash
tar -xzf icam-server-linux-x86_64.tar.gz
cd icam-server-linux-x86_64
chmod +x icam-server icam-gui
```

## 4. Kiểm tra và chạy

```bash
# Kiểm tra toàn bộ điều kiện môi trường
./icam-server doctor

# Quét thiết bị trên USB và Wi-Fi LAN
./icam-server discover

# Chạy CLI qua USB
./icam-server connect --usb --video-dev /dev/video2

# Chạy CLI qua Wi-Fi (thay bằng IP hiện trên app Icam ở iPhone)
./icam-server connect --wifi 192.168.1.50:54321 --video-dev /dev/video2

# Mở giao diện GPUI (tùy chọn truyền sẵn IP Wi-Fi qua tham số hoặc ICAM_WIFI_ADDR)
./icam-gui
# hoặc:
./icam-gui 192.168.1.50:54321
```

### Xem trước trực tiếp trong `icam-gui`

- `icam-gui` tích hợp sẵn khung **Xem trước trực tiếp (640x360 @ 15fps)** ngay phía trên cửa sổ.
- Nếu máy **chưa nạp `v4l2loopback`** nhưng đã cài `ffmpeg`, ứng dụng vẫn tự chuyển sang chế độ **chỉ xem trước** (không cần `/dev/video*`).
- Bấm **Tắt xem trước** / **Bật xem trước** để bật/tắt luồng preview (tiết kiệm CPU; trạng thái được tự lưu trong cấu hình). Nếu đang kết nối, ứng dụng tự mở lại pipeline video để áp dụng ngay.
- Bấm **Mở ffplay** để mở cửa sổ xem riêng từ thiết bị `/dev/video*` khi cần phóng to (yêu cầu `v4l2loopback` và `ffmpeg` đã sẵn sàng).

### Phím tắt nhập địa chỉ Wi-Fi trong `icam-gui`

Click vào ô **Địa chỉ Wi-Fi** (viền chuyển xanh lá kèm con trỏ `|`):

- Gõ trực tiếp ký tự hợp lệ cho host / IP / port (`0-9`, `a-z`, `A-Z`, `.`, `:`, `-`, `[`, `]`).
- `Backspace` / `Delete`: xóa ký tự cuối.
- `Ctrl+V`: dán địa chỉ từ clipboard (tự lọc ký tự không hợp lệ).
- `Ctrl+U`: xóa nhanh toàn bộ ô nhập.
- `Enter`: chuyển sang chế độ Wi-Fi LAN và kết nối ngay.

Cấu hình (chế độ kết nối, địa chỉ Wi-Fi, `/dev/video*`, ống kính, chất lượng, chế độ micro, hướng xoay, lật gương camera trước, khóa AE/AF, bật/tắt xem trước) được tự động lưu tại `$XDG_CONFIG_HOME/icam/config.json` (mặc định `~/.config/icam/config.json`).

## 5. Cài đặt vào desktop (`.desktop`) và chạy nền (`systemd --user`)

Sau khi giải nén release tarball:

```bash
mkdir -p ~/.local/bin ~/.local/share/applications ~/.config/systemd/user
cp icam-server icam-gui ~/.local/bin/
cp packaging/icam-gui.desktop ~/.local/share/applications/
cp packaging/icam-server.service ~/.config/systemd/user/
```

Cập nhật menu ứng dụng (nếu desktop yêu cầu):

```bash
update-desktop-database ~/.local/share/applications || true
```

Muốn tự động chạy bridge USB ở nền khi đăng nhập (tùy chọn, chỉnh `--video-dev` trong file nếu cần):

```bash
systemctl --user daemon-reload
systemctl --user enable --now icam-server.service
systemctl --user status icam-server.service
```

## 6. Khắc phục sự cố nhanh

- **`icam-gui` báo "Video: Thiếu":** module `v4l2loopback` chưa được nạp (thường gặp sau khi khởi động lại). Làm theo [mục 2](#2-nạp-camera-ảo-v4l2loopback), rồi bấm **Kiểm tra lại** và kết nối lại.
- **`/var/run/usbmuxd` không tồn tại:** chạy `sudo systemctl start usbmuxd`, rút/cắm lại cáp Lightning/USB-C và bấm **Trust** trên iPhone.
- **Không thấy camera ảo trong trình duyệt/OBS:** thêm `exclusive_caps=1` khi `modprobe v4l2loopback`.
- **Không thấy micro `Icam_Microphone`:** kiểm tra `pactl info` và `pw-cli info 0`; chắc chắn `pipewire-pulse` đang chạy.
- **Muốn dùng `iproxy` dự phòng:** chạy `iproxy 54321 54321` ở terminal khác rồi chạy `./icam-server connect --usb --iproxy`.
- **Không muốn quét Avahi:** truyền thẳng `--wifi <IP>:54321` ở CLI hoặc `./icam-gui <IP>:54321`.
