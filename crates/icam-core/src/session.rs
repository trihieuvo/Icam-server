use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use icam_protocol::{
    ControlMessage, PacketHeader, StreamKind, encode_control_frame, encode_heartbeat_frame,
    read_frame, write_frame,
};

use crate::pipeline::{AudioPipeline, VideoPipeline};
use crate::stats::{SessionSnapshot, StatsTracker};
use crate::transport::{
    DEFAULT_CONNECT_TIMEOUT, StreamEndpoint, TransportError, USBMUXD_SOCKET_PATH,
    connect_iproxy_fallback, connect_tcp, connect_usbmux,
};

/// Không nhận được gì trong khoảng này thì coi như mất kết nối (iPhone gửi heartbeat mỗi 2 giây).
const IDLE_TIMEOUT: Duration = Duration::from_secs(10);
/// Đệm chống rung mặc định qua Wi-Fi.
pub const WIFI_AUDIO_BUFFER: Duration = Duration::from_millis(160);
/// Đệm chống rung mặc định qua cáp USB.
pub const USB_AUDIO_BUFFER: Duration = Duration::from_millis(80);

/// Nơi nhận khung video H.264 / HEVC Annex-B đã giải mã từ header.
pub trait VideoSink: Send {
    fn write_packet(&mut self, header: &PacketHeader, payload: &[u8]) -> Result<(), String>;
}

/// Nơi nhận mẫu âm thanh RAW PCM 48kHz mono S16LE.
pub trait AudioSink: Send {
    fn write_pcm(&mut self, header: &PacketHeader, payload: &[u8]) -> Result<(), String>;
}

/// Sink bỏ qua dữ liệu video (dùng cho test hoặc `--no-video`).
#[derive(Debug, Default)]
pub struct NullVideoSink;

impl VideoSink for NullVideoSink {
    fn write_packet(&mut self, _header: &PacketHeader, _payload: &[u8]) -> Result<(), String> {
        Ok(())
    }
}

/// Sink bỏ qua dữ liệu âm thanh (dùng cho test hoặc `--no-audio`).
#[derive(Debug, Default)]
pub struct NullAudioSink;

impl AudioSink for NullAudioSink {
    fn write_pcm(&mut self, _header: &PacketHeader, _payload: &[u8]) -> Result<(), String> {
        Ok(())
    }
}

/// Đích kết nối tới app Icam trên iPhone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectTarget {
    Wifi {
        addr: String,
    },
    Usb {
        serial: Option<String>,
        port: u16,
        fallback_iproxy: bool,
    },
}

/// Cấu hình chạy một phiên `StreamSession`.
#[derive(Debug, Clone)]
pub struct SessionConfig {
    pub target: ConnectTarget,
    pub reconnect_delay: Duration,
    pub auto_reconnect: bool,
    pub client_name: String,
    /// Cài đặt gửi sang iPhone mỗi lần kết nối được thiết lập.
    pub initial_controls: Vec<ControlMessage>,
    /// Lượng tiếng gom trước khi phát.
    pub audio_buffer: Duration,
}

impl SessionConfig {
    pub fn wifi(addr: impl Into<String>) -> Self {
        Self {
            target: ConnectTarget::Wifi { addr: addr.into() },
            reconnect_delay: Duration::from_secs(2),
            auto_reconnect: true,
            client_name: "icam-server-linux".to_string(),
            initial_controls: Vec::new(),
            audio_buffer: WIFI_AUDIO_BUFFER,
        }
    }

    pub fn usb(serial: Option<String>, port: u16, fallback_iproxy: bool) -> Self {
        Self {
            target: ConnectTarget::Usb {
                serial,
                port,
                fallback_iproxy,
            },
            reconnect_delay: Duration::from_secs(2),
            auto_reconnect: true,
            client_name: "icam-server-linux".to_string(),
            initial_controls: Vec::new(),
            audio_buffer: USB_AUDIO_BUFFER,
        }
    }
}

/// Trạng thái vòng đời phiên kết nối.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    Idle,
    Connecting,
    Connected,
    Reconnecting,
    Stopped,
}

