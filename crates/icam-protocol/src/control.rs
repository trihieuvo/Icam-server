use serde::{Deserialize, Serialize};

use crate::header::{PROTOCOL_VERSION, ProtocolError};

/// Tên codec âm thanh mặc định cho giai đoạn 1 (RAW PCM 48kHz mono).
pub const DEFAULT_AUDIO_CODEC: &str = "pcm_s16le";

/// Tần số lấy mẫu âm thanh mặc định (Hz).
pub const DEFAULT_AUDIO_SAMPLE_RATE: u32 = 48_000;

/// Ống kính camera iPhone (khớp `CameraLens` trong app iOS `Icam`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraLens {
    UltraWide,
    Wide,
    Telephoto,
    Front,
}

impl CameraLens {
    pub const ALL: [Self; 4] = [Self::UltraWide, Self::Wide, Self::Telephoto, Self::Front];

    pub const fn label(self) -> &'static str {
        match self {
            Self::UltraWide => "0.5x",
            Self::Wide => "1x",
            Self::Telephoto => "Tele",
            Self::Front => "Front",
        }
    }
}

/// Cấu hình độ phân giải và FPS chuẩn (khớp `VideoPreset` trên iOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VideoPreset {
    #[serde(rename = "720p30")]
    P720_30,
    #[serde(rename = "1080p30")]
    P1080_30,
    #[serde(rename = "1080p60")]
    P1080_60,
}

impl VideoPreset {
    pub const ALL: [Self; 3] = [Self::P720_30, Self::P1080_30, Self::P1080_60];

    pub const fn label(self) -> &'static str {
        match self {
            Self::P720_30 => "720p30",
            Self::P1080_30 => "1080p30",
            Self::P1080_60 => "1080p60",
        }
    }

    pub const fn default_bitrate_bps(self) -> u32 {
        match self {
            Self::P720_30 => 4_000_000,
            Self::P1080_30 => 6_000_000,
            Self::P1080_60 => 10_000_000,
        }
    }
}

/// Chế độ thu âm trên iPhone (khớp `AudioMode` trên iOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioMode {
    Raw,
    VoiceChat,
}

impl AudioMode {
    pub const ALL: [Self; 2] = [Self::Raw, Self::VoiceChat];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Raw => "RAW 48kHz",
            Self::VoiceChat => "Voice Chat",
        }
    }
}

/// Hướng khung hình video (khớp `StreamOrientation` trên iOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamOrientation {
    LandscapeRight,
    LandscapeLeft,
    Portrait,
}

impl StreamOrientation {
    pub const ALL: [Self; 3] = [Self::LandscapeRight, Self::LandscapeLeft, Self::Portrait];

    pub const fn label(self) -> &'static str {
        match self {
            Self::LandscapeRight => "Ngang phải",
            Self::LandscapeLeft => "Ngang trái",
            Self::Portrait => "Dọc",
        }
    }
}

fn default_protocol_version() -> u8 {
    PROTOCOL_VERSION
}

fn default_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

fn default_lens() -> CameraLens {
    CameraLens::Wide
}

fn default_preset() -> VideoPreset {
    VideoPreset::P1080_30
}

fn default_bitrate_bps() -> u32 {
    6_000_000
}

fn default_audio_mode() -> AudioMode {
    AudioMode::Raw
}

fn default_sample_rate() -> u32 {
    DEFAULT_AUDIO_SAMPLE_RATE
}

fn default_channels() -> u8 {
    1
}

