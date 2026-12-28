use std::time::{Duration, Instant};

use icam_protocol::{ControlMessage, HelloPayload, PacketHeader, StatusPayload, StreamKind};

use crate::session::SessionState;

/// Mức âm lượng chuẩn hóa trong khoảng `0.0..=1.0`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AudioLevel {
    pub rms: f32,
    pub peak: f32,
}

/// Tính mức RMS và peak từ buffer RAW PCM 16-bit signed little-endian.
pub fn compute_pcm_s16le_level(bytes: &[u8]) -> AudioLevel {
    let mut sum_sq: f64 = 0.0;
    let mut peak: f32 = 0.0;
    let mut count: usize = 0;

    for pair in bytes.as_chunks::<2>().0 {
        let sample = i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32_768.0;
        let abs = sample.abs().min(1.0);
        if abs > peak {
            peak = abs;
        }
        sum_sq += f64::from(sample) * f64::from(sample);
        count += 1;
    }

    if count == 0 {
        return AudioLevel::default();
    }

    let rms = (sum_sq / count as f64).sqrt() as f32;
    AudioLevel {
        rms: rms.min(1.0),
        peak,
    }
}

/// Bản chụp số liệu thống kê của phiên stream hiện tại.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StreamStats {
    pub video_packets: u64,
    pub audio_packets: u64,
    pub control_packets: u64,
    pub heartbeat_packets: u64,
    pub total_bytes: u64,
    pub dropped_packets: u64,
    pub fps: f32,
    pub bitrate_kbps: f32,
    pub audio_level: AudioLevel,
}

/// Trạng thái đầy đủ dùng cho CLI và giao diện iced.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionSnapshot {
    pub state: SessionState,
    pub endpoint: String,
    pub stats: StreamStats,
    pub remote_hello: Option<HelloPayload>,
    pub remote_status: Option<StatusPayload>,
    pub last_status: Option<ControlMessage>,
    pub last_error: Option<String>,
    /// Lần thử kết nối hiện tại; về 0 khi đã kết nối được.
    pub attempt: u32,
    pub connected_at: Option<Instant>,
    /// Lần cuối nhận được gói tiếng trong kết nối hiện tại.
    pub audio_last_at: Option<Instant>,
    /// Lỗi của thiết bị phát tiếng, xóa khi ghi lại được.
    pub audio_error: Option<String>,
}

impl Default for SessionSnapshot {
    fn default() -> Self {
        Self {
            state: SessionState::Idle,
            endpoint: String::new(),
            stats: StreamStats::default(),
            remote_hello: None,
            remote_status: None,
            last_status: None,
            last_error: None,
            attempt: 0,
            connected_at: None,
            audio_last_at: None,
            audio_error: None,
        }
    }
}

/// Bộ theo dõi số liệu có cửa sổ trượt 1 giây cho FPS và bitrate.
#[derive(Debug)]
pub struct StatsTracker {
    stats: StreamStats,
    last_video_seq: Option<u32>,
    last_audio_seq: Option<u32>,
    window_start: Instant,
    window_video_frames: u64,
    window_bytes: u64,
}

impl Default for StatsTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl StatsTracker {
    pub fn new() -> Self {
        Self {
            stats: StreamStats::default(),
            last_video_seq: None,
            last_audio_seq: None,
            window_start: Instant::now(),
            window_video_frames: 0,
            window_bytes: 0,
        }
    }

    pub fn record_packet(&mut self, header: &PacketHeader, payload: &[u8]) {
        self.record_packet_at(header, payload, Instant::now());
    }

    pub fn record_packet_at(&mut self, header: &PacketHeader, payload: &[u8], now: Instant) {
        let bytes = payload.len() as u64 + 24;
        self.stats.total_bytes += bytes;
        self.window_bytes += bytes;

        match header.kind {
            StreamKind::Video => {
                self.stats.video_packets += 1;
                self.window_video_frames += 1;
                self.track_sequence(true, header.sequence);
            }
            StreamKind::Audio => {
                self.stats.audio_packets += 1;
                self.track_sequence(false, header.sequence);
                self.stats.audio_level = compute_pcm_s16le_level(payload);
            }
            StreamKind::Control => {
                self.stats.control_packets += 1;
            }
            StreamKind::Heartbeat => {
                self.stats.heartbeat_packets += 1;
            }
        }

        let elapsed = now.saturating_duration_since(self.window_start);
        if elapsed >= Duration::from_secs(1) {
            let secs = elapsed.as_secs_f32();
            self.stats.fps = self.window_video_frames as f32 / secs;
            self.stats.bitrate_kbps = (self.window_bytes as f32 * 8.0) / 1000.0 / secs;
            self.window_start = now;
            self.window_video_frames = 0;
            self.window_bytes = 0;
        }
    }

    pub fn reset_sequence_tracking(&mut self) {
        self.last_video_seq = None;
        self.last_audio_seq = None;
    }

    pub fn snapshot(&self) -> StreamStats {
        self.stats.clone()
    }

    fn track_sequence(&mut self, is_video: bool, seq: u32) {
        let slot = if is_video {
            &mut self.last_video_seq
        } else {
            &mut self.last_audio_seq
        };

        if let Some(prev) = *slot {
            let diff = seq.wrapping_sub(prev);
            // Bỏ qua gói trùng hoặc đi ngược nhỏ; cộng số gói nhảy cóc hợp lý.
            if diff > 1 && diff < 10_000 {
                self.stats.dropped_packets += u64::from(diff - 1);
            }
        }
        *slot = Some(seq);
    }
}

#[cfg(test)]
mod tests {
    use icam_protocol::{Codec, FLAG_KEYFRAME};

    use super::*;

    #[test]
    fn computes_pcm_level_for_silence_and_full_scale() {
        assert_eq!(compute_pcm_s16le_level(&[]), AudioLevel::default());
        assert_eq!(
            compute_pcm_s16le_level(&[0, 0, 0, 0]),
            AudioLevel {
                rms: 0.0,
                peak: 0.0
            }
        );

        // Hai mẫu i16::MAX và -16384 (~ -0.5)
        let mut buf = Vec::new();
        buf.extend_from_slice(&16_384i16.to_le_bytes());
        buf.extend_from_slice(&(-16_384i16).to_le_bytes());
        let level = compute_pcm_s16le_level(&buf);
        assert!((level.peak - 0.5).abs() < 0.01);
        assert!((level.rms - 0.5).abs() < 0.01);
    }

    #[test]
    fn tracks_dropped_packets_and_rolling_rates() {
        let mut tracker = StatsTracker::new();
        let start = tracker.window_start;
        let payload = vec![0u8; 1000];

        let h1 = PacketHeader::new(StreamKind::Video, Codec::H264AnnexB, FLAG_KEYFRAME, 1, 0, 0);
        let h2 = PacketHeader::new(StreamKind::Video, Codec::H264AnnexB, 0, 4, 33_333, 0);
        tracker.record_packet_at(&h1, &payload, start);
        tracker.record_packet_at(&h2, &payload, start + Duration::from_secs(1));

        let snap = tracker.snapshot();
        assert_eq!(snap.video_packets, 2);
        assert_eq!(snap.dropped_packets, 2); // thiếu seq 2 và 3
        assert!((snap.fps - 2.0).abs() < 0.01);
        assert!(snap.bitrate_kbps > 15.0);
    }
}