impl SessionState {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Idle => "Chưa kết nối",
            Self::Connecting => "Đang kết nối",
            Self::Connected => "Đã kết nối",
            Self::Reconnecting => "Đang thử kết nối lại",
            Self::Stopped => "Đã dừng",
        }
    }
}

#[derive(Default)]
struct ControlSlot {
    sender: Mutex<Option<mpsc::Sender<ControlMessage>>>,
}

impl ControlSlot {
    fn set(&self, tx: Option<mpsc::Sender<ControlMessage>>) {
        if let Ok(mut guard) = self.sender.lock() {
            *guard = tx;
        }
    }

    fn send(&self, msg: ControlMessage) -> Result<(), String> {
        let guard = self
            .sender
            .lock()
            .map_err(|_| "không thể khóa kênh điều khiển".to_string())?;
        let Some(tx) = guard.as_ref() else {
            return Err("chưa có kết nối tới iPhone".to_string());
        };
        tx.send(msg)
            .map_err(|_| "luồng gửi lệnh đã đóng".to_string())
    }
}

/// Tay cầm điều khiển phiên stream đang chạy ở luồng nền.
#[derive(Clone)]
pub struct SessionController {
    stop: Arc<AtomicBool>,
    snapshot: Arc<Mutex<SessionSnapshot>>,
    control: Arc<ControlSlot>,
    desired: Arc<Mutex<Vec<ControlMessage>>>,
}

impl SessionController {
    /// Thay danh sách cài đặt sẽ gửi ở lần kết nối (lại) tiếp theo.
    pub fn set_initial_controls(&self, controls: Vec<ControlMessage>) {
        if let Ok(mut guard) = self.desired.lock() {
            *guard = controls;
        }
    }

    pub fn send_control(&self, message: ControlMessage) -> Result<(), String> {
        self.control.send(message)
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.control.set(None);
    }

    pub fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    pub fn snapshot(&self) -> SessionSnapshot {
        self.snapshot
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }
}

/// Bộ chạy phiên stream hai chiều (video/audio vào, control/heartbeat ra).
pub struct StreamSession;

impl StreamSession {
    pub fn start(
        config: SessionConfig,
        video_sink: Box<dyn VideoSink>,
        audio_sink: Box<dyn AudioSink>,
    ) -> (SessionController, JoinHandle<()>) {
        let stop = Arc::new(AtomicBool::new(false));
        let snapshot = Arc::new(Mutex::new(SessionSnapshot::default()));
        let control = Arc::new(ControlSlot::default());

        let desired = Arc::new(Mutex::new(config.initial_controls.clone()));

        let controller = SessionController {
            desired: Arc::clone(&desired),
            stop: Arc::clone(&stop),
            snapshot: Arc::clone(&snapshot),
            control: Arc::clone(&control),
        };

        let handle = thread::Builder::new()
            .name("icam-session".to_string())
            .spawn(move || {
                let audio =
                    AudioPipeline::start(audio_sink, config.audio_buffer, Arc::clone(&snapshot));
                let mut video = VideoPipeline::start(video_sink);
                run_session_loop(config, stop, snapshot, control, desired, &mut video, &audio);
            })
            .expect("không thể tạo luồng phiên stream");

        (controller, handle)
    }
}

