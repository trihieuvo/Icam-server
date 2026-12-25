use std::io::{self, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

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

/// Cấu hình khung hình xem trước trực tiếp (xuất BGRA qua `pipe:1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

impl Default for PreviewConfig {
    fn default() -> Self {
        Self {
            width: 640,
            height: 360,
            fps: 15,
        }
    }
}

impl PreviewConfig {
    /// Kích thước byte của một khung BGRA (trả về `0` nếu tràn số).
    pub fn frame_byte_len(&self) -> usize {
        (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .unwrap_or(0)
    }
}

/// Một khung hình xem trước định dạng BGRA khớp trực tiếp với `gpui::RenderImage`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewFrame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub sequence: u64,
}

/// Khe chứa khung hình mới nhất giữa luồng đọc `ffmpeg` và giao diện.
///
/// Luôn ghi đè khung cũ chưa kịp hiển thị để tránh tích tụ bộ nhớ RAM.
#[derive(Clone, Default)]
pub struct PreviewFrameSlot {
    inner: Arc<Mutex<Option<PreviewFrame>>>,
}

impl PreviewFrameSlot {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(&self, frame: PreviewFrame) {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = Some(frame);
    }

    pub fn take_latest(&self) -> Option<PreviewFrame> {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.take()
    }

    pub fn has_pending(&self) -> bool {
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.is_some()
    }

    pub fn clear(&self) {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = None;
    }
}

/// Đọc liên tục các khung BGRA cố định kích thước từ `reader` vào `slot` cho tới EOF.
///
/// Trả về tổng số khung hình hoàn chỉnh đã đọc được.
pub fn read_preview_stream<R: Read>(
    mut reader: R,
    preview: PreviewConfig,
    slot: &PreviewFrameSlot,
) -> u64 {
    let frame_len = preview.frame_byte_len();
    if frame_len == 0 {
        return 0;
    }

    let mut sequence: u64 = 0;
    loop {
        let mut buf = vec![0u8; frame_len];
        if reader.read_exact(&mut buf).is_err() {
            break;
        }
        sequence += 1;
        slot.update(PreviewFrame {
            width: preview.width,
            height: preview.height,
            bgra: buf,
            sequence,
        });
    }
    sequence
}

/// Cấu hình xuất webcam ảo và/hoặc xem trước trực tiếp qua tiến trình con `ffmpeg`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct V4l2Config {
    pub device: Option<String>,
    pub input_codec: VideoInputCodec,
    pub preview: Option<PreviewConfig>,
}

impl V4l2Config {
    pub fn new(device: impl Into<String>) -> Self {
        Self {
            device: Some(device.into()),
            input_codec: VideoInputCodec::H264,
            preview: None,
        }
    }

    pub fn preview_only(preview: PreviewConfig) -> Self {
        Self {
            device: None,
            input_codec: VideoInputCodec::H264,
            preview: Some(preview),
        }
    }

    pub fn with_preview(mut self, preview: PreviewConfig) -> Self {
        self.preview = Some(preview);
        self
    }

    fn normalized_device(&self) -> Option<&str> {
        self.device
            .as_deref()
            .map(str::trim)
            .filter(|dev| !dev.is_empty())
    }
}

/// Tạo danh sách tham số dòng lệnh cho `ffmpeg` hỗ trợ V4L2, xem trước BGRA hoặc cả hai.
pub fn build_ffmpeg_args(config: &V4l2Config) -> Vec<String> {
    let mut args = vec![
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "warning".to_string(),
        "-flags".to_string(),
        "low_delay".to_string(),
        "-probesize".to_string(),
        "65536".to_string(),
        "-analyzeduration".to_string(),
        "200000".to_string(),
        "-framerate".to_string(),
        "30".to_string(),
        "-f".to_string(),
        config.input_codec.ffmpeg_demuxer().to_string(),
        "-i".to_string(),
        "pipe:0".to_string(),
    ];

    if let Some(dev) = config.normalized_device() {
        args.extend([
            "-fps_mode".to_string(),
            "passthrough".to_string(),
            "-f".to_string(),
            "v4l2".to_string(),
            "-pix_fmt".to_string(),
            "yuv420p".to_string(),
            dev.to_string(),
        ]);
    }

    if let Some(preview) = config.preview {
        let filter = format!(
            "fps={},scale={}:{}:force_original_aspect_ratio=decrease,pad={}:{}:(ow-iw)/2:(oh-ih)/2:color=black",
            preview.fps, preview.width, preview.height, preview.width, preview.height
        );
        args.extend([
            "-vf".to_string(),
            filter,
            "-fps_mode".to_string(),
            "passthrough".to_string(),
            "-f".to_string(),
            "rawvideo".to_string(),
            "-pix_fmt".to_string(),
            "bgra".to_string(),
            "pipe:1".to_string(),
        ]);
    }

    args
}

