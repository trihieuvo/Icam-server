use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use icam_core::{
    DeviceTransport, DiscoveredDevice, SessionConfig, SessionController, SessionSnapshot,
    SessionState,
};
use icam_linux::{
    AudioGainControl, EnvironmentReport, PreviewFrame, PreviewFrameSlot, probe_environment,
};
use icam_protocol::{
    AudioMode, CameraLens, ControlMessage, DEFAULT_PORT, StreamOrientation, VideoPreset,
};
use serde::{Deserialize, Serialize};

use crate::backend::{Backend, ConnectJob, Event};
use crate::config::{AppConfig, default_config_path, load_from_path, save_to_path};

/// Quá thời gian này không có gói tiếng thì cảnh báo.
const SILENCE_WARNING: Duration = Duration::from_secs(5);

/// Chế độ kết nối được chọn trên giao diện.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionMode {
    Usb,
    Wifi,
}

/// Giai đoạn hiển thị trên giao diện.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Connecting,
    Retrying,
    Live,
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

/// Trạng thái của `icam-gui`, không phụ thuộc thư viện giao diện.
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
    pub dim_screen: bool,
    /// Thông báo ngắn về việc vừa làm không thành.
    pub notice: Option<String>,
    pub scanning: bool,
    pub env_report: EnvironmentReport,
    pub discovered: Vec<DiscoveredDevice>,
    pub snapshot: SessionSnapshot,
    preview_slot: PreviewFrameSlot,
    /// Đã đưa một khung lên giao diện mà cửa sổ chưa vẽ.
    preview_awaiting_draw: bool,
    audio_gain_control: AudioGainControl,
    audio_active_flag: Arc<AtomicBool>,
    config_path: Option<PathBuf>,
    backend: Backend,
    /// `true` từ lúc bấm Kết nối tới lúc bấm Ngắt.
    wanted: bool,
    generation: u64,
    controller: Option<SessionController>,
    ffplay_child: Option<Child>,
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
            dim_screen: false,
            notice: None,
            scanning: false,
            env_report,
            discovered: Vec::new(),
            snapshot: SessionSnapshot::default(),
            preview_slot: PreviewFrameSlot::new(),
            preview_awaiting_draw: false,
            audio_gain_control: AudioGainControl::from_percent(audio_gain_percent),
            audio_active_flag: Arc::new(AtomicBool::new(saved.audio_enabled)),
            config_path,
            backend: Backend::new(),
            wanted: false,
            generation: 0,
            controller: None,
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

    pub fn phase(&self) -> Phase {
        if !self.wanted {
            return Phase::Idle;
        }
        match self.snapshot.state {
            SessionState::Connected => Phase::Live,
            SessionState::Reconnecting => Phase::Retrying,
            _ => Phase::Connecting,
        }
    }

    /// Đang chạy mà đã lâu không nhận được gói tiếng nào.
    pub fn audio_silent(&self, now: Instant) -> bool {
        if self.phase() != Phase::Live || !self.audio_enabled {
            return false;
        }
        self.snapshot
            .audio_last_at
            .or(self.snapshot.connected_at)
            .is_some_and(|last| now.saturating_duration_since(last) > SILENCE_WARNING)
    }

    /// Nhận kết quả từ luồng nền và chụp số liệu mới nhất.
    pub fn poll(&mut self) {
        while let Some(event) = self.backend.try_event() {
            match event {
                Event::Started {
                    generation,
                    controller,
                    notice,
                } => {
                    if self.wanted && generation == self.generation {
                        // Người dùng có thể đã đổi cài đặt trong lúc đang mở phiên.
                        controller.set_initial_controls(self.desired_controls());
                        self.controller = Some(controller);
                        self.notice = notice;
                    }
                }
                Event::Scanned(devices) => self.apply_scan(devices),
                Event::Probed(report) => self.apply_environment(*report),
            }
        }
        if let Some(controller) = &self.controller {
            self.snapshot = controller.snapshot();
        }
    }

    pub fn refresh_environment(&mut self) {
        self.backend.probe();
    }

    fn apply_environment(&mut self, report: EnvironmentReport) {
        self.env_report = report;
        let missing_current = !self.env_report.video_devices.is_empty()
            && !self.env_report.video_devices.contains(&self.video_device);
        if let Some(default_dev) = missing_current
            .then(|| self.env_report.default_video_device())
            .flatten()
        {
            self.video_device = default_dev;
            self.persist_config();
        }
    }

    pub fn scan_devices(&mut self) {
        if !self.scanning {
            self.scanning = true;
            self.notice = None;
            self.backend.scan();
        }
    }

    fn apply_scan(&mut self, devices: Vec<DiscoveredDevice>) {
        self.scanning = false;
        if devices.is_empty() {
            self.notice = Some(
                "Chưa tìm thấy iPhone. Mở app Icam rồi cắm cáp hoặc dùng chung Wi-Fi.".to_string(),
            );
        } else if let Some(first_wifi) = devices
            .iter()
            .find(|dev| dev.transport == DeviceTransport::Wifi)
        {
            self.wifi_addr = format!("{}:{}", first_wifi.address, first_wifi.port);
            self.persist_config();
        }
        self.discovered = devices;
    }

    pub fn select_discovered(&mut self, index: usize) {
        let Some(dev) = self.discovered.get(index) else {
            return;
        };
        match dev.transport {
            DeviceTransport::Usb => self.mode = ConnectionMode::Usb,
            DeviceTransport::Wifi => {
                self.mode = ConnectionMode::Wifi;
                self.wifi_addr = format!("{}:{}", dev.address, dev.port);
            }
        }
        self.persist_config();
    }

    /// Đổi cách kết nối; đang kết nối thì nối lại theo cách mới.
    pub fn set_mode(&mut self, mode: ConnectionMode) {
        self.mode = mode;
        self.persist_config();
        if self.wanted {
            self.connect();
        }
    }

    pub fn set_wifi_addr(&mut self, text: &str) {
        self.wifi_addr = sanitize_wifi_addr(text);
        self.persist_config();
    }

    pub fn set_video_device(&mut self, device: String) {
        self.video_device = device;
        self.persist_config();
        if self.wanted {
            self.connect();
        }
    }

    pub fn toggle_connection(&mut self) {
        if self.wanted {
            self.disconnect();
        } else {
            self.connect();
        }
    }

    /// Cài đặt phải gửi sang iPhone mỗi khi kết nối được.
    pub fn desired_controls(&self) -> Vec<ControlMessage> {
        let mut controls = vec![
            ControlMessage::set_audio(self.audio_enabled, self.audio_mode),
            ControlMessage::set_video_preset(self.selected_preset),
            ControlMessage::set_camera_options(
                Some(self.selected_lens),
                Some(self.focus_exposure_locked),
                Some(self.mirror_front),
                Some(self.orientation),
            ),
        ];
        if self.dim_screen {
            controls.push(ControlMessage::set_dim_screen(true));
        }
        controls
    }

    pub fn connect(&mut self) {
        self.stop_session();
        self.wanted = true;
        self.generation += 1;
        self.notice = None;

        let mut config = match self.mode {
            ConnectionMode::Usb => SessionConfig::usb(None, DEFAULT_PORT, true),
            ConnectionMode::Wifi => SessionConfig::wifi(self.wifi_addr.clone()),
        };
        config.initial_controls = self.desired_controls();

        self.audio_active_flag
            .store(self.audio_enabled, Ordering::Relaxed);
        self.audio_gain_control.set_percent(self.audio_gain_percent);
        // Mỗi phiên một khe riêng để khung hình cũ không lọt sang.
        self.preview_slot = PreviewFrameSlot::new();

        self.backend.start(
            self.generation,
            ConnectJob {
                config,
                video_device: self
                    .env_report
                    .video_ready()
                    .then(|| self.video_device.clone()),
                preview: self.preview_enabled.then(|| self.preview_slot.clone()),
                ffmpeg: self.env_report.has_ffmpeg(),
                audio_ready: self.env_report.audio_ready(),
                audio_gain: self.audio_gain_control.clone(),
                audio_active: Arc::clone(&self.audio_active_flag),
            },
        );
    }

    /// Bỏ phiên hiện tại mà không chờ luồng nền dọn xong.
    fn stop_session(&mut self) {
        self.close_external_ffplay();
        if let Some(controller) = self.controller.take() {
            controller.stop();
        }
        self.preview_slot.clear();
        self.snapshot = SessionSnapshot::default();
    }

    pub fn disconnect(&mut self) {
        self.stop_session();
        if self.wanted {
            self.wanted = false;
            self.backend.stop();
        }
        self.notice = None;
    }

    /// Đóng hẳn trước khi thoát, chờ gỡ xong micro ảo.
    pub fn shutdown(&mut self) {
        self.stop_session();
        self.backend.shutdown();
    }

    pub fn toggle_preview(&mut self) {
        self.preview_enabled = !self.preview_enabled;
        self.persist_config();
        if self.wanted {
            self.connect();
        }
    }

    /// Lấy khung mới nhất để hiện. Mỗi lần chỉ một khung cho tới khi cửa sổ vẽ xong,
    /// nên cửa sổ bị che hoặc thu nhỏ thì không nạp thêm khung nào.
    pub fn take_pending_preview_frame(&mut self) -> Option<PreviewFrame> {
        if self.preview_awaiting_draw {
            return None;
        }
        let frame = self.preview_slot.take_latest()?;
        self.preview_awaiting_draw = true;
        Some(frame)
    }

    pub fn awaiting_preview_draw(&self) -> bool {
        self.preview_awaiting_draw
    }

    /// Cửa sổ vừa được vẽ.
    pub fn preview_drawn(&mut self) {
        self.preview_awaiting_draw = false;
    }

    pub fn is_ffplay_running(&mut self) -> bool {
        let Some(child) = self.ffplay_child.as_mut() else {
            return false;
        };
        if matches!(child.try_wait(), Ok(None)) {
            true
        } else {
            self.ffplay_child = None;
            false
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
        } else {
            self.open_external_ffplay();
        }
    }

    pub fn open_external_ffplay(&mut self) {
        self.close_external_ffplay();
        let device = self.video_device.trim().to_string();
        if device.is_empty() || !self.env_report.video_ready() {
            self.notice =
                Some("Cần có camera ảo (v4l2loopback) mới mở được cửa sổ riêng.".to_string());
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
                self.notice = Some(format!(
                    "Đóng cửa sổ riêng trước khi dùng {device} trên trình duyệt hoặc OBS."
                ));
            }
            Err(err) => self.notice = Some(format!("Không mở được ffplay: {err}")),
        }
    }

    pub fn set_lens(&mut self, lens: CameraLens) {
        self.selected_lens = lens;
        self.apply_setting(ControlMessage::set_lens(lens));
    }

    pub fn set_preset(&mut self, preset: VideoPreset) {
        self.selected_preset = preset;
        self.apply_setting(ControlMessage::set_video_preset(preset));
    }

    pub fn set_audio_mode(&mut self, mode: AudioMode) {
        self.audio_mode = mode;
        self.apply_setting(ControlMessage::set_audio(self.audio_enabled, mode));
    }

    pub fn toggle_audio(&mut self) {
        self.audio_enabled = !self.audio_enabled;
        self.audio_active_flag
            .store(self.audio_enabled, Ordering::Relaxed);
        self.apply_setting(ControlMessage::set_audio(
            self.audio_enabled,
            self.audio_mode,
        ));
    }

    /// Tắt rồi bật lại micro trên iPhone khi không thấy tiếng.
    pub fn restart_audio(&mut self) {
        self.send(ControlMessage::set_audio(false, self.audio_mode));
        self.send(ControlMessage::set_audio(true, self.audio_mode));
    }

    pub fn set_audio_gain_percent(&mut self, percent: u16) {
        let clamped = percent.clamp(50, 400);
        self.audio_gain_percent = clamped;
        self.audio_gain_control.set_percent(clamped);
        self.persist_config();
    }

    pub fn set_orientation(&mut self, orientation: StreamOrientation) {
        self.orientation = orientation;
        self.apply_setting(ControlMessage::set_camera_options(
            None,
            None,
            None,
            Some(orientation),
        ));
    }

    pub fn toggle_mirror_front(&mut self) {
        self.mirror_front = !self.mirror_front;
        self.apply_setting(ControlMessage::set_camera_options(
            None,
            None,
            Some(self.mirror_front),
            None,
        ));
    }

    pub fn toggle_focus_exposure_locked(&mut self) {
        self.focus_exposure_locked = !self.focus_exposure_locked;
        self.apply_setting(ControlMessage::set_camera_options(
            None,
            Some(self.focus_exposure_locked),
            None,
            None,
        ));
    }

    pub fn toggle_dim_screen(&mut self) {
        self.dim_screen = !self.dim_screen;
        self.apply_setting(ControlMessage::set_dim_screen(self.dim_screen));
    }

    pub fn request_keyframe(&mut self) {
        self.send(ControlMessage::RequestKeyframe);
    }

    fn apply_setting(&mut self, message: ControlMessage) {
        self.persist_config();
        if let Some(controller) = &self.controller {
            controller.set_initial_controls(self.desired_controls());
        }
        self.send(message);
    }

    /// Chưa kết nối thì thôi: cài đặt sẽ được gửi lúc kết nối.
    fn send(&mut self, message: ControlMessage) {
        if let Some(controller) = &self.controller {
            let _ = controller.send_control(message);
        }
    }
}