fn run_session_loop(
    config: SessionConfig,
    stop: Arc<AtomicBool>,
    snapshot: Arc<Mutex<SessionSnapshot>>,
    control: Arc<ControlSlot>,
    desired: Arc<Mutex<Vec<ControlMessage>>>,
    video: &mut VideoPipeline,
    audio: &AudioPipeline,
) {
    let mut tracker = StatsTracker::new();
    let mut first_attempt = true;
    let mut attempt: u32 = 0;

    while !stop.load(Ordering::SeqCst) {
        let state = if first_attempt {
            SessionState::Connecting
        } else {
            SessionState::Reconnecting
        };
        first_attempt = false;
        attempt = attempt.saturating_add(1);
        update_snapshot(&snapshot, |snap| {
            snap.state = state;
            snap.attempt = attempt;
        });

        let endpoint = match dial(&config.target) {
            Ok(ep) => ep,
            Err(err) => {
                update_snapshot(&snapshot, |snap| {
                    snap.last_error = Some(err.to_string());
                });
                if !config.auto_reconnect || sleep_interruptible(config.reconnect_delay, &stop) {
                    break;
                }
                continue;
            }
        };

        let ep_label = endpoint.label().to_string();
        tracker.reset_sequence_tracking();
        attempt = 0;
        update_snapshot(&snapshot, |snap| {
            snap.state = SessionState::Connected;
            snap.endpoint = ep_label.clone();
            snap.last_error = None;
            snap.attempt = 0;
            snap.connected_at = Some(Instant::now());
            snap.audio_last_at = None;
            snap.remote_hello = None;
            snap.remote_status = None;
        });

        let conn_err = run_single_connection(
            endpoint,
            &config.client_name,
            &stop,
            &snapshot,
            &control,
            &desired,
            &mut tracker,
            video,
            audio,
        );

        control.set(None);
        if let Some(err) = conn_err {
            update_snapshot(&snapshot, |snap| {
                snap.last_error = Some(err);
            });
        }

        if stop.load(Ordering::SeqCst) || !config.auto_reconnect {
            break;
        }
        update_snapshot(&snapshot, |snap| {
            snap.state = SessionState::Reconnecting;
        });
        if sleep_interruptible(config.reconnect_delay, &stop) {
            break;
        }
    }

    control.set(None);
    update_snapshot(&snapshot, |snap| {
        snap.state = SessionState::Stopped;
    });
}

fn dial(target: &ConnectTarget) -> Result<StreamEndpoint, TransportError> {
    match target {
        ConnectTarget::Wifi { addr } => connect_tcp(addr, DEFAULT_CONNECT_TIMEOUT),
        ConnectTarget::Usb {
            serial,
            port,
            fallback_iproxy,
        } => match connect_usbmux(Path::new(USBMUXD_SOCKET_PATH), serial.as_deref(), *port) {
            Ok(ep) => Ok(ep),
            Err(err) if *fallback_iproxy => {
                connect_iproxy_fallback(*port, DEFAULT_CONNECT_TIMEOUT).map_err(|_| err)
            }
            Err(err) => Err(err),
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn run_single_connection(
    mut reader: StreamEndpoint,
    client_name: &str,
    stop: &Arc<AtomicBool>,
    snapshot: &Arc<Mutex<SessionSnapshot>>,
    control: &Arc<ControlSlot>,
    desired: &Mutex<Vec<ControlMessage>>,
    tracker: &mut StatsTracker,
    video: &mut VideoPipeline,
    audio: &AudioPipeline,
) -> Option<String> {
    let writer = match reader.try_clone() {
        Ok(ep) => ep,
        Err(err) => return Some(format!("không thể nhân bản stream: {err}")),
    };
    let _ = reader.set_read_timeout(Some(Duration::from_millis(500)));

    let (tx, rx) = mpsc::channel::<ControlMessage>();
    let _ = tx.send(ControlMessage::hello(client_name));
    {
        // Giữ khóa tới khi mở kênh lệnh để không lọt thay đổi nào ở giữa.
        let guard = desired.lock().unwrap_or_else(|p| p.into_inner());
        for message in guard.iter() {
            let _ = tx.send(message.clone());
        }
        control.set(Some(tx));
    }
    // Bỏ lỗi ghi hình còn sót từ kết nối trước.
    let _ = video.take_error();

    let conn_stop = Arc::new(AtomicBool::new(false));
    let writer_stop = Arc::clone(&conn_stop);
    let global_stop = Arc::clone(stop);
    let writer_handle = thread::Builder::new()
        .name("icam-writer".to_string())
        .spawn(move || run_writer(writer, rx, writer_stop, global_stop))
        .ok();

    let mut exit_reason: Option<String> = None;
    let mut reader = PatientReader {
        inner: &mut reader,
        stop,
        last_data: Instant::now(),
    };

    while !stop.load(Ordering::SeqCst) {
        let frame = match read_frame(&mut reader) {
            Ok(frame) => frame,
            Err(err) => {
                if !stop.load(Ordering::SeqCst) {
                    exit_reason = Some(format!("ngắt luồng đọc: {err}"));
                }
                break;
            }
        };

        tracker.record_packet(&frame.header, &frame.payload);
        let header = frame.header;

        match header.kind {
            StreamKind::Video => {
                if video.push(header, frame.payload) {
                    let _ = control.send(ControlMessage::RequestKeyframe);
                }
            }
            StreamKind::Audio => {
                audio.push(header, frame.payload);
                update_snapshot(snapshot, |snap| {
                    snap.audio_last_at = Some(Instant::now());
                });
            }
            StreamKind::Control => {
                if let Ok(msg) = ControlMessage::from_json_bytes(&frame.payload) {
                    update_snapshot(snapshot, |snap| {
                        match &msg {
                            ControlMessage::Hello(hello) => {
                                snap.remote_hello = Some(hello.clone());
                            }
                            ControlMessage::Status(status) => {
                                snap.remote_status = Some(status.clone());
                            }
                            _ => {}
                        }
                        snap.last_status = Some(msg);
                    });
                }
            }
            StreamKind::Heartbeat => {}
        }

        let stats = tracker.snapshot();
        update_snapshot(snapshot, |snap| {
            snap.stats = stats;
        });

        if let Some(err) = video.take_error() {
            exit_reason = Some(format!("lỗi video sink: {err}"));
            break;
        }

        if header.is_eos() {
            exit_reason = Some("iPhone đã gửi tín hiệu kết thúc luồng".to_string());
            break;
        }
    }

    conn_stop.store(true, Ordering::SeqCst);
    if let Some(handle) = writer_handle {
        let _ = handle.join();
    }
    exit_reason
}

/// Chờ tiếp khi socket hết giờ giữa chừng, để không mất phần gói đã đọc dở.
struct PatientReader<'a> {
    inner: &'a mut StreamEndpoint,
    stop: &'a AtomicBool,
    last_data: Instant,
}

impl Read for PatientReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.inner.read(buf) {
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    if self.stop.load(Ordering::SeqCst) {
                        return Err(io::Error::other("đã dừng phiên"));
                    }
                    if self.last_data.elapsed() >= IDLE_TIMEOUT {
                        return Err(io::Error::other("iPhone không gửi dữ liệu trong 10 giây"));
                    }
                }
                Ok(read) => {
                    self.last_data = Instant::now();
                    return Ok(read);
                }
                other => return other,
            }
        }
    }
}

