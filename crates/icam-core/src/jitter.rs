//! Bộ đệm chống rung cho tiếng.
//!
//! Gói PCM từ iPhone đến không đều qua mạng. Bộ đệm gom đủ một khoảng rồi mới phát,
//! sau đó nhả từng gói theo đúng nhịp thời gian thực, chỉ đi trước loa ảo một đoạn
//! ngắn. Nhờ vậy độ trễ không dồn lại trong ống dẫn tới `pw-cat`.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use icam_protocol::{DEFAULT_AUDIO_SAMPLE_RATE, PacketHeader};

/// Lượng tiếng được ghi trước vào thiết bị phát.
const LEAD: Duration = Duration::from_millis(60);
/// Trần tối thiểu của hàng đợi trước khi bỏ gói cũ.
const MIN_CAPACITY: Duration = Duration::from_millis(400);

/// Một gói tiếng RAW PCM S16LE mono.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioChunk {
    pub header: PacketHeader,
    pub payload: Vec<u8>,
}

impl AudioChunk {
    /// Thời lượng phát của gói.
    pub fn duration(&self) -> Duration {
        let samples = (self.payload.len() / 2) as u64;
        Duration::from_micros(samples * 1_000_000 / u64::from(DEFAULT_AUDIO_SAMPLE_RATE))
    }
}

/// Việc luồng phát cần làm tiếp theo.
#[derive(Debug, PartialEq, Eq)]
pub enum JitterStep {
    Play(AudioChunk),
    Wait(Duration),
    Empty,
}

#[derive(Debug)]
pub struct JitterBuffer {
    queue: VecDeque<(AudioChunk, Instant)>,
    queued: Duration,
    target: Duration,
    capacity: Duration,
    /// Thời điểm phần tiếng đã ghi sẽ phát hết; `None` khi đang gom đệm.
    playing_until: Option<Instant>,
    dropped: u64,
}

impl JitterBuffer {
    pub fn new(target: Duration) -> Self {
        Self {
            queue: VecDeque::new(),
            queued: Duration::ZERO,
            target,
            capacity: (target * 3).max(MIN_CAPACITY),
            playing_until: None,
            dropped: 0,
        }
    }

    /// Thêm gói mới. Đầy thì bỏ các gói cũ nhất để kéo độ trễ về mức đích.
    pub fn push(&mut self, chunk: AudioChunk, now: Instant) {
        self.queued += chunk.duration();
        self.queue.push_back((chunk, now));
        if self.queued > self.capacity {
            while self.queued > self.target && self.queue.len() > 1 {
                self.pop();
                self.dropped += 1;
            }
        }
    }

    pub fn next_step(&mut self, now: Instant) -> JitterStep {
        let until = match self.playing_until {
            Some(until) => until,
            None => {
                let Some((_, arrived)) = self.queue.front() else {
                    return JitterStep::Empty;
                };
                let ready_at = *arrived + self.target;
                if self.queued < self.target && now < ready_at {
                    return JitterStep::Wait(ready_at - now);
                }
                now
            }
        };

        if self.queue.is_empty() {
            if now >= until {
                self.playing_until = None;
                return JitterStep::Empty;
            }
            return JitterStep::Wait(until - now);
        }
        if until > now + LEAD {
            self.playing_until = Some(until);
            return JitterStep::Wait(until - now - LEAD);
        }
        match self.pop() {
            Some(chunk) => {
                self.playing_until = Some(until.max(now) + chunk.duration());
                JitterStep::Play(chunk)
            }
            None => JitterStep::Empty,
        }
    }

    /// Lấy hết gói còn lại khi phiên kết thúc.
    pub fn drain(&mut self) -> Vec<AudioChunk> {
        self.queued = Duration::ZERO;
        self.playing_until = None;
        self.queue.drain(..).map(|(chunk, _)| chunk).collect()
    }

    pub fn queued(&self) -> Duration {
        self.queued
    }

    pub const fn dropped(&self) -> u64 {
        self.dropped
    }

    fn pop(&mut self) -> Option<AudioChunk> {
        let (chunk, _) = self.queue.pop_front()?;
        self.queued = self.queued.saturating_sub(chunk.duration());
        Some(chunk)
    }
}

#[cfg(test)]
mod tests {
    use icam_protocol::{Codec, StreamKind};

    use super::*;

    const CHUNK: Duration = Duration::from_millis(20);

    fn chunk(seq: u32) -> AudioChunk {
        AudioChunk {
            header: PacketHeader::new(StreamKind::Audio, Codec::PcmS16Le, 0, seq, 0, 1920),
            payload: vec![0; 1920],
        }
    }

    /// Chạy đồng hồ giả từng mili giây, trả về số lần hết tiếng giữa chừng.
    fn count_gaps(target: Duration, arrivals: &[Duration]) -> (usize, usize) {
        let start = Instant::now();
        let mut buffer = JitterBuffer::new(target);
        let mut next = 0;
        let mut played = 0;
        let mut gaps = 0;
        let mut audible_until: Option<Instant> = None;
        for ms in 0..20_000 {
            let now = start + Duration::from_millis(ms);
            while next < arrivals.len() && start + arrivals[next] <= now {
                buffer.push(chunk(next as u32), now);
                next += 1;
            }
            while let JitterStep::Play(c) = buffer.next_step(now) {
                if audible_until.is_some_and(|until| now > until + Duration::from_millis(2)) {
                    gaps += 1;
                }
                audible_until = Some(audible_until.map_or(now, |u| u.max(now)) + c.duration());
                played += 1;
            }
        }
        (gaps, played)
    }

    /// Trễ mạng 30-150 ms, giữ đúng thứ tự như TCP.
    fn jittery_arrivals(count: u32) -> Vec<Duration> {
        let mut last = Duration::ZERO;
        let mut seed = 0x2545_f491_u64;
        (0..count)
            .map(|i| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let delay = Duration::from_millis(30 + seed % 121);
                last = last.max(CHUNK * i + delay);
                last
            })
            .collect()
    }

    #[test]
    fn plays_without_gaps_under_30_to_150_ms_jitter() {
        let (gaps, played) = count_gaps(Duration::from_millis(160), &jittery_arrivals(500));
        assert_eq!(gaps, 0);
        assert_eq!(played, 500);
    }

    #[test]
    fn same_jitter_without_buffering_has_gaps() {
        let (gaps, _) = count_gaps(Duration::ZERO, &jittery_arrivals(500));
        assert!(gaps > 0);
    }

    #[test]
    fn drops_old_chunks_after_a_stall_burst() {
        let now = Instant::now();
        let mut buffer = JitterBuffer::new(Duration::from_millis(160));
        for seq in 0..50 {
            buffer.push(chunk(seq), now);
        }
        assert!(buffer.queued() <= Duration::from_millis(480));
        assert!(buffer.dropped() > 0);
        let JitterStep::Play(first) = buffer.next_step(now) else {
            panic!("đủ đệm thì phải phát ngay");
        };
        assert!(first.header.sequence > 0);
    }

    #[test]
    fn releases_a_short_stream_after_the_target_delay() {
        let now = Instant::now();
        let target = Duration::from_millis(160);
        let mut buffer = JitterBuffer::new(target);
        buffer.push(chunk(1), now);
        assert_eq!(buffer.next_step(now), JitterStep::Wait(target));
        assert!(matches!(
            buffer.next_step(now + target),
            JitterStep::Play(_)
        ));
    }
}
