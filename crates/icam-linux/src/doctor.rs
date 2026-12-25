use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use icam_core::USBMUXD_SOCKET_PATH;

/// Mức độ sẵn sàng của một thành phần môi trường Linux.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckStatus {
    Ok,
    Warning,
    Missing,
}

impl CheckStatus {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Warning => "WARN",
            Self::Missing => "MISS",
        }
    }
}

/// Kết quả kiểm tra một mục trong `icam-server doctor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckItem {
    pub name: String,
    pub status: CheckStatus,
    pub detail: String,
    pub hint: Option<String>,
}

/// Báo cáo tổng thể môi trường Linux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvironmentReport {
    pub checks: Vec<CheckItem>,
    pub video_devices: Vec<String>,
    pub v4l2loopback_loaded: bool,
    pub ffmpeg_available: bool,
    pub pipewire_available: bool,
    pub pactl_available: bool,
    pub pw_cat_available: bool,
    pub pacat_available: bool,
    pub usbmuxd_socket_present: bool,
    pub iproxy_available: bool,
    pub avahi_available: bool,
}

impl EnvironmentReport {
    pub fn has_ffmpeg(&self) -> bool {
        self.ffmpeg_available
    }

    pub fn video_ready(&self) -> bool {
        self.v4l2loopback_loaded && !self.video_devices.is_empty() && self.ffmpeg_available
    }

    pub fn audio_ready(&self) -> bool {
        self.pipewire_available
            && self.pactl_available
            && (self.pw_cat_available || self.pacat_available)
    }

    pub fn usb_ready(&self) -> bool {
        self.usbmuxd_socket_present || self.iproxy_available
    }

    pub fn default_video_device(&self) -> Option<String> {
        select_default_video_device(&self.video_devices)
    }
}

/// Kiểm tra toàn bộ công cụ và thiết bị Linux cần cho `Icam-server`.
pub fn probe_environment() -> EnvironmentReport {
    let v4l2loopback_loaded = is_v4l2loopback_loaded();
    let video_devices = find_video_devices();
    let ffmpeg_available = command_succeeds("ffmpeg", &["-version"]);
    let pipewire_available = command_succeeds("pw-cli", &["info", "0"]);
    let pactl_available = command_succeeds("pactl", &["info"]);
    let pw_cat_available = command_exists("pw-cat");
    let pacat_available = command_exists("pacat");
    let usbmuxd_socket_present = Path::new(USBMUXD_SOCKET_PATH).exists();
    let iproxy_available = command_exists("iproxy");
    let avahi_available = command_exists("avahi-browse");

    let mut checks = Vec::with_capacity(8);

    checks.push(CheckItem {
        name: "v4l2loopback".to_string(),
        status: if v4l2loopback_loaded {
            CheckStatus::Ok
        } else {
            CheckStatus::Missing
        },
        detail: if v4l2loopback_loaded {
            "đã nạp module kernel".to_string()
        } else {
            "chưa nạp module kernel".to_string()
        },
        hint: if v4l2loopback_loaded {
            None
        } else {
            Some(
                "sudo modprobe v4l2loopback devices=1 video_nr=2 card_label=\"Icam Camera\" exclusive_caps=1"
                    .to_string(),
            )
        },
    });

    checks.push(CheckItem {
        name: "/dev/video*".to_string(),
        status: if video_devices.is_empty() {
            CheckStatus::Missing
        } else {
            CheckStatus::Ok
        },
        detail: if video_devices.is_empty() {
            "không thấy thiết bị video".to_string()
        } else {
            video_devices.join(", ")
        },
        hint: if video_devices.is_empty() {
            Some("Nạp v4l2loopback trước khi kết nối camera".to_string())
        } else {
            None
        },
    });

    checks.push(CheckItem {
        name: "ffmpeg".to_string(),
        status: if ffmpeg_available {
            CheckStatus::Ok
        } else {
            CheckStatus::Missing
        },
        detail: if ffmpeg_available {
            "sẵn sàng giải mã H.264 -> V4L2".to_string()
        } else {
            "không tìm thấy lệnh ffmpeg".to_string()
        },
        hint: if ffmpeg_available {
            None
        } else {
            Some("sudo pacman -S --needed ffmpeg".to_string())
        },
    });

    checks.push(CheckItem {
        name: "PipeWire".to_string(),
        status: if pipewire_available {
            CheckStatus::Ok
        } else {
            CheckStatus::Warning
        },
        detail: if pipewire_available {
            "pw-cli info 0 phản hồi tốt".to_string()
        } else {
            "không truy cập được PipeWire daemon".to_string()
        },
        hint: if pipewire_available {
            None
        } else {
            Some("systemctl --user enable --now pipewire pipewire-pulse".to_string())
        },
    });

    checks.push(CheckItem {
        name: "pactl / audio".to_string(),
        status: if pactl_available && (pw_cat_available || pacat_available) {
            CheckStatus::Ok
        } else {
            CheckStatus::Warning
        },
        detail: format!(
            "pactl={}, pw-cat={}, pacat={}",
            yn(pactl_available),
            yn(pw_cat_available),
            yn(pacat_available)
        ),
        hint: if pactl_available && (pw_cat_available || pacat_available) {
            None
        } else {
            Some("sudo pacman -S --needed pipewire pipewire-pulse libpulse".to_string())
        },
    });

    checks.push(CheckItem {
        name: "usbmuxd".to_string(),
        status: if usbmuxd_socket_present {
            CheckStatus::Ok
        } else {
            CheckStatus::Warning
        },
        detail: if usbmuxd_socket_present {
            format!("tìm thấy {USBMUXD_SOCKET_PATH}")
        } else {
            format!("chưa thấy {USBMUXD_SOCKET_PATH}")
        },
        hint: if usbmuxd_socket_present {
            None
        } else {
            Some(
                "sudo pacman -S --needed usbmuxd && sudo systemctl enable --now usbmuxd"
                    .to_string(),
            )
        },
    });

    checks.push(CheckItem {
        name: "iproxy".to_string(),
        status: if iproxy_available {
            CheckStatus::Ok
        } else {
            CheckStatus::Warning
        },
        detail: if iproxy_available {
            "sẵn sàng làm chế độ dự phòng USB".to_string()
        } else {
            "không bắt buộc (dùng usbmuxd thuần Rust)".to_string()
        },
        hint: if iproxy_available {
            None
        } else {
            Some("Tùy chọn: sudo pacman -S --needed libusbmuxd".to_string())
        },
    });

    checks.push(CheckItem {
        name: "avahi-browse".to_string(),
        status: if avahi_available {
            CheckStatus::Ok
        } else {
            CheckStatus::Warning
        },
        detail: if avahi_available {
            "hỗ trợ tự quét _icam._tcp qua Wi-Fi".to_string()
        } else {
            "chưa cài (vẫn có thể nhập IP thủ công)".to_string()
        },
        hint: if avahi_available {
            None
        } else {
            Some(
                "Tùy chọn: sudo pacman -S --needed avahi && sudo systemctl enable --now avahi-daemon"
                    .to_string(),
            )
        },
    });

    EnvironmentReport {
        checks,
        video_devices,
        v4l2loopback_loaded,
        ffmpeg_available,
        pipewire_available,
        pactl_available,
        pw_cat_available,
        pacat_available,
        usbmuxd_socket_present,
        iproxy_available,
        avahi_available,
    }
}