fn run_writer(
    mut writer: StreamEndpoint,
    rx: mpsc::Receiver<ControlMessage>,
    conn_stop: Arc<AtomicBool>,
    global_stop: Arc<AtomicBool>,
) {
    let start = Instant::now();
    let mut seq: u32 = 1;
    let mut last_heartbeat = Instant::now();

    while !conn_stop.load(Ordering::SeqCst) && !global_stop.load(Ordering::SeqCst) {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(msg) => {
                let pts_us = start.elapsed().as_micros() as u64;
                if let Ok(frame) = encode_control_frame(seq, pts_us, &msg) {
                    if write_frame(&mut writer, &frame).is_err() {
                        break;
                    }
                    seq = seq.wrapping_add(1);
                    last_heartbeat = Instant::now();
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if last_heartbeat.elapsed() >= Duration::from_secs(2) {
                    let pts_us = start.elapsed().as_micros() as u64;
                    let hb = encode_heartbeat_frame(seq, pts_us);
                    if write_frame(&mut writer, &hb).is_err() {
                        break;
                    }
                    seq = seq.wrapping_add(1);
                    last_heartbeat = Instant::now();
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn sleep_interruptible(duration: Duration, stop: &AtomicBool) -> bool {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline {
        if stop.load(Ordering::SeqCst) {
            return true;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        thread::sleep(remaining.min(Duration::from_millis(100)));
    }
    stop.load(Ordering::SeqCst)
}

fn update_snapshot(snapshot: &Mutex<SessionSnapshot>, f: impl FnOnce(&mut SessionSnapshot)) {
    if let Ok(mut guard) = snapshot.lock() {
        f(&mut guard);
    }
}
