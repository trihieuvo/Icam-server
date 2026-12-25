use std::io::Write;
use std::process::{Child, ChildStdin, Command, Stdio};

use icam_core::VideoSink;
use icam_protocol::PacketHeader;

/// Định dạng luồng video đầu vào gửi từ iPhone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VideoInputCodec {
    #[default]
    H264,
    Hevc,
}

impl VideoInputCodec {
    pub const fn ffmpeg_demuxer(self) -> &'static str {
        match self {
            Self::H264 => "h264",
            Self::Hevc => "hevc",
        }
    }
}

/// Cấu hình xuất webcam ảo qua tiến trình con `ffmpeg`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct V4l2Config {
    pub device: String,
    pub input_codec: VideoInputCodec,
}

impl V4l2Config {
    pub fn new(device: impl Into<String>) -> Self {
        Self {
            device: device.into(),
            input_codec: VideoInputCodec::H264,
        }
    }
}

/// Tạo danh sách tham số dòng lệnh cho `ffmpeg` xuất trực tiếp sang `v4l2loopback`.
pub fn build_ffmpeg_args(config: &V4l2Config) -> Vec<String> {
    vec![
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "warning".to_string(),
        "-fflags".to_string(),
        "nobuffer".to_string(),
        "-flags".to_string(),
        "low_delay".to_string(),
        "-f".to_string(),
        config.input_codec.ffmpeg_demuxer().to_string(),
        "-i".to_string(),
        "pipe:0".to_string(),
        "-f".to_string(),
        "v4l2".to_string(),
        "-pix_fmt".to_string(),
        "yuv420p".to_string(),
        config.device.clone(),
    ]
}

/// Sink ghi thẳng luồng H.264/HEVC Annex-B vào stdin của `ffmpeg` -> `/dev/videoX`.
pub struct V4l2FfmpegSink {
    child: Child,
    stdin: Option<ChildStdin>,
    device: String,
}

impl V4l2FfmpegSink {
    pub fn spawn(config: &V4l2Config) -> Result<Self, String> {
        if config.device.trim().is_empty() {
            return Err("chưa chọn thiết bị /dev/video*".to_string());
        }
        let args = build_ffmpeg_args(config);
        let mut child = Command::new("ffmpeg")
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|err| format!("không khởi chạy được ffmpeg: {err}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "không mở được stdin của ffmpeg".to_string())?;

        Ok(Self {
            child,
            stdin: Some(stdin),
            device: config.device.clone(),
        })
    }

    pub fn device(&self) -> &str {
        &self.device
    }
}

impl VideoSink for V4l2FfmpegSink {
    fn write_packet(&mut self, _header: &PacketHeader, payload: &[u8]) -> Result<(), String> {
        if payload.is_empty() {
            return Ok(());
        }
        let Some(stdin) = self.stdin.as_mut() else {
            return Err("stdin của ffmpeg đã đóng".to_string());
        };
        stdin
            .write_all(payload)
            .map_err(|err| format!("lỗi ghi dữ liệu video vào ffmpeg: {err}"))
    }
}

impl Drop for V4l2FfmpegSink {
    fn drop(&mut self) {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.flush();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_low_latency_h264_ffmpeg_args() {
        let cfg = V4l2Config::new("/dev/video2");
        let args = build_ffmpeg_args(&cfg);
        assert_eq!(
            args,
            vec![
                "-hide_banner",
                "-loglevel",
                "warning",
                "-fflags",
                "nobuffer",
                "-flags",
                "low_delay",
                "-f",
                "h264",
                "-i",
                "pipe:0",
                "-f",
                "v4l2",
                "-pix_fmt",
                "yuv420p",
                "/dev/video2",
            ]
        );
    }

    #[test]
    fn builds_hevc_ffmpeg_args() {
        let cfg = V4l2Config {
            device: "/dev/video5".to_string(),
            input_codec: VideoInputCodec::Hevc,
        };
        let args = build_ffmpeg_args(&cfg);
        assert!(args.windows(2).any(|w| w == ["-f", "hevc"]));
        assert_eq!(args.last().map(String::as_str), Some("/dev/video5"));
    }

    #[test]
    fn rejects_empty_video_device() {
        let err = V4l2FfmpegSink::spawn(&V4l2Config::new("   "))
            .err()
            .expect("phải báo lỗi khi thiếu đường dẫn device");
        assert!(err.contains("thiết bị"));
    }
}
