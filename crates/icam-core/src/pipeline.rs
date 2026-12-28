//! Luồng phát tiếng và luồng ghi hình, tách khỏi luồng đọc mạng.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use icam_protocol::PacketHeader;

use crate::jitter::{AudioChunk, JitterBuffer, JitterStep};
use crate::session::{AudioSink, VideoSink};
use crate::stats::SessionSnapshot;

/// Số khung hình chờ ghi tối đa (khoảng 3 giây ở 30 fps).
const VIDEO_QUEUE: usize = 90;
/// Nghỉ một lúc sau khi thiết bị âm thanh báo lỗi để không thử lại liên tục.
const AUDIO_RETRY_DELAY: Duration = Duration::from_secs(2);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct AudioShared {
    buffer: Mutex<JitterBuffer>,
    changed: Condvar,
    closed: AtomicBool,
}

pub(crate) struct AudioPipeline {
    shared: Arc<AudioShared>,
    worker: Option<JoinHandle<()>>,
}

impl AudioPipeline {
    pub(crate) fn start(
        mut sink: Box<dyn AudioSink>,
        target: Duration,
        snapshot: Arc<Mutex<SessionSnapshot>>,
    ) -> Self {
        let shared = Arc::new(AudioShared {
            buffer: Mutex::new(JitterBuffer::new(target)),
            changed: Condvar::new(),
            closed: AtomicBool::new(false),
        });
        let worker_shared = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("icam-audio".to_string())
            .spawn(move || run_audio(&worker_shared, &mut *sink, &snapshot))
            .ok();
        Self { shared, worker }
    }

    pub(crate) fn push(&self, header: PacketHeader, payload: Vec<u8>) {
        lock(&self.shared.buffer).push(AudioChunk { header, payload }, Instant::now());
        self.shared.changed.notify_one();
    }
}

impl Drop for AudioPipeline {
    fn drop(&mut self) {
        {
            // Giữ khóa khi đổi cờ để luồng phát không lỡ tín hiệu đánh thức.
            let _guard = lock(&self.shared.buffer);
            self.shared.closed.store(true, Ordering::SeqCst);
        }
        self.shared.changed.notify_one();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn run_audio(shared: &AudioShared, sink: &mut dyn AudioSink, snapshot: &Mutex<SessionSnapshot>) {
    let mut retry_after: Option<Instant> = None;
    let mut play = |chunk: AudioChunk| {
        if retry_after.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let result = sink.write_pcm(&chunk.header, &chunk.payload);
        retry_after = result.is_err().then(|| Instant::now() + AUDIO_RETRY_DELAY);
        lock(snapshot).audio_error = result.err();
    };

    loop {
        let mut buffer = lock(&shared.buffer);
        if shared.closed.load(Ordering::SeqCst) {
            let rest = buffer.drain();
            drop(buffer);
            rest.into_iter().for_each(&mut play);
            return;
        }
        match buffer.next_step(Instant::now()) {
            JitterStep::Play(chunk) => {
                drop(buffer);
                play(chunk);
            }
            JitterStep::Wait(timeout) => {
                drop(shared.changed.wait_timeout(buffer, timeout));
            }
            JitterStep::Empty => {
                drop(shared.changed.wait(buffer));
            }
        }
    }
}

pub(crate) struct VideoPipeline {
    sender: Option<SyncSender<(PacketHeader, Vec<u8>)>>,
    error: Arc<Mutex<Option<String>>>,
    worker: Option<JoinHandle<()>>,
    skipping: bool,
}

impl VideoPipeline {
    pub(crate) fn start(mut sink: Box<dyn VideoSink>) -> Self {
        let (sender, receiver) = mpsc::sync_channel::<(PacketHeader, Vec<u8>)>(VIDEO_QUEUE);
        let error = Arc::new(Mutex::new(None));
        let worker_error = Arc::clone(&error);
        let worker = thread::Builder::new()
            .name("icam-video".to_string())
            .spawn(move || {
                for (header, payload) in receiver {
                    if let Err(err) = sink.write_packet(&header, &payload) {
                        *lock(&worker_error) = Some(err);
                    }
                }
            })
            .ok();
        Self {
            sender: Some(sender),
            error,
            worker,
            skipping: false,
        }
    }

    /// Trả về `true` khi hàng đợi vừa đầy và cần xin iPhone một khung khóa mới.
    pub(crate) fn push(&mut self, header: PacketHeader, payload: Vec<u8>) -> bool {
        // Đã bỏ khung thì chỉ nhận lại từ khung khóa, tránh hình vỡ.
        if self.skipping && !header.is_keyframe() && !header.is_config() {
            return false;
        }
        let Some(sender) = &self.sender else {
            return false;
        };
        match sender.try_send((header, payload)) {
            Ok(()) => {
                if header.is_keyframe() {
                    self.skipping = false;
                }
                false
            }
            Err(TrySendError::Full(_)) => {
                let first = !self.skipping;
                self.skipping = true;
                first
            }
            Err(TrySendError::Disconnected(_)) => false,
        }
    }

    pub(crate) fn take_error(&self) -> Option<String> {
        lock(&self.error).take()
    }
}

impl Drop for VideoPipeline {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