/// Kiểm tra module kernel `v4l2loopback` đã được nạp hay chưa.
pub fn is_v4l2loopback_loaded() -> bool {
    Path::new("/sys/module/v4l2loopback").exists()
}

/// Liệt kê các thiết bị `/dev/video*` theo thứ tự số tăng dần.
pub fn find_video_devices() -> Vec<String> {
    let Ok(entries) = fs::read_dir("/dev") else {
        return Vec::new();
    };
    let names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    filter_and_sort_video_devices(&names)
}

fn filter_and_sort_video_devices(names: &[String]) -> Vec<String> {
    let mut devices: Vec<(u32, String)> = names
        .iter()
        .filter_map(|name| {
            let suffix = name.strip_prefix("video")?;
            let index = suffix.parse::<u32>().ok()?;
            Some((index, format!("/dev/{name}")))
        })
        .collect();
    devices.sort_by_key(|(idx, _)| *idx);
    devices.into_iter().map(|(_, path)| path).collect()
}

/// Chọn thiết bị webcam ảo mặc định (ưu tiên `/dev/video2` hoặc thiết bị có chỉ số cao hơn 0).
pub fn select_default_video_device(devices: &[String]) -> Option<String> {
    if devices.is_empty() {
        return None;
    }
    if let Some(dev2) = devices.iter().find(|dev| dev.as_str() == "/dev/video2") {
        return Some(dev2.clone());
    }
    if devices.len() > 1 {
        return devices.last().cloned();
    }
    devices.first().cloned()
}

/// Định dạng báo cáo `doctor` dễ đọc trên terminal.
pub fn format_report(report: &EnvironmentReport) -> String {
    let mut out = String::new();
    for item in &report.checks {
        let _ = writeln!(
            out,
            "[{}] {:<14} {}",
            item.status.tag(),
            item.name,
            item.detail
        );
        if let Some(hint) = &item.hint {
            let _ = writeln!(out, "       -> {hint}");
        }
    }
    out
}

fn yn(flag: bool) -> &'static str {
    if flag { "có" } else { "không" }
}

fn command_succeeds(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn command_exists(cmd: &str) -> bool {
    Command::new("which")
        .arg(cmd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_video_devices_numerically() {
        let raw = vec![
            "video10".to_string(),
            "video2".to_string(),
            "video0".to_string(),
            "videoctl".to_string(),
            "null".to_string(),
        ];
        assert_eq!(
            filter_and_sort_video_devices(&raw),
            vec!["/dev/video0", "/dev/video2", "/dev/video10"]
        );
    }

    #[test]
    fn selects_default_video_device_preferring_video2() {
        let list = vec![
            "/dev/video0".to_string(),
            "/dev/video2".to_string(),
            "/dev/video3".to_string(),
        ];
        assert_eq!(
            select_default_video_device(&list),
            Some("/dev/video2".to_string())
        );

        let no_two = vec!["/dev/video0".to_string(), "/dev/video4".to_string()];
        assert_eq!(
            select_default_video_device(&no_two),
            Some("/dev/video4".to_string())
        );

        assert_eq!(select_default_video_device(&[]), None);
    }

    #[test]
    fn formats_doctor_report_lines() {
        let report = EnvironmentReport {
            checks: vec![CheckItem {
                name: "ffmpeg".to_string(),
                status: CheckStatus::Ok,
                detail: "ready".to_string(),
                hint: None,
            }],
            video_devices: vec!["/dev/video2".to_string()],
            v4l2loopback_loaded: true,
            ffmpeg_available: true,
            pipewire_available: true,
            pactl_available: true,
            pw_cat_available: true,
            pacat_available: true,
            usbmuxd_socket_present: false,
            iproxy_available: false,
            avahi_available: true,
        };
        assert!(report.video_ready());
        assert!(report.audio_ready());
        assert!(!report.usb_ready());
        let text = format_report(&report);
        assert!(text.contains("[OK]"));
        assert!(text.contains("ffmpeg"));
    }
}
