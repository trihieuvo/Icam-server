use std::thread::JoinHandle;

use icam_core::{
    AudioSink, DeviceTransport, DiscoveredDevice, NullAudioSink, NullVideoSink, SessionConfig,
    SessionController, SessionSnapshot, SessionState, StreamSession, VideoSink, discover_all,
};
use icam_linux::{
    EnvironmentReport, PipeWireMicConfig, PipeWireMicSink, V4l2Config, V4l2FfmpegSink,
    probe_environment,
};
use icam_protocol::{CameraLens, ControlMessage, DEFAULT_PORT, VideoPreset};

/// Chế độ kết nối được chọn trên giao diện.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionMode {
    Usb,
    Wifi,
}

impl ConnectionMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Usb => "USB (usbmuxd)",
            Self::Wifi => "Wi-Fi LAN",
        }
    }
}

/// Trạng thái thuần Rust cho giao diện `icam-gui` (tách khỏi `gpui` để unit test headless).
pub struct GuiState {
    pub mode: ConnectionMode,
    pub wifi_addr: String,
    pub video_device: String,
    pub selected_lens: CameraLens,
    pub selected_preset: VideoPreset,
    pub audio_enabled: bool,
    pub dim_screen: bool,
    pub note: String,
    pub env_report: EnvironmentReport,
    pub discovered: Vec<DiscoveredDevice>,
    pub snapshot: SessionSnapshot,
    controller: Option<SessionController>,
    worker: Option<JoinHandle<()>>,
}

impl GuiState {
    pub fn new(initial_wifi_addr: Option<String>) -> Self {
        let env_report = probe_environment();
        let video_device = env_report
            .default_video_device()
            .unwrap_or_else(|| "/dev/video2".to_string());
        let wifi_addr = initial_wifi_addr
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| format!("192.168.1.50:{DEFAULT_PORT}"));

        Self {
            mode: ConnectionMode::Usb,
            wifi_addr,
            video_device,
            selected_lens: CameraLens::Wide,
            selected_preset: VideoPreset::P1080_30,
            audio_enabled: true,
            dim_screen: false,
            note: "Sẵn sàng kết nối iPhone.".to_string(),
            env_report,
            discovered: Vec::new(),
            snapshot: SessionSnapshot::default(),
            controller: None,
            worker: None,
        }
    }

    pub fn is_active(&self) -> bool {
        self.controller.is_some()
            && !matches!(
                self.snapshot.state,
                SessionState::Idle | SessionState::Stopped
            )
    }

    pub fn refresh_environment(&mut self) {
        self.env_report = probe_environment();
        if let Some(default_dev) = self.env_report.default_video_device() {
            self.video_device = default_dev;
        }
        self.note = "Đã cập nhật trạng thái môi trường Linux.".to_string();
    }

    pub fn scan_devices(&mut self) {
        let devices = discover_all();
        if devices.is_empty() {
            self.note = "Chưa tìm thấy iPhone trên USB hoặc Wi-Fi (_icam._tcp).".to_string();
        } else {
            self.note = format!("Tìm thấy {} thiết bị.", devices.len());
            if let Some(first_wifi) = devices
                .iter()
                .find(|dev| dev.transport == DeviceTransport::Wifi)
            {
                self.wifi_addr = format!("{}:{}", first_wifi.address, first_wifi.port);
            }
        }
        self.discovered = devices;
    }

    pub fn select_discovered(&mut self, index: usize) {
        let Some(dev) = self.discovered.get(index) else {
            return;
        };
        match dev.transport {
            DeviceTransport::Usb => {
                self.mode = ConnectionMode::Usb;
                self.note = format!("Đã chọn USB: {}", dev.name);
            }
            DeviceTransport::Wifi => {
                self.mode = ConnectionMode::Wifi;
                self.wifi_addr = format!("{}:{}", dev.address, dev.port);
                self.note = format!("Đã chọn Wi-Fi: {}", self.wifi_addr);
            }
        }
    }

    pub fn set_mode(&mut self, mode: ConnectionMode) {
        self.mode = mode;
        self.note = format!("Chế độ kết nối: {}", mode.label());
    }

    pub fn toggle_connection(&mut self) {
        if self.controller.is_some() {
            self.disconnect();
        } else {
            self.connect();
        }
    }

    pub fn connect(&mut self) {
        self.disconnect();

        let video_sink: Box<dyn VideoSink> = if self.env_report.video_ready() {
            match V4l2FfmpegSink::spawn(&V4l2Config::new(&self.video_device)) {
                Ok(sink) => Box::new(sink),
                Err(err) => {
                    self.note = format!("Video sink lỗi ({err}), chạy tạm ở chế độ xem số liệu.");
                    Box::new(NullVideoSink)
                }
            }
        } else {
            self.note = "Chưa nạp v4l2loopback/ffmpeg — chạy ở chế độ xem số liệu.".to_string();
            Box::new(NullVideoSink)
        };

        let use_audio = self.audio_enabled && self.env_report.audio_ready();
        let audio_sink: Box<dyn AudioSink> = if use_audio {
            match PipeWireMicSink::spawn(&PipeWireMicConfig::default()) {
                Ok(sink) => Box::new(sink),
                Err(err) => {
                    self.note =
                        format!("Không tạo được micro ảo ({err}), tiếp tục không âm thanh.");
                    Box::new(NullAudioSink)
                }
            }
        } else {
            Box::new(NullAudioSink)
        };

        let config = match self.mode {
            ConnectionMode::Usb => SessionConfig::usb(None, DEFAULT_PORT, true),
            ConnectionMode::Wifi => SessionConfig::wifi(self.wifi_addr.clone()),
        };

        let (controller, worker) = StreamSession::start(config, video_sink, audio_sink);
        self.snapshot = controller.snapshot();
        self.controller = Some(controller);
        self.worker = Some(worker);
        self.note = format!("Đang mở phiên {}...", self.mode.label());
    }

    pub fn disconnect(&mut self) {
        if let Some(controller) = self.controller.take() {
            controller.stop();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.snapshot.state = SessionState::Stopped;
        self.note = "Đã ngắt kết nối.".to_string();
    }

    pub fn refresh_snapshot(&mut self) {
        if let Some(controller) = &self.controller {
            self.snapshot = controller.snapshot();
        }
    }

    pub fn set_lens(&mut self, lens: CameraLens) {
        self.selected_lens = lens;
        self.send_or_note(
            ControlMessage::set_lens(lens),
            format!("Ống kính: {}", lens.label()),
        );
    }

    pub fn set_preset(&mut self, preset: VideoPreset) {
        self.selected_preset = preset;
        self.send_or_note(
            ControlMessage::set_video_preset(preset),
            format!("Chất lượng: {}", preset.label()),
        );
    }

    pub fn toggle_audio(&mut self) {
        self.audio_enabled = !self.audio_enabled;
        let label = if self.audio_enabled { "bật" } else { "tắt" };
        self.send_or_note(
            ControlMessage::set_audio_default(self.audio_enabled),
            format!("Micro RAW 48kHz: {label}"),
        );
    }

    pub fn toggle_dim_screen(&mut self) {
        self.dim_screen = !self.dim_screen;
        let label = if self.dim_screen { "bật" } else { "tắt" };
        self.send_or_note(
            ControlMessage::set_dim_screen(self.dim_screen),
            format!("Dim Screen: {label}"),
        );
    }

    pub fn request_keyframe(&mut self) {
        self.send_or_note(
            ControlMessage::RequestKeyframe,
            "Đã gửi yêu cầu Keyframe.".to_string(),
        );
    }

    fn send_or_note(&mut self, message: ControlMessage, ok_note: String) {
        match &self.controller {
            Some(controller) => match controller.send_control(message) {
                Ok(()) => self.note = ok_note,
                Err(err) => self.note = format!("{ok_note} (chờ kết nối: {err})"),
            },
            None => self.note = format!("{ok_note} (sẽ áp dụng khi kết nối)"),
        }
    }
}