impl Drop for GuiState {
    fn drop(&mut self) {
        self.shutdown();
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

/// Đổi biên độ đỉnh `0.0..=1.0` sang mức trên thanh đo (thang dB, -48 dB là đáy).
pub fn audio_meter_level(peak: f32) -> f32 {
    if peak.is_nan() || peak <= 0.0 {
        0.0
    } else {
        ((20.0 * peak.log10() + 48.0) / 48.0).clamp(0.0, 1.0)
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
    fn formats_bytes_and_meter_level() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_bytes(2 * 1024 * 1024), "2.00 MB");
        assert_eq!(audio_meter_level(-0.2), 0.0);
        assert_eq!(audio_meter_level(f32::NAN), 0.0);
        assert_eq!(audio_meter_level(1.8), 1.0);
        assert!((audio_meter_level(0.063) - 0.5).abs() < 0.01);
    }

    #[test]
    fn sanitizes_wifi_address() {
        assert_eq!(
            sanitize_wifi_addr("  192.168.1.50:54321\n!@# "),
            "192.168.1.50:54321"
        );
        assert_eq!(sanitize_wifi_addr("[fe80::1]:54321"), "[fe80::1]:54321");

        let mut state = GuiState::with_config_path(Some("10.0.0.1".to_string()), None);
        state.set_wifi_addr("10.0.0.2:54321$ ");
        assert_eq!(state.wifi_addr, "10.0.0.2:54321");
    }

    #[test]
    fn settings_chosen_before_connecting_are_queued_for_the_iphone() {
        let mut state = GuiState::with_config_path(None, None);
        state.set_lens(CameraLens::UltraWide);
        state.set_audio_mode(AudioMode::VoiceChat);
        state.toggle_audio();
        let controls = state.desired_controls();
        assert!(controls.contains(&ControlMessage::set_audio(false, AudioMode::VoiceChat)));
        assert!(controls.contains(&ControlMessage::set_camera_options(
            Some(CameraLens::UltraWide),
            Some(false),
            Some(false),
            Some(StreamOrientation::LandscapeRight),
        )));
    }

    #[test]
    fn updates_local_preferences_and_persists_config() {
        let cfg_path = temp_config_file("config.json");
        let cfg_dir = cfg_path.parent().expect("parent").to_path_buf();
        let mut state =
            GuiState::with_config_path(Some("10.0.0.5:54321".to_string()), Some(cfg_path.clone()));
        assert_eq!(state.wifi_addr, "10.0.0.5:54321");
        assert_eq!(state.phase(), Phase::Idle);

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

        let reloaded = load_from_path(&cfg_path).expect("phải đọc lại config đã tự lưu");
        assert_eq!(reloaded, state.to_config());
        assert!(!reloaded.preview_enabled);

        let _ = fs::remove_dir_all(&cfg_dir);
    }

    #[test]
    fn disconnect_drops_pending_preview_frames() {
        let mut state = GuiState::with_config_path(None, None);
        assert_eq!(state.take_pending_preview_frame(), None);
        state.preview_slot.update(PreviewFrame {
            width: 2,
            height: 1,
            rgba: vec![9; 8],
            sequence: 8,
        });
        state.disconnect();
        assert_eq!(state.take_pending_preview_frame(), None);
    }

    fn frame(sequence: u64) -> PreviewFrame {
        PreviewFrame {
            width: 2,
            height: 1,
            rgba: vec![0; 8],
            sequence,
        }
    }

    #[test]
    fn hidden_window_takes_only_one_preview_frame() {
        let mut state = GuiState::with_config_path(None, None);
        state.preview_slot.update(frame(1));
        assert!(state.take_pending_preview_frame().is_some());
        assert!(state.awaiting_preview_draw());

        // Cửa sổ không được vẽ: khung mới chỉ ghi đè trong khe, không lấy ra.
        for sequence in 2..=500 {
            state.preview_slot.update(frame(sequence));
            assert_eq!(state.take_pending_preview_frame(), None);
        }

        state.preview_drawn();
        assert_eq!(
            state.take_pending_preview_frame().map(|f| f.sequence),
            Some(500)
        );
    }

    #[test]
    fn preview_keeps_pace_while_window_is_drawn() {
        let mut state = GuiState::with_config_path(None, None);
        // Nhịp rỗng không được giữ chỗ.
        assert_eq!(state.take_pending_preview_frame(), None);
        assert!(!state.awaiting_preview_draw());

        for sequence in 1..=10 {
            state.preview_slot.update(frame(sequence));
            assert_eq!(
                state.take_pending_preview_frame().map(|f| f.sequence),
                Some(sequence)
            );
            state.preview_drawn();
        }
    }

    #[test]
    fn preview_frame_is_small_enough_to_upload_while_drawing() {
        // iced nạp ngay trong lúc vẽ nếu ảnh dưới 2 MiB; lớn hơn sẽ nạp nền và nháy.
        assert!(icam_linux::PreviewConfig::default().frame_byte_len() < 2 * 1024 * 1024);
    }

    #[test]
    fn toggle_preview_persists_when_idle() {
        let cfg_path = temp_config_file("preview-config.json");
        let cfg_dir = cfg_path.parent().expect("parent").to_path_buf();
        let mut state = GuiState::with_config_path(None, Some(cfg_path.clone()));
        assert!(state.preview_enabled);

        state.toggle_preview();
        let reloaded = load_from_path(&cfg_path).expect("phải đọc lại config sau khi tắt preview");
        assert!(!reloaded.preview_enabled);
        state.toggle_preview();
        assert!(state.preview_enabled);

        let _ = fs::remove_dir_all(&cfg_dir);
    }

    #[test]
    fn ffplay_lifecycle_defaults_to_stopped() {
        let mut state = GuiState::with_config_path(None, None);
        assert!(!state.is_ffplay_running());
        assert!(!state.close_external_ffplay());
    }
}
