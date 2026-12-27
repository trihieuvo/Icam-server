# Icam-server

Máy chủ Linux và ứng dụng giao diện **GPUI (`0.3.0`)** cho **Icam** — biến iPhone thành webcam ảo (`/dev/video*` qua `v4l2loopback`) và micro ảo (`PipeWire`) qua cáp USB (`usbmuxd`) hoặc Wi-Fi LAN.

## Thành phần

| Crate | Binary / Vai trò |
|---|---|
| `crates/icam-protocol` | Giao thức khung 24-byte big-endian (`ICAM` v1) và `ControlMessage` JSON khớp 100% với app iOS `Icam` |
| `crates/icam-core` | Kết nối Wi-Fi TCP (`TCP_NODELAY`), USB `usbmuxd` thuần Rust (kèm fallback `iproxy`), quét thiết bị (`usbmuxd` + `avahi-browse`), `StreamSession`, `BoundedMediaQueue`, `StreamStats` |
| `crates/icam-linux` | `probe_environment()` (`doctor`), xuất video H.264 qua `ffmpeg` -> `v4l2loopback` và/hoặc luồng xem trước BGRA (`pipe:1`), xuất micro RAW PCM 48kHz mono qua `PipeWire` / `pactl` |
| `crates/icam-cli` | CLI `icam-server` (`doctor`, `discover`, `connect`, `version`) |
| `crates/icam-gui` | App desktop `icam-gui` dựng bằng Rust + `gpui 0.3.0` + `gpui_platform 0.3.0` (xem trước trực tiếp 640x360 @ 15fps kể cả khi chưa nạp `v4l2loopback`, nút bật/tắt tiết kiệm CPU, nút mở `ffplay`, nhập IP trực tiếp, tự lưu cấu hình XDG JSON, đầy đủ điều khiển camera/micro) |
| `packaging/` | File desktop entry (`icam-gui.desktop`), dịch vụ `systemd --user` mẫu (`icam-server.service`) và cấu hình tự nạp `v4l2loopback` khi khởi động (`icam-v4l2loopback.*.conf`) |

## Sử dụng nhanh

```bash
# Kiểm tra môi trường Linux (v4l2loopback, PipeWire, ffmpeg, usbmuxd, avahi)
./icam-server doctor

# Quét iPhone trên USB và Wi-Fi LAN
./icam-server discover

# Kết nối qua USB (usbmuxd thuần Rust)
./icam-server connect --usb --video-dev /dev/video2

# Kết nối qua Wi-Fi LAN
./icam-server connect --wifi 192.168.1.50:54321 --video-dev /dev/video2

# Chạy giao diện đồ họa GPUI
./icam-gui
```

## Build & CI

Repo được cấu hình để biên dịch, kiểm tra định dạng (`rustfmt`), phân tích tĩnh (`clippy -D warnings`), chạy test và đóng gói release tự động trên GitHub Actions (`.github/workflows/ci.yml`), tạo artifact `icam-server-linux-x86_64.tar.gz`.

Xem thêm:

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — Kiến trúc và giao thức
- [docs/LINUX_SETUP.md](docs/LINUX_SETUP.md) — Hướng dẫn cài đặt và chạy trên CachyOS / Arch Linux