impl Drop for GuiState {
    fn drop(&mut self) {
        if let Some(controller) = self.controller.take() {
            controller.stop();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Định dạng dung lượng byte thành chuỗi gọn (`KB`, `MB`).
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Chuyển mức âm lượng `0.0..=1.0` sang phần trăm làm tròn để vẽ thanh meter.
pub fn audio_bar_fraction(peak: f32) -> f32 {
    if peak.is_nan() {
        0.0
    } else {
        peak.clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_expected_video_presets() {
        assert_eq!(VideoPreset::P720_30.default_bitrate_bps(), 4_000_000);
        assert_eq!(VideoPreset::P1080_30.default_bitrate_bps(), 6_000_000);
        assert_eq!(VideoPreset::P1080_60.default_bitrate_bps(), 10_000_000);
        assert_eq!(
            ControlMessage::set_video_preset(VideoPreset::P1080_60),
            ControlMessage::SetVideo(icam_protocol::SetVideoPayload {
                preset: Some(VideoPreset::P1080_60),
                bitrate_bps: Some(10_000_000),
            })
        );
    }

    #[test]
    fn formats_bytes_and_audio_fraction() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_bytes(2 * 1024 * 1024), "2.00 MB");
        assert_eq!(audio_bar_fraction(-0.2), 0.0);
        assert_eq!(audio_bar_fraction(0.45), 0.45);
        assert_eq!(audio_bar_fraction(1.8), 1.0);
        assert_eq!(audio_bar_fraction(f32::NAN), 0.0);
    }

    #[test]
    fn updates_local_preferences_without_active_session() {
        let mut state = GuiState::new(Some("10.0.0.5:54321".to_string()));
        assert_eq!(state.wifi_addr, "10.0.0.5:54321");
        assert!(!state.is_active());

        state.set_mode(ConnectionMode::Wifi);
        assert_eq!(state.mode, ConnectionMode::Wifi);

        state.set_lens(CameraLens::UltraWide);
        assert_eq!(state.selected_lens, CameraLens::UltraWide);

        state.set_preset(VideoPreset::P1080_60);
        assert_eq!(state.selected_preset, VideoPreset::P1080_60);

        state.toggle_audio();
        assert!(!state.audio_enabled);

        state.toggle_dim_screen();
        assert!(state.dim_screen);

        state.request_keyframe();
        assert!(state.note.contains("Keyframe"));
    }
}
