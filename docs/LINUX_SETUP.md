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
echo "v4l2loopback" | sudo tee /etc/modules-load.d/icam-v4l2.conf
echo 'options v4l2loopback devices=1 video_nr=2 card_label="Icam Camera" exclusive_caps=1' | sudo tee /etc/modprobe.d/icam-v4l2.conf
```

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

## 5. Khắc phục sự cố nhanh

- **`/var/run/usbmuxd` không tồn tại:** chạy `sudo systemctl start usbmuxd`, rút/cắm lại cáp Lightning/USB-C và bấm **Trust** trên iPhone.
- **Không thấy camera ảo trong trình duyệt/OBS:** thêm `exclusive_caps=1` khi `modprobe v4l2loopback`.
- **Không thấy micro `Icam_Microphone`:** kiểm tra `pactl info` và `pw-cli info 0`; chắc chắn `pipewire-pulse` đang chạy.
- **Muốn dùng `iproxy` dự phòng:** chạy `iproxy 54321 54321` ở terminal khác rồi chạy `./icam-server connect --usb --iproxy`.
- **Không muốn quét Avahi:** truyền thẳng `--wifi <IP>:54321` ở CLI hoặc `./icam-gui <IP>:54321`.