/// Sink ghi thẳng luồng H.264/HEVC Annex-B vào stdin của `ffmpeg` -> `/dev/videoX` và/hoặc preview BGRA.
pub struct V4l2FfmpegSink {
    config: V4l2Config,
    child: Child,
    stdin: Option<ChildStdin>,
    preview_slot: Option<PreviewFrameSlot>,
    preview_reader: Option<JoinHandle<()>>,
    waiting_for_keyframe: bool,
}

impl V4l2FfmpegSink {
    pub fn spawn(config: &V4l2Config) -> Result<Self, String> {
        Self::spawn_with_preview(config, None)
    }

    pub fn spawn_with_preview(
        config: &V4l2Config,
        preview_slot: Option<PreviewFrameSlot>,
    ) -> Result<Self, String> {
        if config.normalized_device().is_none() && config.preview.is_none() {
            return Err("chưa chọn thiết bị /dev/video* và chưa bật chế độ xem trước".to_string());
        }
        if config
            .preview
            .is_some_and(|preview| preview.frame_byte_len() == 0 || preview.fps == 0)
        {
            return Err("kích thước hoặc FPS xem trước không hợp lệ".to_string());
        }

        let effective_slot = config.preview.map(|_| preview_slot.unwrap_or_default());
        let (child, stdin, preview_reader) = spawn_ffmpeg(config, effective_slot.as_ref())?;

        Ok(Self {
            config: config.clone(),
            child,
            stdin: Some(stdin),
            preview_slot: effective_slot,
            preview_reader,
            waiting_for_keyframe: false,
        })
    }

    pub fn device(&self) -> &str {
        self.config.device.as_deref().unwrap_or("")
    }

    pub fn is_waiting_for_keyframe(&self) -> bool {
        self.waiting_for_keyframe
    }

    fn shutdown_child(&mut self) {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.flush();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.preview_reader.take() {
            let _ = reader.join();
        }
    }

    fn respawn(&mut self) -> Result<(), String> {
        self.shutdown_child();

        let (child, stdin, preview_reader) =
            spawn_ffmpeg(&self.config, self.preview_slot.as_ref())?;
        self.child = child;
        self.stdin = Some(stdin);
        self.preview_reader = preview_reader;
        self.waiting_for_keyframe = true;
        Ok(())
    }
}

fn spawn_ffmpeg(
    config: &V4l2Config,
    preview_slot: Option<&PreviewFrameSlot>,
) -> Result<(Child, ChildStdin, Option<JoinHandle<()>>), String> {
    let args = build_ffmpeg_args(config);
    let stdout_mode = if config.preview.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    };

    let mut child = Command::new("ffmpeg")
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(stdout_mode)
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|err| format!("không khởi chạy được ffmpeg: {err}"))?;

    let Some(stdin) = child.stdin.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("không mở được stdin của ffmpeg".to_string());
    };

    let preview_reader = if let Some(preview_cfg) = config.preview {
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("không mở được stdout của ffmpeg".to_string());
        };
        let slot = preview_slot.cloned().unwrap_or_default();
        let handle = thread::Builder::new()
            .name("icam-preview-reader".to_string())
            .spawn(move || {
                let _ = read_preview_stream(stdout, preview_cfg, &slot);
            })
            .map_err(|err| {
                let _ = child.kill();
                let _ = child.wait();
                format!("không tạo được luồng đọc xem trước: {err}")
            })?;
        Some(handle)
    } else {
        None
    };

    Ok((child, stdin, preview_reader))
}

