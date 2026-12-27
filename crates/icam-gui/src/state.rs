use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use icam_core::{
    AudioSink, DeviceTransport, DiscoveredDevice, NullAudioSink, NullVideoSink, SessionConfig,
    SessionController, SessionSnapshot, SessionState, StreamSession, VideoSink, discover_all,
};
use icam_linux::{
    AudioGainControl, EnvironmentReport, LazyPipeWireMicSink, PipeWireMicConfig, PreviewConfig,
    PreviewFrame, PreviewFrameSlot, V4l2Config, V4l2FfmpegSink, probe_environment,
};
use icam_protocol::{
    AudioMode, CameraLens, ControlMessage, DEFAULT_PORT, StreamOrientation, VideoPreset,
};
use serde::{Deserialize, Serialize};

use crate::config::{AppConfig, default_config_path, load_from_path, save_to_path};

/// Chế độ kết nối được chọn trên giao diện.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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

/// Kiểm tra một ký tự có hợp lệ trong địa chỉ host / IP / port Wi-Fi hay không.
pub const fn is_valid_wifi_addr_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '.' | ':' | '-' | '[' | ']')
}

/// Lọc chuỗi đầu vào chỉ giữ các ký tự hợp lệ cho địa chỉ Wi-Fi.
pub fn sanitize_wifi_addr(input: &str) -> String {
    input
        .chars()
        .filter(|&ch| is_valid_wifi_addr_char(ch))
        .collect()
}

/// Trạng thái thuần Rust cho giao diện `icam-gui` (tách khỏi `gpui` để unit test headless).
pub struct GuiState {
    pub mode: ConnectionMode,
    pub wifi_addr: String,
    pub video_device: String,
    pub selected_lens: CameraLens,
    pub selected_preset: VideoPreset,
    pub audio_enabled: bool,
    pub audio_mode: AudioMode,
    pub audio_gain_percent: u16,
    pub orientation: StreamOrientation,
    pub mirror_front: bool,
    pub focus_exposure_locked: bool,
    pub preview_enabled: bool,
    pub preview_frames_received: u64,
    pub dim_screen: bool,
    pub note: String,
    pub env_report: EnvironmentReport,
    pub discovered: Vec<DiscoveredDevice>,
    pub snapshot: SessionSnapshot,
    preview_slot: PreviewFrameSlot,
    audio_gain_control: AudioGainControl,
    audio_active_flag: Arc<AtomicBool>,
    config_path: Option<PathBuf>,
    controller: Option<SessionController>,
    worker: Option<JoinHandle<()>>,
    ffplay_child: Option<Child>,
}

/// Ghi chú trạng thái: nếu chưa nạp `v4l2loopback` thì chỉ cách sửa thay cho `ok_note`.
fn environment_note(report: &EnvironmentReport, ok_note: &str) -> String {
    if report.v4l2loopback_loaded {
        ok_note.to_string()
    } else {
        "Video thiếu: chưa nạp v4l2loopback. Chạy 'sudo modprobe v4l2loopback' theo docs/LINUX_SETUP.md mục 2, rồi bấm Kiểm tra lại."
            .to_string()
    }
}

impl GuiState {
    pub fn new(initial_wifi_addr: Option<String>) -> Self {
        Self::with_config_path(initial_wifi_addr, default_config_path())
    }

    pub fn with_config_path(
        initial_wifi_addr: Option<String>,
        config_path: Option<PathBuf>,
    ) -> Self {
        let env_report = probe_environment();
        let saved = config_path
            .as_deref()
            .and_then(|path| load_from_path(path).ok())
            .unwrap_or_default();

        let video_device = if env_report.video_devices.contains(&saved.video_device) {
            saved.video_device.clone()
        } else {
            env_report
                .default_video_device()
                .unwrap_or_else(|| saved.video_device.clone())
        };

        let wifi_addr = initial_wifi_addr
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(saved.wifi_addr);

        let audio_gain_percent = saved.audio_gain_percent.clamp(50, 400);
        let audio_gain_control = AudioGainControl::from_percent(audio_gain_percent);
        let audio_active_flag = Arc::new(AtomicBool::new(saved.audio_enabled));

        Self {
            mode: saved.mode,
            wifi_addr,
            video_device,
            selected_lens: saved.selected_lens,
            selected_preset: saved.selected_preset,
            audio_enabled: saved.audio_enabled,
            audio_mode: saved.audio_mode,
            audio_gain_percent,
            orientation: saved.orientation,
            mirror_front: saved.mirror_front,
            focus_exposure_locked: saved.focus_exposure_locked,
            preview_enabled: saved.preview_enabled,
            preview_frames_received: 0,
            dim_screen: false,
            note: environment_note(&env_report, "Sẵn sàng kết nối iPhone."),
            env_report,
            discovered: Vec::new(),
            snapshot: SessionSnapshot::default(),
            preview_slot: PreviewFrameSlot::new(),
            audio_gain_control,
            audio_active_flag,
            config_path,
            controller: None,
            worker: None,
            ffplay_child: None,
        }
    }

