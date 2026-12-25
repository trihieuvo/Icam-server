use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use icam_linux::DEFAULT_AUDIO_GAIN_PERCENT;
use icam_protocol::{AudioMode, CameraLens, DEFAULT_PORT, StreamOrientation, VideoPreset};
use serde::{Deserialize, Serialize};

use crate::state::ConnectionMode;

const fn default_true() -> bool {
    true
}

const fn default_audio_gain_percent() -> u16 {
    DEFAULT_AUDIO_GAIN_PERCENT
}

/// Cấu hình người dùng của `icam-gui`, lưu tại `$XDG_CONFIG_HOME/icam/config.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub mode: ConnectionMode,
    pub wifi_addr: String,
    pub video_device: String,
    pub selected_lens: CameraLens,
    pub selected_preset: VideoPreset,
    pub audio_enabled: bool,
    pub audio_mode: AudioMode,
    #[serde(default = "default_audio_gain_percent")]
    pub audio_gain_percent: u16,
    pub orientation: StreamOrientation,
    pub mirror_front: bool,
    pub focus_exposure_locked: bool,
    #[serde(default = "default_true")]
    pub preview_enabled: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            mode: ConnectionMode::Usb,
            wifi_addr: format!("192.168.1.50:{DEFAULT_PORT}"),
            video_device: "/dev/video2".to_string(),
            selected_lens: CameraLens::Wide,
            selected_preset: VideoPreset::P1080_30,
            audio_enabled: true,
            audio_mode: AudioMode::Raw,
            audio_gain_percent: DEFAULT_AUDIO_GAIN_PERCENT,
            orientation: StreamOrientation::LandscapeRight,
            mirror_front: false,
            focus_exposure_locked: false,
            preview_enabled: true,
        }
    }
}

/// Trả về đường dẫn lưu cấu hình mặc định theo chuẩn XDG trên Linux.
pub fn default_config_path() -> Option<PathBuf> {
    if let Some(xdg) = env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(xdg).join("icam").join("config.json"));
    }
    env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(|home| {
            PathBuf::from(home)
                .join(".config")
                .join("icam")
                .join("config.json")
        })
}

/// Đọc cấu hình JSON từ đường dẫn chỉ định.
pub fn load_from_path(path: &Path) -> Result<AppConfig, String> {
    let bytes = fs::read(path).map_err(|err| format!("không đọc được file cấu hình: {err}"))?;
    serde_json::from_slice(&bytes).map_err(|err| format!("file cấu hình JSON không hợp lệ: {err}"))
}

/// Ghi cấu hình JSON ra đường dẫn chỉ định (tự tạo thư mục cha nếu chưa có).
pub fn save_to_path(path: &Path, config: &AppConfig) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|err| format!("không tạo được thư mục cấu hình: {err}"))?;
    }
    let json = serde_json::to_vec_pretty(config)
        .map_err(|err| format!("không mã hóa được cấu hình JSON: {err}"))?;
    fs::write(path, json).map_err(|err| format!("không ghi được file cấu hình: {err}"))
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()))
    }

    #[test]
    fn roundtrips_config_json_in_temp_dir() {
        let dir = unique_temp_dir("icam-config-roundtrip");
        let path = dir.join("icam").join("config.json");
        let cfg = AppConfig {
            mode: ConnectionMode::Wifi,
            wifi_addr: "192.168.1.99:54321".to_string(),
            video_device: "/dev/video4".to_string(),
            selected_lens: CameraLens::UltraWide,
            selected_preset: VideoPreset::P1080_60,
            audio_enabled: false,
            audio_mode: AudioMode::VoiceChat,
            audio_gain_percent: 200,
            orientation: StreamOrientation::Portrait,
            mirror_front: true,
            focus_exposure_locked: true,
            preview_enabled: false,
        };

        save_to_path(&path, &cfg).expect("phải lưu được file cấu hình tạm");
        let loaded = load_from_path(&path).expect("phải đọc lại được file cấu hình tạm");
        assert_eq!(loaded, cfg);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_partial_config_with_defaults() {
        let dir = unique_temp_dir("icam-config-partial");
        let path = dir.join("config.json");
        fs::create_dir_all(&dir).expect("tạo thư mục tạm");
        fs::write(&path, br#"{"mode":"wifi","wifi_addr":"10.0.0.8:54321"}"#)
            .expect("ghi JSON rút gọn");

        let loaded = load_from_path(&path).expect("phải đọc được JSON rút gọn");
        assert_eq!(loaded.mode, ConnectionMode::Wifi);
        assert_eq!(loaded.wifi_addr, "10.0.0.8:54321");
        assert_eq!(loaded.selected_lens, CameraLens::Wide);
        assert_eq!(loaded.selected_preset, VideoPreset::P1080_30);
        assert_eq!(loaded.audio_mode, AudioMode::Raw);
        assert_eq!(loaded.audio_gain_percent, DEFAULT_AUDIO_GAIN_PERCENT);
        assert_eq!(loaded.orientation, StreamOrientation::LandscapeRight);
        assert!(loaded.audio_enabled);
        assert!(!loaded.mirror_front);
        assert!(!loaded.focus_exposure_locked);
        assert!(loaded.preview_enabled);

        let _ = fs::remove_dir_all(&dir);
    }
}
