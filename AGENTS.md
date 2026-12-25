# AGENTS.md

## Quy tắc chung cho repo `Icam-server`

- **KHÔNG chạy `cargo build`, `cargo check`, `cargo clippy`, `cargo test` kéo `gpui` trên máy yếu này.** Toàn bộ biên dịch, lint, test và đóng gói release chạy trên GitHub Actions (`.github/workflows/ci.yml`).
- Không tự ý cài gói hệ thống bằng `sudo`.
- Workspace Rust dùng `edition = "2024"`, `resolver = "2"`, `unsafe_code = "forbid"`.
- Mọi thay đổi giao thức 24-byte header hoặc `ControlMessage` phải khớp 100% với app iOS tại repo `Icam` (`ios/Icam/Protocol/PacketHeader.swift` và `docs/PROTOCOL.md`).
- Giữ `crates/icam-gui/src/state.rs` không phụ thuộc `gpui` để unit test chạy được trên runner headless.
- Trước khi đẩy code lên nhánh `main` / `dev`: đi qua PR, đảm bảo format đúng chuẩn `rustfmt` mặc định và không có cảnh báo `clippy -D warnings`.

## Cấu trúc crates

- `crates/icam-protocol`: framing 24-byte big-endian + `ControlMessage` JSON.
- `crates/icam-core`: TCP/Wi-Fi, `usbmuxd` thuần Rust, discovery (`avahi-browse` + `usbmuxd`), `StreamSession`, `BoundedMediaQueue`, `StreamStats`.
- `crates/icam-linux`: kiểm tra môi trường (`doctor`), `V4l2FfmpegSink`, `PipeWireMicSink`.
- `crates/icam-cli`: binary `icam-server`.
- `crates/icam-gui`: binary `icam-gui` (GPUI `0.3.0` + `gpui_platform 0.3.0`).
