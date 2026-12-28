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

Nếu bỏ qua bước này, sau khi khởi động lại máy `icam-gui` sẽ báo **Chưa có camera ảo** và không ứng dụng nào thấy camera.

## 3. Tải bản build từ GitHub Actions

Không cần biên dịch trên máy cấu hình yếu:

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

# Mở giao diện (tùy chọn truyền sẵn IP Wi-Fi qua tham số hoặc ICAM_WIFI_ADDR)
./icam-gui
# hoặc:
./icam-gui 192.168.1.50:54321
```

### Xem trước trực tiếp trong `icam-gui`

- Khung xem trước chiếm phần lớn cửa sổ. Nguồn hình là 640x360 @ 15fps.
- Chưa nạp `v4l2loopback` nhưng có `ffmpeg` thì vẫn xem trước được.
- Nút dưới khung hình cho phép bật/tắt micro, ẩn/hiện xem trước (đỡ tốn CPU) và mở cửa sổ `ffplay` riêng (cần camera ảo).

### Nhập địa chỉ Wi-Fi

Ô địa chỉ hỗ trợ di chuyển con trỏ, chọn, sao chép, cắt và dán như ô nhập bình thường. Bấm `Enter` để kết nối.

### Micro

Khuếch đại mặc định `1x`. Cấu hình đã lưu từ bản cũ giữ nguyên mức cũ (ví dụ `1.5x`), muốn đổi thì chọn lại `1x`.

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

- **`icam-gui` báo "Chưa có camera ảo":** module `v4l2loopback` chưa được nạp (thường gặp sau khi khởi động lại). Làm theo [mục 2](#2-nạp-camera-ảo-v4l2loopback), rồi bấm **Kiểm tra lại máy tính** và kết nối lại.
- **`/var/run/usbmuxd` không tồn tại:** chạy `sudo systemctl start usbmuxd`, rút/cắm lại cáp Lightning/USB-C và bấm **Trust** trên iPhone.
- **Không thấy camera ảo trong trình duyệt/OBS:** thêm `exclusive_caps=1` khi `modprobe v4l2loopback`.
- **Không thấy micro `Icam_Microphone`:** kiểm tra `pactl info` và `pw-cli info 0`; chắc chắn `pipewire-pulse` đang chạy.
- **Muốn dùng `iproxy` dự phòng:** chạy `iproxy 54321 54321` ở terminal khác rồi chạy `./icam-server connect --usb --iproxy`.
- **Không muốn quét Avahi:** truyền thẳng `--wifi <IP>:54321` ở CLI hoặc `./icam-gui <IP>:54321`.
