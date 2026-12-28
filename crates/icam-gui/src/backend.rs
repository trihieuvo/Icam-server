//! Luồng nền làm mọi việc có thể chặn: mở/đóng phiên, quét thiết bị, kiểm tra máy.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use icam_core::{
    AudioSink, DiscoveredDevice, NullAudioSink, NullVideoSink, SessionConfig, SessionController,
    StreamSession, VideoSink, discover_all,
};
use icam_linux::{
    AudioGainControl, EnvironmentReport, LazyPipeWireMicSink, PipeWireMicConfig, PreviewConfig,
    PreviewFrameSlot, V4l2Config, V4l2FfmpegSink, probe_environment,
};

/// Mọi thứ cần để mở một phiên, chụp lại tại lúc bấm nút.
pub struct ConnectJob {
    pub config: SessionConfig,
    pub video_device: Option<String>,
    pub preview: Option<PreviewFrameSlot>,
    pub ffmpeg: bool,
    pub audio_ready: bool,
    pub audio_gain: AudioGainControl,
    pub audio_active: Arc<AtomicBool>,
}

enum Command {
    Start(u64, Box<ConnectJob>),
    Stop,
}

pub enum Event {
    Started {
        generation: u64,
        controller: SessionController,
        notice: Option<String>,
    },
    Scanned(Vec<DiscoveredDevice>),
    Probed(Box<EnvironmentReport>),
}

pub struct Backend {
    commands: Option<Sender<Command>>,
    events_tx: Sender<Event>,
    events: Receiver<Event>,
    worker: Option<JoinHandle<()>>,
}

impl Backend {
    pub fn new() -> Self {
        let (commands, command_rx) = mpsc::channel();
        let (events_tx, events) = mpsc::channel();
        let worker_events = events_tx.clone();
        let worker = thread::Builder::new()
            .name("icam-gui-backend".to_string())
            .spawn(move || run(command_rx, &worker_events))
            .ok();
        Self {
            commands: Some(commands),
            events_tx,
            events,
            worker,
        }
    }

    pub fn start(&self, generation: u64, job: ConnectJob) {
        self.send(Command::Start(generation, Box::new(job)));
    }

    pub fn stop(&self) {
        self.send(Command::Stop);
    }

    pub fn scan(&self) {
        let events = self.events_tx.clone();
        thread::spawn(move || {
            let _ = events.send(Event::Scanned(discover_all()));
        });
    }

    pub fn probe(&self) {
        let events = self.events_tx.clone();
        thread::spawn(move || {
            let _ = events.send(Event::Probed(Box::new(probe_environment())));
        });
    }

    pub fn try_event(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    /// Đóng phiên và chờ dọn xong micro ảo, `ffmpeg` trước khi thoát.
    pub fn shutdown(&mut self) {
        self.commands.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    fn send(&self, command: Command) {
        if let Some(commands) = &self.commands {
            let _ = commands.send(command);
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run(commands: Receiver<Command>, events: &Sender<Event>) {
    let mut session: Option<(SessionController, JoinHandle<()>)> = None;
    let stop = |session: &mut Option<(SessionController, JoinHandle<()>)>| {
        if let Some((controller, handle)) = session.take() {
            controller.stop();
            let _ = handle.join();
        }
    };

    for command in &commands {
        stop(&mut session);
        if let Command::Start(generation, job) = command {
            let (controller, handle, notice) = open(*job);
            let _ = events.send(Event::Started {
                generation,
                controller: controller.clone(),
                notice,
            });
            session = Some((controller, handle));
        }
    }
    stop(&mut session);
}

fn open(job: ConnectJob) -> (SessionController, JoinHandle<()>, Option<String>) {
    let mut notes = Vec::new();

    let preview_config = job.preview.as_ref().map(|_| PreviewConfig::default());
    let video_config = match (&job.video_device, preview_config) {
        (Some(device), Some(preview)) => Some(V4l2Config::new(device).with_preview(preview)),
        (Some(device), None) => Some(V4l2Config::new(device)),
        (None, Some(preview)) if job.ffmpeg => Some(V4l2Config::preview_only(preview)),
        _ => None,
    };
    let video: Box<dyn VideoSink> = match video_config {
        Some(config) => match V4l2FfmpegSink::spawn_with_preview(&config, job.preview) {
            Ok(sink) => Box::new(sink),
            Err(err) => {
                notes.push(format!("Không mở được luồng hình: {err}"));
                Box::new(NullVideoSink)
            }
        },
        None => Box::new(NullVideoSink),
    };

    let audio: Box<dyn AudioSink> = if job.audio_ready {
        let mic = PipeWireMicConfig::default();
        match LazyPipeWireMicSink::new(
            mic.clone(),
            job.audio_gain.clone(),
            Arc::clone(&job.audio_active),
        ) {
            Ok(sink) => Box::new(sink),
            // Giữ sink chờ để thử lại khi có tiếng, lỗi sẽ hiện trên giao diện.
            Err(err) => {
                notes.push(format!("Chưa tạo được micro ảo: {err}"));
                Box::new(LazyPipeWireMicSink::deferred(
                    mic,
                    job.audio_gain,
                    job.audio_active,
                ))
            }
        }
    } else {
        Box::new(NullAudioSink)
    };

    let (controller, handle) = StreamSession::start(job.config, video, audio);
    let notice = (!notes.is_empty()).then(|| notes.join(" · "));
    (controller, handle, notice)
}