impl VideoSink for V4l2FfmpegSink {
    fn write_packet(&mut self, header: &PacketHeader, payload: &[u8]) -> Result<(), String> {
        if payload.is_empty() {
            return Ok(());
        }

        let exited = matches!(self.child.try_wait(), Ok(Some(_)));
        if exited || self.stdin.is_none() {
            self.respawn()?;
        }

        if self.waiting_for_keyframe {
            if !header.is_keyframe() {
                return Ok(());
            }
            self.waiting_for_keyframe = false;
        }

        let write_result = match self.stdin.as_mut() {
            Some(stdin) => stdin.write_all(payload),
            None => Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "stdin của ffmpeg đã đóng",
            )),
        };

        if let Err(err) = write_result {
            if err.kind() == io::ErrorKind::BrokenPipe {
                self.respawn()?;
                if header.is_keyframe() {
                    self.waiting_for_keyframe = false;
                    if let Some(stdin) = self.stdin.as_mut() {
                        stdin.write_all(payload).map_err(|retry_err| {
                            format!(
                                "lỗi ghi dữ liệu video vào ffmpeg sau khi hồi phục: {retry_err}"
                            )
                        })?;
                    }
                }
                return Ok(());
            }
            return Err(format!("lỗi ghi dữ liệu video vào ffmpeg: {err}"));
        }

        Ok(())
    }
}