fn default_orientation() -> StreamOrientation {
    StreamOrientation::LandscapeRight
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloPayload {
    pub device_name: String,
    #[serde(default = "default_protocol_version")]
    pub protocol_version: u8,
    #[serde(default = "default_app_version")]
    pub app_version: String,
    #[serde(default)]
    pub available_lenses: Vec<CameraLens>,
    #[serde(default = "default_lens")]
    pub active_lens: CameraLens,
    #[serde(default = "default_preset")]
    pub preset: VideoPreset,
    #[serde(default = "default_bitrate_bps")]
    pub bitrate_bps: u32,
    #[serde(default)]
    pub audio_enabled: bool,
    #[serde(default = "default_audio_mode")]
    pub audio_mode: AudioMode,
    #[serde(default = "default_sample_rate")]
    pub audio_sample_rate: u32,
    #[serde(default = "default_channels")]
    pub audio_channels: u8,
    #[serde(default = "default_orientation")]
    pub orientation: StreamOrientation,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetCameraPayload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lens: Option<CameraLens>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus_exposure_locked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mirror_front: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orientation: Option<StreamOrientation>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetVideoPayload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<VideoPreset>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bitrate_bps: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetAudioPayload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<AudioMode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetDimScreenPayload {
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusPayload {
    #[serde(default = "default_lens")]
    pub active_lens: CameraLens,
    #[serde(default = "default_preset")]
    pub preset: VideoPreset,
    #[serde(default)]
    pub fps: f64,
    #[serde(default = "default_bitrate_bps")]
    pub bitrate_bps: u32,
    #[serde(default)]
    pub audio_enabled: bool,
    #[serde(default = "default_audio_mode")]
    pub audio_mode: AudioMode,
    #[serde(default)]
    pub dim_screen: bool,
    #[serde(default)]
    pub focus_exposure_locked: bool,
    #[serde(default = "default_orientation")]
    pub orientation: StreamOrientation,
    #[serde(default)]
    pub dropped_frames: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battery_percent: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermal_state: Option<String>,
}

/// Thông điệp điều khiển JSON UTF-8 trao đổi giữa `Icam-server` và app iOS `Icam`.
/// Định dạng JSON khớp 100% với `ControlMessage.swift`:
/// `{"type":"<name>","payload":{...}}` (riêng `request_keyframe` không có `payload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum ControlMessage {
    Hello(HelloPayload),
    SetCamera(SetCameraPayload),
    SetVideo(SetVideoPayload),
    SetAudio(SetAudioPayload),
    SetDimScreen(SetDimScreenPayload),
    RequestKeyframe,
    Status(StatusPayload),
}

impl ControlMessage {
    pub fn hello(device_name: impl Into<String>) -> Self {
        Self::Hello(HelloPayload {
            device_name: device_name.into(),
            protocol_version: PROTOCOL_VERSION,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            available_lenses: Vec::new(),
            active_lens: CameraLens::Wide,
            preset: VideoPreset::P1080_30,
            bitrate_bps: VideoPreset::P1080_30.default_bitrate_bps(),
            audio_enabled: true,
            audio_mode: AudioMode::Raw,
            audio_sample_rate: DEFAULT_AUDIO_SAMPLE_RATE,
            audio_channels: 1,
            orientation: StreamOrientation::LandscapeRight,
        })
    }

    pub fn set_lens(lens: CameraLens) -> Self {
        Self::set_camera_options(Some(lens), None, None, None)
    }

    pub fn set_camera_options(
        lens: Option<CameraLens>,
        focus_exposure_locked: Option<bool>,
        mirror_front: Option<bool>,
        orientation: Option<StreamOrientation>,
    ) -> Self {
        Self::SetCamera(SetCameraPayload {
            lens,
            focus_exposure_locked,
            mirror_front,
            orientation,
        })
    }

    pub fn set_video_preset(preset: VideoPreset) -> Self {
        Self::SetVideo(SetVideoPayload {
            preset: Some(preset),
            bitrate_bps: Some(preset.default_bitrate_bps()),
        })
    }

    pub fn set_audio(enabled: bool, mode: AudioMode) -> Self {
        Self::SetAudio(SetAudioPayload {
            enabled: Some(enabled),
            mode: Some(mode),
        })
    }

    pub fn set_audio_default(enabled: bool) -> Self {
        Self::set_audio(enabled, AudioMode::Raw)
    }

    pub fn set_dim_screen(enabled: bool) -> Self {
        Self::SetDimScreen(SetDimScreenPayload { enabled })
    }

    pub fn to_json_bytes(&self) -> Result<Vec<u8>, ProtocolError> {
        serde_json::to_vec(self).map_err(|err| ProtocolError::InvalidJson(err.to_string()))
    }

    pub fn from_json_bytes(bytes: &[u8]) -> Result<Self, ProtocolError> {
        serde_json::from_slice(bytes).map_err(|err| ProtocolError::InvalidJson(err.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_all_control_messages() {
        let messages = vec![
            ControlMessage::hello("icam-server-linux"),
            ControlMessage::set_lens(CameraLens::UltraWide),
            ControlMessage::set_video_preset(VideoPreset::P1080_60),
            ControlMessage::set_audio_default(true),
            ControlMessage::set_dim_screen(true),
            ControlMessage::RequestKeyframe,
            ControlMessage::Status(StatusPayload {
                active_lens: CameraLens::Telephoto,
                preset: VideoPreset::P1080_30,
                fps: 30.0,
                bitrate_bps: 6_000_000,
                audio_enabled: true,
                audio_mode: AudioMode::Raw,
                dim_screen: false,
                focus_exposure_locked: false,
                orientation: StreamOrientation::LandscapeRight,
                dropped_frames: 0,
                battery_percent: Some(85),
                thermal_state: Some("nominal".to_string()),
            }),
        ];

        for msg in messages {
            let bytes = msg.to_json_bytes().expect("phải serialize JSON thành công");
            let parsed =
                ControlMessage::from_json_bytes(&bytes).expect("phải parse JSON thành công");
            assert_eq!(parsed, msg);
        }
    }

    #[test]
    fn matches_ios_json_wire_format() {
        let raw_kf = ControlMessage::RequestKeyframe
            .to_json_bytes()
            .expect("serialize request_keyframe");
        assert_eq!(
            String::from_utf8(raw_kf).expect("utf-8"),
            r#"{"type":"request_keyframe"}"#
        );

        let raw_lens = ControlMessage::set_lens(CameraLens::Telephoto)
            .to_json_bytes()
            .expect("serialize set_camera");
        assert_eq!(
            String::from_utf8(raw_lens).expect("utf-8"),
            r#"{"type":"set_camera","payload":{"lens":"telephoto"}}"#
        );

        let ios_hello = br#"{"type":"hello","payload":{"device_name":"iPhone 17","protocol_version":1,"app_version":"0.1.0","available_lenses":["ultra_wide","wide","telephoto","front"],"active_lens":"wide","preset":"1080p60","bitrate_bps":10000000,"audio_enabled":true,"audio_mode":"raw","audio_sample_rate":48000,"audio_channels":1,"orientation":"landscape_right"}}"#;
        let parsed = ControlMessage::from_json_bytes(ios_hello).expect("parse iOS hello");
        assert!(matches!(parsed, ControlMessage::Hello(p) if p.device_name == "iPhone 17"));
    }

    #[test]
    fn status_payload_handles_optional_battery_and_thermal() {
        let minimal_json = br#"{"type":"status","payload":{"active_lens":"wide","preset":"1080p30","fps":29.97,"bitrate_bps":6000000,"audio_enabled":true,"audio_mode":"raw","dim_screen":false,"focus_exposure_locked":false,"orientation":"landscape_right","dropped_frames":1}}"#;
        let parsed = ControlMessage::from_json_bytes(minimal_json).expect("parse minimal status");
        let ControlMessage::Status(status) = parsed else {
            panic!("phải là ControlMessage::Status");
        };
        assert_eq!(status.battery_percent, None);
        assert_eq!(status.thermal_state, None);

        let reencoded = String::from_utf8(
            ControlMessage::Status(status)
                .to_json_bytes()
                .expect("serialize minimal status"),
        )
        .expect("utf-8");
        assert!(!reencoded.contains("battery_percent"));
        assert!(!reencoded.contains("thermal_state"));

        let full_json = br#"{"type":"status","payload":{"active_lens":"wide","preset":"1080p30","fps":30.0,"bitrate_bps":6000000,"audio_enabled":true,"audio_mode":"voice_chat","dim_screen":true,"focus_exposure_locked":true,"orientation":"portrait","dropped_frames":0,"battery_percent":74,"thermal_state":"fair"}}"#;
        let full = ControlMessage::from_json_bytes(full_json).expect("parse full status");
        let ControlMessage::Status(full_status) = full else {
            panic!("phải là ControlMessage::Status");
        };
        assert_eq!(full_status.battery_percent, Some(74));
        assert_eq!(full_status.thermal_state.as_deref(), Some("fair"));
    }

    #[test]
    fn helper_builders_encode_expected_fields() {
        let audio = ControlMessage::set_audio(false, AudioMode::VoiceChat)
            .to_json_bytes()
            .expect("serialize set_audio");
        assert_eq!(
            String::from_utf8(audio).expect("utf-8"),
            r#"{"type":"set_audio","payload":{"enabled":false,"mode":"voice_chat"}}"#
        );

        let cam = ControlMessage::set_camera_options(
            Some(CameraLens::Front),
            Some(true),
            Some(true),
            Some(StreamOrientation::Portrait),
        )
        .to_json_bytes()
        .expect("serialize set_camera_options");
        assert_eq!(
            String::from_utf8(cam).expect("utf-8"),
            r#"{"type":"set_camera","payload":{"lens":"front","focus_exposure_locked":true,"mirror_front":true,"orientation":"portrait"}}"#
        );

        let only_orientation = ControlMessage::set_camera_options(
            None,
            None,
            None,
            Some(StreamOrientation::LandscapeLeft),
        )
        .to_json_bytes()
        .expect("serialize orientation only");
        assert_eq!(
            String::from_utf8(only_orientation).expect("utf-8"),
            r#"{"type":"set_camera","payload":{"orientation":"landscape_left"}}"#
        );
    }
}
