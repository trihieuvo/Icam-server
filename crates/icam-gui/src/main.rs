mod backend;
mod config;
mod state;
mod theme;
mod view;

use std::env;
use std::time::{Duration, Instant};

use icam_protocol::{AudioMode, CameraLens, StreamOrientation, VideoPreset};
use iced::widget::image;
use iced::{Size, Subscription, Task, Theme, clipboard, time, window};

use crate::state::{ConnectionMode, GuiState, Phase};

struct App {
    state: GuiState,
    /// Khung xem trước đã nạp xong vào GPU; giữ tới khi khung sau sẵn sàng để không nháy.
    preview: Option<image::Allocation>,
    uploading: bool,
    advanced_open: bool,
}

#[derive(Debug, Clone)]
pub enum Message {
    Tick,
    FrameReady(Result<image::Allocation, image::Error>),
    CloseRequested(window::Id),
    ToggleConnection,
    Mode(ConnectionMode),
    Address(String),
    Scan,
    Select(usize),
    Refresh,
    Lens(CameraLens),
    Preset(VideoPreset),
    AudioMode(AudioMode),
    Orientation(StreamOrientation),
    Gain(u16),
    ToggleAudio,
    RestartAudio,
    TogglePreview,
    ToggleFfplay,
    ToggleMirror,
    ToggleFocusLock,
    ToggleDim,
    Keyframe,
    VideoDevice(String),
    ToggleAdvanced,
    Copy(String),
}

impl App {
    fn new(initial_wifi_addr: Option<String>) -> Self {
        Self {
            state: GuiState::new(initial_wifi_addr),
            preview: None,
            uploading: false,
            advanced_open: false,
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let state = &mut self.state;
        match message {
            Message::Tick => return self.tick(),
            Message::FrameReady(result) => {
                self.uploading = false;
                if self.state.phase() != Phase::Idle {
                    self.preview = result.ok().or(self.preview.take());
                }
            }
            Message::CloseRequested(id) => {
                state.shutdown();
                return window::close(id);
            }
            Message::ToggleConnection => {
                state.toggle_connection();
                self.preview = None;
            }
            Message::Mode(mode) => state.set_mode(mode),
            Message::Address(text) => state.set_wifi_addr(&text),
            Message::Scan => state.scan_devices(),
            Message::Select(index) => state.select_discovered(index),
            Message::Refresh => state.refresh_environment(),
            Message::Lens(lens) => state.set_lens(lens),
            Message::Preset(preset) => state.set_preset(preset),
            Message::AudioMode(mode) => state.set_audio_mode(mode),
            Message::Orientation(orientation) => state.set_orientation(orientation),
            Message::Gain(percent) => state.set_audio_gain_percent(percent),
            Message::ToggleAudio => state.toggle_audio(),
            Message::RestartAudio => state.restart_audio(),
            Message::TogglePreview => {
                state.toggle_preview();
                self.preview = None;
            }
            Message::ToggleFfplay => state.toggle_external_ffplay(),
            Message::ToggleMirror => state.toggle_mirror_front(),
            Message::ToggleFocusLock => state.toggle_focus_exposure_locked(),
            Message::ToggleDim => state.toggle_dim_screen(),
            Message::Keyframe => state.request_keyframe(),
            Message::VideoDevice(device) => state.set_video_device(device),
            Message::ToggleAdvanced => self.advanced_open = !self.advanced_open,
            Message::Copy(text) => return clipboard::write(text),
        }
        Task::none()
    }

    fn tick(&mut self) -> Task<Message> {
        self.state.poll();
        if self.state.phase() != Phase::Live {
            self.preview = None;
        }
        if self.uploading {
            return Task::none();
        }
        let Some(frame) = self.state.take_pending_preview_frame() else {
            return Task::none();
        };
        self.uploading = true;
        let handle = image::Handle::from_rgba(frame.width, frame.height, frame.rgba);
        image::allocate(handle).map(Message::FrameReady)
    }

    fn view(&self) -> iced::Element<'_, Message> {
        view::view(
            &self.state,
            self.preview.as_ref().map(|a| a.handle().clone()),
            self.advanced_open,
            Instant::now(),
        )
    }

    fn subscription(&self) -> Subscription<Message> {
        // Đang chạy thì làm mới theo nhịp hình, lúc rảnh thì thưa hơn.
        let interval = if self.state.phase() == Phase::Idle {
            Duration::from_millis(150)
        } else {
            Duration::from_millis(33)
        };
        Subscription::batch([
            time::every(interval).map(|_| Message::Tick),
            window::close_requests().map(Message::CloseRequested),
        ])
    }
}

fn main() -> iced::Result {
    let initial_wifi_addr = env::args()
        .nth(1)
        .or_else(|| env::var("ICAM_WIFI_ADDR").ok());

    let mut app = iced::application(
        move || App::new(initial_wifi_addr.clone()),
        App::update,
        App::view,
    )
    .title("Icam Server")
    .theme(|_: &App| Theme::Dark)
    .subscription(App::subscription)
    .default_font(theme::REGULAR)
    .window(window::Settings {
        size: Size::new(1080.0, 720.0),
        min_size: Some(Size::new(420.0, 480.0)),
        exit_on_close_request: false,
        platform_specific: window::settings::PlatformSpecific {
            application_id: "icam-gui".to_string(),
            ..Default::default()
        },
        ..window::Settings::default()
    })
    .antialiasing(true);
    for font in theme::FONT_FILES {
        app = app.font(font);
    }
    app.run()
}