impl Drop for V4l2FfmpegSink {
    fn drop(&mut self) {
        self.shutdown_child();
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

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
                "-flags",
                "low_delay",
                "-probesize",
                "65536",
                "-analyzeduration",
                "200000",
                "-framerate",
                "30",
                "-f",
                "h264",
                "-i",
                "pipe:0",
                "-fps_mode",
                "passthrough",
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
            device: Some("/dev/video5".to_string()),
            input_codec: VideoInputCodec::Hevc,
            preview: None,
        };
        let args = build_ffmpeg_args(&cfg);
        assert!(args.windows(8).any(|w| {
            w == [
                "-probesize",
                "65536",
                "-analyzeduration",
                "200000",
                "-framerate",
                "30",
                "-f",
                "hevc",
            ]
        }));
        assert_eq!(args.last().map(String::as_str), Some("/dev/video5"));
    }

    #[test]
    fn builds_v4l2_and_preview_multi_output_args() {
        let preview = PreviewConfig {
            width: 640,
            height: 360,
            fps: 15,
        };
        let cfg = V4l2Config::new("/dev/video2").with_preview(preview);
        let args = build_ffmpeg_args(&cfg);
        assert_eq!(
            args,
            vec![
                "-hide_banner",
                "-loglevel",
                "warning",
                "-flags",
                "low_delay",
                "-probesize",
                "65536",
                "-analyzeduration",
                "200000",
                "-framerate",
                "30",
                "-f",
                "h264",
                "-i",
                "pipe:0",
                "-fps_mode",
                "passthrough",
                "-f",
                "v4l2",
                "-pix_fmt",
                "yuv420p",
                "/dev/video2",
                "-vf",
                "fps=15,scale=640:360:force_original_aspect_ratio=decrease,pad=640:360:(ow-iw)/2:(oh-ih)/2:color=black",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "bgra",
                "pipe:1",
            ]
        );
    }

    #[test]
    fn builds_preview_only_ffmpeg_args() {
        let preview = PreviewConfig {
            width: 320,
            height: 180,
            fps: 10,
        };
        let cfg = V4l2Config::preview_only(preview);
        let args = build_ffmpeg_args(&cfg);
        assert!(!args.iter().any(|arg| arg == "v4l2"));
        assert_eq!(
            args,
            vec![
                "-hide_banner",
                "-loglevel",
                "warning",
                "-flags",
                "low_delay",
                "-probesize",
                "65536",
                "-analyzeduration",
                "200000",
                "-framerate",
                "30",
                "-f",
                "h264",
                "-i",
                "pipe:0",
                "-vf",
                "fps=10,scale=320:180:force_original_aspect_ratio=decrease,pad=320:180:(ow-iw)/2:(oh-ih)/2:color=black",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "bgra",
                "pipe:1",
            ]
        );
    }

    #[test]
    fn preview_config_frame_byte_len_handles_overflow() {
        assert_eq!(PreviewConfig::default().frame_byte_len(), 640 * 360 * 4);
        let overflowing = PreviewConfig {
            width: u32::MAX,
            height: u32::MAX,
            fps: 15,
        };
        assert_eq!(overflowing.frame_byte_len(), 0);
    }

    #[test]
    fn preview_frame_slot_overwrites_takes_and_clears() {
        let slot = PreviewFrameSlot::new();
        assert!(!slot.has_pending());
        assert_eq!(slot.take_latest(), None);

        slot.update(PreviewFrame {
            width: 2,
            height: 1,
            bgra: vec![1; 8],
            sequence: 1,
        });
        assert!(slot.has_pending());

        slot.update(PreviewFrame {
            width: 2,
            height: 1,
            bgra: vec![2; 8],
            sequence: 2,
        });
        let latest = slot.take_latest().expect("phải lấy được khung mới nhất");
        assert_eq!(latest.sequence, 2);
        assert_eq!(latest.bgra, vec![2; 8]);
        assert!(!slot.has_pending());

        slot.update(PreviewFrame {
            width: 2,
            height: 1,
            bgra: vec![3; 8],
            sequence: 3,
        });
        slot.clear();
        assert!(!slot.has_pending());
        assert_eq!(slot.take_latest(), None);
    }

    #[test]
    fn read_preview_stream_reads_complete_frames_and_ignores_trailing_bytes() {
        let preview = PreviewConfig {
            width: 2,
            height: 1,
            fps: 15,
        };
        let mut raw = Vec::new();
        raw.extend_from_slice(&[10u8; 8]);
        raw.extend_from_slice(&[20u8; 8]);
        raw.extend_from_slice(&[99u8; 5]);

        let slot = PreviewFrameSlot::new();
        let count = read_preview_stream(Cursor::new(raw), preview, &slot);
        assert_eq!(count, 2);

        let latest = slot.take_latest().expect("phải còn khung thứ 2 trong slot");
        assert_eq!(latest.width, 2);
        assert_eq!(latest.height, 1);
        assert_eq!(latest.sequence, 2);
        assert_eq!(latest.bgra, vec![20u8; 8]);
    }

    #[test]
    fn read_preview_stream_returns_zero_for_empty_dimensions() {
        let slot = PreviewFrameSlot::new();
        let count = read_preview_stream(
            Cursor::new(vec![0u8; 16]),
            PreviewConfig {
                width: 0,
                height: 360,
                fps: 15,
            },
            &slot,
        );
        assert_eq!(count, 0);
        assert!(!slot.has_pending());
    }

    #[test]
    fn rejects_empty_video_device() {
        let err = V4l2FfmpegSink::spawn(&V4l2Config::new("   "))
            .err()
            .expect("phải báo lỗi khi thiếu đường dẫn device");
        assert!(err.contains("thiết bị"));
    }

    #[test]
    fn rejects_zero_sized_preview() {
        let cfg = V4l2Config::preview_only(PreviewConfig {
            width: 640,
            height: 0,
            fps: 15,
        });
        let err = V4l2FfmpegSink::spawn(&cfg)
            .err()
            .expect("phải báo lỗi khi kích thước preview bằng 0");
        assert!(err.contains("kích thước"));
    }

    #[test]
    fn rejects_zero_fps_preview() {
        let cfg = V4l2Config::preview_only(PreviewConfig {
            width: 640,
            height: 360,
            fps: 0,
        });
        let err = V4l2FfmpegSink::spawn(&cfg)
            .err()
            .expect("phải báo lỗi khi FPS preview bằng 0");
        assert!(err.contains("FPS"));
    }
}
