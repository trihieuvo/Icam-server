# Kiến trúc `Icam-server`

## Tổng quan luồng dữ liệu

```text
+-----------------------------------+       USB (usbmuxd) / Wi-Fi TCP       +-------------------------------------+
|            iPhone (Icam)          |  ==================================>  |            Icam-server              |
|                                   |         Cổng mặc định: 54321          |                                     |
|  VideoToolbox H.264 Annex-B       |  ---[ Header 24B + NAL payload ]--->  |  icam-core::StreamSession           |
|  Audio PCM 48kHz mono S16LE       |  ---[ Header 24B + PCM payload ]--->  |   ├── VideoSink -> ffmpeg -> v4l2   |
|  Control JSON UTF-8               |  <--[ Header 24B + JSON payload ]-->  |   ├── AudioSink -> pw-cat -> PipeWire|
|  Heartbeat                        |  <--[ Header 24B, empty payload ]-->  |   └── StatsTracker -> CLI / iced    |
+-----------------------------------+                                       +-------------------------------------+
```

## Giao thức khung v1 (`crates/icam-protocol`)

Header cố định **24 byte**, thứ tự byte **big-endian**:

| Offset | Kích thước | Trường | Giá trị / Ý nghĩa |
|---:|---:|---|---|
| 0 | 4 | `magic` | `ICAM` (`0x49 0x43 0x41 0x4D`) |
| 4 | 1 | `version` | `1` |
| 5 | 1 | `kind` | `1`=Video, `2`=Audio, `3`=Control, `4`=Heartbeat |
| 6 | 1 | `codec` | `0`=None, `1`=H264AnnexB, `2`=HevcAnnexB, `16`=PcmS16Le, `17`=Opus, `32`=JsonUtf8 |
| 7 | 1 | `flags` | `0x01`=KEYFRAME, `0x02`=CONFIG, `0x04`=EOS |
| 8 | 4 | `sequence` | Số thứ tự gói tăng dần |
| 12 | 8 | `pts_us` | Timestamp micro-giây |
| 20 | 4 | `payload_len` | Độ dài payload (tối đa 16 MiB) |

Vector chuẩn kiểm thử chéo giữa Swift và Rust:

```text
49 43 41 4D 01 01 01 03 00 00 00 2A 00 00 00 00 00 0F 42 40 00 00 04 00
```

## Giao thức USB `usbmuxd` (`crates/icam-core`)

Thay vì phụ thuộc bắt buộc vào `iproxy`, `icam-core` nói chuyện trực tiếp với socket `/var/run/usbmuxd`:

1. Gửi binary header 16 byte (little-endian: `length`, `version = 1`, `message = 8`, `tag`) kèm XML plist `ListDevices`.
2. Đọc danh sách thiết bị (`DeviceID`, `SerialNumber`, `ConnectionType`).
3. Gửi XML plist `Connect` với `DeviceID` và `PortNumber` ở network byte order (`54321` -> `12756`, tức `0x31D4`).
4. Khi `Result.Number == 0`, cùng `UnixStream` đó trở thành luồng TCP thô tới app Icam trên iPhone.

Nếu không mở được socket `usbmuxd` hoặc người dùng chọn `--iproxy`, server có thể kết nối dự phòng tới `127.0.0.1:54321`.

## Thiết kế xuất Video & Audio Linux (`crates/icam-linux`)

- **Video (`V4l2FfmpegSink`)**: Ghi thẳng luồng H.264/HEVC Annex-B vào stdin của tiến trình con `ffmpeg` (`-fflags nobuffer -flags low_delay -f h264 -i pipe:0`). Hỗ trợ xuất đa đầu ra:
  1. Webcam ảo `v4l2loopback` (`-f v4l2 -pix_fmt yuv420p <device>`).
  2. Luồng xem trước trực tiếp RGBA cố định kích thước vào `pipe:1` (`-vf scale=W:H:force_original_aspect_ratio=decrease,pad=W:H:(ow-iw)/2:(oh-ih)/2:color=black -r FPS -f rawvideo -pix_fmt rgba pipe:1`), đọc trên luồng riêng `icam-preview-reader` vào `PreviewFrameSlot` (chỉ giữ khung mới nhất để tránh tích tụ RAM). Khi máy chưa nạp `v4l2loopback` nhưng có `ffmpeg`, có thể chạy chế độ chỉ xem trước (`V4l2Config::preview_only`).
  Cách này tránh xung đột phiên bản `libavcodec.so` giữa Ubuntu CI và CachyOS/Arch.
- **Audio (`PipeWireMicSink`)**: Tạo cặp `module-null-sink` (`icam_mic_sink`) và `module-remap-source` (`Icam_Microphone`) qua `pactl`, rồi đẩy RAW PCM 48kHz mono S16LE bằng `pw-cat` (fallback `pacat`). Khi dừng, `Drop` tự động đóng stream và gọi `pactl unload-module`.

## Luồng phiên và bộ đệm (`crates/icam-core`)

- Gói `hello` từ iPhone được trả lời bằng `hello` và các cài đặt đã chọn (`SessionConfig::initial_controls`), ở mọi lần kết nối lại.
- Hình và tiếng chạy trên hai luồng riêng. Hàng đợi hình đầy thì bỏ tới keyframe kế tiếp và xin keyframe mới.
- Tiếng đi qua `JitterBuffer`: đệm 160 ms với Wi-Fi, 80 ms với USB, phát đều theo nhịp. Đầy thì bỏ gói cũ nhất.
- iPhone im lặng quá 10 giây thì ngắt và kết nối lại.
- Lỗi mở micro ảo được ghi vào `SessionSnapshot::audio_error` và tự thử lại mỗi 2 giây.

## Thiết kế giao diện (`crates/icam-gui`)

- Dựng bằng `iced 0.14` (wgpu, dự phòng `tiny-skia`), chạy Wayland/X11. Phông Inter và JetBrains Mono nhúng sẵn (giấy phép OFL).
- `state.rs` giữ trạng thái, không phụ thuộc `iced` để unit test chạy headless. `view.rs` dựng bố cục, `theme.rs` giữ màu, icon và kiểu.
- `backend.rs` chạy các việc chặn (mở, đóng phiên, quét thiết bị, kiểm tra máy) trên luồng riêng để giao diện không đơ.
- Xem trước lấy khung RGBA mới nhất từ `PreviewFrameSlot`, và chỉ lấy khung tiếp theo sau khi cửa sổ đã vẽ (`window::frames`). Không dùng `image::allocate`: iced 0.14 chỉ dọn cache ảnh lúc vẽ, nạp GPU khi cửa sổ bị che hoặc thu nhỏ sẽ làm đầy bộ nhớ đồ họa (khoảng 30 MiB/giây). Khung 640x360 dưới 2 MiB nên iced nạp ngay trong lúc vẽ, không nháy.
- Đóng cửa sổ thì dừng phiên và gỡ micro ảo trước khi thoát.

## Thử không cần iPhone

- `python3 tools/fake_iphone.py` phát H.264 và PCM theo giao thức v1 ở `127.0.0.1:54399` (cần `ffmpeg` có `libx264`). Trong `icam-gui` chọn Wi-Fi, nhập địa chỉ đó rồi bấm Kết nối.
- `python3 tools/gpu_mem.py <pid> --seconds 300` in bộ nhớ GPU (DRM `fdinfo`) và RSS theo thời gian. Đo cả lúc cửa sổ đang hiện và lúc bị che hoặc thu nhỏ.