    pub fn to_config(&self) -> AppConfig {
        AppConfig {
            mode: self.mode,
            wifi_addr: self.wifi_addr.clone(),
            video_device: self.video_device.clone(),
            selected_lens: self.selected_lens,
            selected_preset: self.selected_preset,
            audio_enabled: self.audio_enabled,
            audio_mode: self.audio_mode,
            audio_gain_percent: self.audio_gain_percent,
            orientation: self.orientation,
            mirror_front: self.mirror_front,
            focus_exposure_locked: self.focus_exposure_locked,
            preview_enabled: self.preview_enabled,
        }
    }

    fn persist_config(&self) {
        if let Some(path) = &self.config_path {
            let _ = save_to_path(path, &self.to_config());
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
        let missing_current = !self.env_report.video_devices.is_empty()
            && !self.env_report.video_devices.contains(&self.video_device);
        if let Some(default_dev) = missing_current
            .then(|| self.env_report.default_video_device())
            .flatten()
        {
            self.video_device = default_dev;
            self.persist_config();
        }
        self.note = environment_note(&self.env_report, "Đã cập nhật trạng thái môi trường Linux.");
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
                self.persist_config();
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
        self.persist_config();
    }

    pub fn set_mode(&mut self, mode: ConnectionMode) {
        self.mode = mode;
        self.persist_config();
        self.note = format!("Chế độ kết nối: {}", mode.label());
    }

    pub fn append_wifi_text(&mut self, text: &str) -> bool {
        let clean = sanitize_wifi_addr(text);
        if clean.is_empty() {
            return false;
        }
        self.wifi_addr.push_str(&clean);
        self.persist_config();
        true
    }

    pub fn backspace_wifi_addr(&mut self) -> bool {
        if self.wifi_addr.pop().is_some() {
            self.persist_config();
            true
        } else {
            false
        }
    }

    pub fn clear_wifi_addr(&mut self) {
        if !self.wifi_addr.is_empty() {
            self.wifi_addr.clear();
            self.persist_config();
        }
    }

    pub fn set_video_device(&mut self, device: String) {
        self.video_device = device.clone();
        self.persist_config();
        self.note = format!("Thiết bị video: {device}");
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
        self.preview_slot.clear();
        self.preview_frames_received = 0;

        let mut video_note: Option<String> = None;
        let video_sink: Box<dyn VideoSink> = if self.env_report.video_ready() {
            let cfg = if self.preview_enabled {
                V4l2Config::new(&self.video_device).with_preview(PreviewConfig::default())
            } else {
                V4l2Config::new(&self.video_device)
            };
            let slot = self.preview_enabled.then(|| self.preview_slot.clone());
            match V4l2FfmpegSink::spawn_with_preview(&cfg, slot) {
                Ok(sink) => Box::new(sink),
                Err(err) => {
                    video_note = Some(format!(
                        "Video sink lỗi ({err}), chạy tạm ở chế độ xem số liệu."
                    ));
                    Box::new(NullVideoSink)
                }
            }
        } else if self.env_report.has_ffmpeg() && self.preview_enabled {
            let cfg = V4l2Config::preview_only(PreviewConfig::default());
            match V4l2FfmpegSink::spawn_with_preview(&cfg, Some(self.preview_slot.clone())) {
                Ok(sink) => {
                    video_note =
                        Some("Chưa nạp v4l2loopback — đang chạy chế độ chỉ xem trước.".to_string());
                    Box::new(sink)
                }
                Err(err) => {
                    video_note = Some(format!(
                        "Không mở được chế độ xem trước ({err}), chạy ở chế độ xem số liệu."
                    ));
                    Box::new(NullVideoSink)
                }
            }
        } else {
            video_note =
                Some("Chưa nạp v4l2loopback/ffmpeg — chạy ở chế độ xem số liệu.".to_string());
            Box::new(NullVideoSink)
        };

        let mut audio_note: Option<String> = None;
        self.audio_active_flag
            .store(self.audio_enabled, Ordering::Relaxed);
        self.audio_gain_control.set_percent(self.audio_gain_percent);
        let audio_sink: Box<dyn AudioSink> = if self.env_report.audio_ready() {
            match LazyPipeWireMicSink::new(
                PipeWireMicConfig::default(),
                self.audio_gain_control.clone(),
                Arc::clone(&self.audio_active_flag),
            ) {
                Ok(sink) => Box::new(sink),
                Err(err) => {
                    audio_note = Some(format!(
                        "Không tạo được micro ảo ({err}), tiếp tục không âm thanh."
                    ));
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
        self.note = match (video_note, audio_note) {
            (Some(v), Some(a)) => format!("{v} | {a}"),
            (Some(v), None) => v,
            (None, Some(a)) => a,
            (None, None) => format!("Đang mở phiên {}...", self.mode.label()),
        };
    }

    pub fn disconnect(&mut self) {
        self.close_external_ffplay();
        if let Some(controller) = self.controller.take() {
            controller.stop();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.preview_slot.clear();
        self.snapshot.state = SessionState::Stopped;
        self.note = "Đã ngắt kết nối.".to_string();
    }

    pub fn toggle_preview(&mut self) {
        self.preview_enabled = !self.preview_enabled;
        self.persist_config();
        if self.controller.is_some() {
            self.connect();
        } else {
            let label = if self.preview_enabled {
                "bật"
            } else {
                "tắt"
            };
            self.note = format!("Xem trước trực tiếp: {label} (sẽ áp dụng khi kết nối)");
        }
    }

    pub fn has_pending_preview(&self) -> bool {
        self.preview_slot.has_pending()
    }

    pub fn take_pending_preview_frame(&mut self) -> Option<PreviewFrame> {
        let frame = self.preview_slot.take_latest()?;
        self.preview_frames_received += 1;
        Some(frame)
    }

    pub fn is_ffplay_running(&mut self) -> bool {
        let Some(child) = self.ffplay_child.as_mut() else {
            return false;
        };
        match child.try_wait() {
            Ok(Some(_)) => {
                self.ffplay_child = None;
                false
            }
            Ok(None) => true,
            Err(_) => {
                self.ffplay_child = None;
                false
            }
        }
    }

    pub fn close_external_ffplay(&mut self) -> bool {
        let Some(mut child) = self.ffplay_child.take() else {
            return false;
        };
        let _ = child.kill();
        let _ = child.wait();
        true
    }

    pub fn toggle_external_ffplay(&mut self) {
        if self.is_ffplay_running() {
            self.close_external_ffplay();
            self.note = format!(
                "Đã đóng ffplay (trả lại {} cho trình duyệt/OBS).",
                self.video_device
            );
        } else {
            self.open_external_ffplay();
        }
    }

    pub fn open_external_ffplay(&mut self) {
        self.close_external_ffplay();
        let device = self.video_device.trim().to_string();
        if device.is_empty() {
            self.note = "Chưa chọn thiết bị /dev/video* để mở ffplay.".to_string();
            return;
        }
        if !self.env_report.video_ready() {
            self.note = "Chưa sẵn sàng v4l2loopback/ffmpeg — không thể mở ffplay từ thiết bị ảo."
                .to_string();
            return;
        }
        match Command::new("ffplay")
            .args([
                "-hide_banner",
                "-loglevel",
                "warning",
                "-fflags",
                "nobuffer",
                "-flags",
                "low_delay",
                "-window_title",
                "Icam",
                &device,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => {
                self.ffplay_child = Some(child);
                self.note = format!(
                    "Đã mở ffplay cho {device} (đóng ffplay trước khi bật camera trên trình duyệt/OBS)."
                );
            }
            Err(err) => {
                self.note = format!("Không mở được ffplay: {err}");
            }
        }
    }

    pub fn refresh_snapshot(&mut self) {
        if let Some(controller) = &self.controller {
            self.snapshot = controller.snapshot();
        }
    }

    pub fn set_lens(&mut self, lens: CameraLens) {
        self.selected_lens = lens;
        self.persist_config();
        self.send_or_note(
            ControlMessage::set_lens(lens),
            format!("Ống kính: {}", lens.label()),
        );
    }

    pub fn set_preset(&mut self, preset: VideoPreset) {
        self.selected_preset = preset;
        self.persist_config();
        self.send_or_note(
            ControlMessage::set_video_preset(preset),
            format!("Chất lượng: {}", preset.label()),
        );
    }

    pub fn set_audio_mode(&mut self, mode: AudioMode) {
        self.audio_mode = mode;
        self.persist_config();
        self.send_or_note(
            ControlMessage::set_audio(self.audio_enabled, self.audio_mode),
            format!("Chế độ Micro: {}", mode.label()),
        );
    }

    pub fn toggle_audio(&mut self) {
        self.audio_enabled = !self.audio_enabled;
        self.audio_active_flag
            .store(self.audio_enabled, Ordering::Relaxed);
        self.persist_config();
        let label = if self.audio_enabled { "bật" } else { "tắt" };
        self.send_or_note(
            ControlMessage::set_audio(self.audio_enabled, self.audio_mode),
            format!("Micro {}: {label}", self.audio_mode.label()),
        );
    }

    pub fn set_audio_gain_percent(&mut self, percent: u16) {
        let clamped = percent.clamp(50, 400);
        self.audio_gain_percent = clamped;
        self.audio_gain_control.set_percent(clamped);
        self.persist_config();
        self.note = format!(
            "Khuếch đại Micro: {:.1}x ({clamped}%)",
            f32::from(clamped) / 100.0
        );
    }

    pub fn set_orientation(&mut self, orientation: StreamOrientation) {
        self.orientation = orientation;
        self.persist_config();
        self.send_or_note(
            ControlMessage::set_camera_options(None, None, None, Some(orientation)),
            format!("Hướng xoay: {}", orientation.label()),
        );
    }

    pub fn toggle_mirror_front(&mut self) {
        self.mirror_front = !self.mirror_front;
        self.persist_config();
        let label = if self.mirror_front { "bật" } else { "tắt" };
        self.send_or_note(
            ControlMessage::set_camera_options(None, None, Some(self.mirror_front), None),
            format!("Lật gương camera trước: {label}"),
        );
    }

    pub fn toggle_focus_exposure_locked(&mut self) {
        self.focus_exposure_locked = !self.focus_exposure_locked;
        self.persist_config();
        let label = if self.focus_exposure_locked {
            "đã khóa"
        } else {
            "tự động"
        };
        self.send_or_note(
            ControlMessage::set_camera_options(None, Some(self.focus_exposure_locked), None, None),
            format!("AE/AF: {label}"),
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
        self.close_external_ffplay();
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
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_config_file(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir()
            .join(format!("icam-gui-state-{}-{nanos}", std::process::id()))
            .join(name)
    }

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
    fn sanitizes_and_edits_wifi_address() {
        assert_eq!(
            sanitize_wifi_addr("  192.168.1.50:54321\n!@# "),
            "192.168.1.50:54321"
        );
        assert_eq!(sanitize_wifi_addr("[fe80::1]:54321"), "[fe80::1]:54321");

        let mut state = GuiState::with_config_path(Some("10.0.0.1".to_string()), None);
        assert!(!state.append_wifi_text("   \n"));
        assert!(state.append_wifi_text(":54321$"));
        assert_eq!(state.wifi_addr, "10.0.0.1:54321");
        assert!(state.backspace_wifi_addr());
        assert_eq!(state.wifi_addr, "10.0.0.1:5432");
        state.clear_wifi_addr();
        assert_eq!(state.wifi_addr, "");
        assert!(!state.backspace_wifi_addr());
    }

    #[test]
    fn updates_local_preferences_and_persists_config() {
        let cfg_path = temp_config_file("config.json");
        let cfg_dir = cfg_path.parent().expect("parent").to_path_buf();
        let mut state =
            GuiState::with_config_path(Some("10.0.0.5:54321".to_string()), Some(cfg_path.clone()));
        assert_eq!(state.wifi_addr, "10.0.0.5:54321");
        assert!(!state.is_active());

        state.set_mode(ConnectionMode::Wifi);
        state.set_video_device("/dev/video7".to_string());
        state.set_lens(CameraLens::UltraWide);
        state.set_preset(VideoPreset::P1080_60);
        state.set_audio_mode(AudioMode::VoiceChat);
        state.set_audio_gain_percent(200);
        state.toggle_audio();
        state.set_orientation(StreamOrientation::Portrait);
        state.toggle_mirror_front();
        state.toggle_focus_exposure_locked();
        state.toggle_preview();
        state.toggle_dim_screen();
        state.request_keyframe();

        assert_eq!(state.mode, ConnectionMode::Wifi);
        assert_eq!(state.video_device, "/dev/video7");
        assert_eq!(state.selected_lens, CameraLens::UltraWide);
        assert_eq!(state.selected_preset, VideoPreset::P1080_60);
        assert_eq!(state.audio_mode, AudioMode::VoiceChat);
        assert_eq!(state.audio_gain_percent, 200);
        assert!(!state.audio_enabled);
        assert_eq!(state.orientation, StreamOrientation::Portrait);
        assert!(state.mirror_front);
        assert!(state.focus_exposure_locked);
        assert!(!state.preview_enabled);
        assert!(state.dim_screen);
        assert!(state.note.contains("Keyframe"));

        let reloaded = load_from_path(&cfg_path).expect("phải đọc lại config đã tự lưu");
        assert_eq!(reloaded, state.to_config());
        assert!(!reloaded.preview_enabled);

        let _ = fs::remove_dir_all(&cfg_dir);
    }

    #[test]
    fn tracks_pending_preview_frames_and_clears_on_disconnect() {
        let mut state = GuiState::with_config_path(None, None);
        assert!(!state.has_pending_preview());
        assert_eq!(state.take_pending_preview_frame(), None);
        assert_eq!(state.preview_frames_received, 0);

        state.preview_slot.update(PreviewFrame {
            width: 2,
            height: 1,
            bgra: vec![42; 8],
            sequence: 7,
        });
        assert!(state.has_pending_preview());

        let frame = state
            .take_pending_preview_frame()
            .expect("phải lấy được khung preview");
        assert_eq!(frame.sequence, 7);
        assert_eq!(state.preview_frames_received, 1);
        assert!(!state.has_pending_preview());

        state.preview_slot.update(PreviewFrame {
            width: 2,
            height: 1,
            bgra: vec![9; 8],
            sequence: 8,
        });
        state.disconnect();
        assert!(!state.has_pending_preview());
        assert_eq!(state.take_pending_preview_frame(), None);
        assert_eq!(state.preview_frames_received, 1);
    }

    #[test]
    fn toggle_preview_updates_note_and_persists_when_idle() {
        let cfg_path = temp_config_file("preview-config.json");
        let cfg_dir = cfg_path.parent().expect("parent").to_path_buf();
        let mut state = GuiState::with_config_path(None, Some(cfg_path.clone()));
        assert!(state.preview_enabled);

        state.toggle_preview();
        assert!(!state.preview_enabled);
        assert!(state.note.contains("tắt"));

        let reloaded = load_from_path(&cfg_path).expect("phải đọc lại config sau khi tắt preview");
        assert!(!reloaded.preview_enabled);

        state.toggle_preview();
        assert!(state.preview_enabled);
        assert!(state.note.contains("bật"));

        let _ = fs::remove_dir_all(&cfg_dir);
    }

    #[test]
    fn ffplay_lifecycle_defaults_to_stopped() {
        let mut state = GuiState::with_config_path(None, None);
        assert!(!state.is_ffplay_running());
        assert!(!state.close_external_ffplay());
    }
}
