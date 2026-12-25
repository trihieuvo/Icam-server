use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, Context, FocusHandle, FontWeight, KeyBinding, KeyDownEvent, MouseButton, ObjectFit,
    RenderImage, SharedString, Window, actions, div, img, prelude::*, px, rgb,
};
use icam_linux::{AUDIO_GAIN_PRESETS, PreviewConfig, PreviewFrame};
use icam_protocol::{AudioMode, CameraLens, StreamOrientation, VideoPreset};
use image::{Frame, RgbaImage};

use crate::state::{ConnectionMode, GuiState, audio_bar_fraction, format_bytes};

actions!(
    wifi_input,
    [WifiBackspace, WifiDelete, WifiClear, WifiPaste, WifiSubmit]
);

/// Đăng ký phím tắt cho ô nhập địa chỉ Wi-Fi trong GPUI.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", WifiBackspace, Some("WifiInput")),
        KeyBinding::new("shift-backspace", WifiBackspace, Some("WifiInput")),
        KeyBinding::new("ctrl-backspace", WifiClear, Some("WifiInput")),
        KeyBinding::new("delete", WifiDelete, Some("WifiInput")),
        KeyBinding::new("ctrl-v", WifiPaste, Some("WifiInput")),
        KeyBinding::new("ctrl-u", WifiClear, Some("WifiInput")),
        KeyBinding::new("enter", WifiSubmit, Some("WifiInput")),
    ]);
}

/// Kiểm tra một sự kiện phím có phải thao tác xóa lùi / xóa ký tự hay không.
pub fn is_delete_key(key: &str, key_char: Option<&str>) -> bool {
    key.eq_ignore_ascii_case("backspace")
        || key.eq_ignore_ascii_case("delete")
        || matches!(key_char, Some("\u{8}" | "\u{7f}"))
}

const BG_CANVAS: u32 = 0x0f1115;
const BG_SURFACE: u32 = 0x171b22;
const BG_CONTROL: u32 = 0x212733;
const BG_PREVIEW: u32 = 0x000000;
const BORDER_SUBTLE: u32 = 0x2d3545;
const TEXT_PRIMARY: u32 = 0xf1f5f9;
const TEXT_MUTED: u32 = 0x94a3b8;
const ACCENT_GREEN: u32 = 0x22c55e;
const ACCENT_GREEN_DIM: u32 = 0x14532d;
const STATUS_WARN: u32 = 0xf59e0b;
const STATUS_DANGER: u32 = 0xef4444;

fn frame_to_render_image(frame: PreviewFrame) -> Option<Arc<RenderImage>> {
    let rgba = RgbaImage::from_raw(frame.width, frame.height, frame.bgra)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(rgba)])))
}

/// Cửa sổ chính của `icam-gui` dựng trên `gpui 0.3.0`.
pub struct IcamGuiApp {
    state: GuiState,
    wifi_focus: FocusHandle,
    current_preview: Option<Arc<RenderImage>>,
}

impl IcamGuiApp {
    pub fn new(initial_wifi_addr: Option<String>, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            let mut tick: u8 = 0;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(33))
                    .await;
                tick = tick.saturating_add(1);
                let should_refresh_stats = tick >= 8;
                if should_refresh_stats {
                    tick = 0;
                }
                let updated = this.update(cx, |view, cx| {
                    let has_preview = view.state.has_pending_preview();
                    if should_refresh_stats || has_preview {
                        view.state.refresh_snapshot();
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();

        Self {
            state: GuiState::new(initial_wifi_addr),
            wifi_focus: cx.focus_handle(),
            current_preview: None,
        }
    }

    fn on_wifi_backspace(
        &mut self,
        _: &WifiBackspace,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.state.backspace_wifi_addr() {
            cx.notify();
        }
        cx.stop_propagation();
    }

    fn on_wifi_delete(&mut self, _: &WifiDelete, _window: &mut Window, cx: &mut Context<Self>) {
        if self.state.backspace_wifi_addr() {
            cx.notify();
        }
        cx.stop_propagation();
    }

    fn on_wifi_clear(&mut self, _: &WifiClear, _window: &mut Window, cx: &mut Context<Self>) {
        self.state.clear_wifi_addr();
        cx.notify();
        cx.stop_propagation();
    }

    fn on_wifi_paste(&mut self, _: &WifiPaste, _window: &mut Window, cx: &mut Context<Self>) {
        let pasted = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .is_some_and(|text| self.state.append_wifi_text(&text));
        if pasted {
            cx.notify();
        }
        cx.stop_propagation();
    }

    fn on_wifi_submit(&mut self, _: &WifiSubmit, _window: &mut Window, cx: &mut Context<Self>) {
        self.state.set_mode(ConnectionMode::Wifi);
        self.state.connect();
        cx.notify();
        cx.stop_propagation();
    }

    fn on_wifi_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keystroke = &event.keystroke;
        let key = keystroke.key.as_str();
        let mods = &keystroke.modifiers;

        if mods.control || mods.platform {
            if key.eq_ignore_ascii_case("v") {
                let pasted = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .is_some_and(|text| self.state.append_wifi_text(&text));
                if pasted {
                    cx.notify();
                }
                cx.stop_propagation();
            } else if key.eq_ignore_ascii_case("u")
                || is_delete_key(key, keystroke.key_char.as_deref())
            {
                self.state.clear_wifi_addr();
                cx.notify();
                cx.stop_propagation();
            }
            return;
        }

        if mods.alt {
            return;
        }

        if is_delete_key(key, keystroke.key_char.as_deref()) {
            if self.state.backspace_wifi_addr() {
                cx.notify();
            }
            cx.stop_propagation();
        } else if key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return") {
            self.state.set_mode(ConnectionMode::Wifi);
            self.state.connect();
            cx.notify();
            cx.stop_propagation();
        } else if let Some(ch) = keystroke.key_char.as_deref() {
            if self.state.append_wifi_text(ch) {
                cx.notify();
                cx.stop_propagation();
            }
        } else if key.len() == 1 && self.state.append_wifi_text(key) {
            cx.notify();
            cx.stop_propagation();
        }
    }

    fn status_badge(&self, label: &'static str, ready: bool) -> impl IntoElement {
        let dot_color = if ready { ACCENT_GREEN } else { STATUS_WARN };
        let value = if ready { "Sẵn sàng" } else { "Thiếu" };

        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .bg(rgb(BG_CONTROL))
            .border_1()
            .border_color(rgb(BORDER_SUBTLE))
            .rounded_md()
            .text_xs()
            .child(div().w(px(8.0)).h(px(8.0)).rounded_lg().bg(rgb(dot_color)))
            .child(div().text_color(rgb(TEXT_MUTED)).child(label))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(TEXT_PRIMARY))
                    .child(value),
            )
    }

    fn stat_card(&self, title: &'static str, value: String) -> impl IntoElement {
        div()
            .flex_1()
            .min_w(px(100.0))
            .flex()
            .flex_col()
            .gap_1()
            .px_3()
            .py_2()
            .bg(rgb(BG_CONTROL))
            .border_1()
            .border_color(rgb(BORDER_SUBTLE))
            .rounded_md()
            .child(div().text_xs().text_color(rgb(TEXT_MUTED)).child(title))
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(TEXT_PRIMARY))
                    .child(value),
            )
    }
}

const fn toggle_colors(selected: bool) -> (u32, u32) {
    if selected {
        (ACCENT_GREEN_DIM, ACCENT_GREEN)
    } else {
        (BG_CONTROL, BORDER_SUBTLE)
    }
}

impl Render for IcamGuiApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.state.is_active();
        let preview_enabled = self.state.preview_enabled;

        if !preview_enabled || !active {
            if let Some(old) = self.current_preview.take() {
                let _ = window.drop_image(old);
            }
        } else if let Some(old) = self
            .state
            .take_pending_preview_frame()
            .and_then(frame_to_render_image)
            .and_then(|new_img| self.current_preview.replace(new_img))
        {
            let _ = window.drop_image(old);
        }

        let preview_cfg = PreviewConfig::default();
        let preview_frames = self.state.preview_frames_received;
        let preview_image = self.current_preview.as_ref().map(Arc::clone);
        let preview_dot_color = if preview_image.is_some() {
            ACCENT_GREEN
        } else if preview_enabled && active {
            STATUS_WARN
        } else {
            TEXT_MUTED
        };
        let preview_status_text = if !preview_enabled {
            "Đã tắt".to_string()
        } else if !active {
            "Chưa kết nối".to_string()
        } else if preview_image.is_some() {
            format!("{preview_frames} khung")
        } else {
            "Đang chờ khung hình...".to_string()
        };
        let preview_placeholder = if !preview_enabled {
            "Xem trước trực tiếp đang tắt (bấm \"Bật xem trước\" để hiển thị)."
        } else if !active {
            "Chưa kết nối iPhone."
        } else {
            "Đang chờ khung hình đầu tiên từ iPhone..."
        };
        let preview_toggle_label = if preview_enabled {
            "Tắt xem trước"
        } else {
            "Bật xem trước"
        };
        let (preview_bg, preview_border) = toggle_colors(preview_enabled);
        let ffplay_running = self.state.is_ffplay_running();
        let ffplay_label = if ffplay_running {
            "Đóng ffplay"
        } else {
            "Mở ffplay"
        };
        let (ffplay_bg, ffplay_border) = toggle_colors(ffplay_running);

        let video_ready = self.state.env_report.video_ready();
        let audio_ready = self.state.env_report.audio_ready();
        let usb_ready = self.state.env_report.usb_ready();
        let wifi_focused = self.wifi_focus.is_focused(window);

        let connect_label = if active {
            "Ngắt kết nối"
        } else {
            "Kết nối"
        };
        let connect_bg = if active { STATUS_DANGER } else { ACCENT_GREEN };
        let connect_text = if active { TEXT_PRIMARY } else { 0x052e16 };

        let snap = &self.state.snapshot;
        let state_label = snap.state.label();
        let endpoint_label = if snap.endpoint.is_empty() {
            match self.state.mode {
                ConnectionMode::Usb => "USB /var/run/usbmuxd".to_string(),
                ConnectionMode::Wifi => self.state.wifi_addr.clone(),
            }
        } else {
            snap.endpoint.clone()
        };

        let remote_info = if snap.remote_hello.is_some() || snap.remote_status.is_some() {
            let device_name = snap
                .remote_hello
                .as_ref()
                .map(|h| h.device_name.clone())
                .unwrap_or_else(|| "iPhone".to_string());
            let app_version = snap
                .remote_hello
                .as_ref()
                .map(|h| format!("v{}", h.app_version))
                .unwrap_or_else(|| "-".to_string());
            let battery = snap
                .remote_status
                .as_ref()
                .and_then(|s| s.battery_percent)
                .map(|pct| format!("{pct}%"))
                .unwrap_or_else(|| "N/A".to_string());
            let thermal = snap
                .remote_status
                .as_ref()
                .and_then(|s| s.thermal_state.clone())
                .unwrap_or_else(|| "N/A".to_string());
            let dropped = snap
                .remote_status
                .as_ref()
                .map(|s| s.dropped_frames.to_string())
                .unwrap_or_else(|| "0".to_string());
            Some((device_name, app_version, battery, thermal, dropped))
        } else {
            None
        };

        let fps_text = format!("{:.1}", snap.stats.fps);
        let bitrate_text = format!("{:.0} kbps", snap.stats.bitrate_kbps);
        let packets_text = format!(
            "{} / {}",
            snap.stats.video_packets, snap.stats.dropped_packets
        );
        let bytes_text = format_bytes(snap.stats.total_bytes);

        let mic_fraction = audio_bar_fraction(snap.stats.audio_level.peak);
        let mic_bar_width = 220.0 * mic_fraction;
        let mic_percent = format!("{:.0}%", mic_fraction * 100.0);

        let mode = self.state.mode;
        let selected_lens = self.state.selected_lens;
        let selected_preset = self.state.selected_preset;
        let audio_enabled = self.state.audio_enabled;
        let audio_mode = self.state.audio_mode;
        let audio_gain_percent = self.state.audio_gain_percent;
        let orientation = self.state.orientation;
        let mirror_front = self.state.mirror_front;
        let focus_exposure_locked = self.state.focus_exposure_locked;
        let dim_screen = self.state.dim_screen;
        let note_text = self.state.note.clone();
        let video_dev_text = self.state.video_device.clone();
        let video_devices = self.state.env_report.video_devices.clone();

        let wifi_display = if wifi_focused {
            format!("{}|", self.state.wifi_addr)
        } else if self.state.wifi_addr.is_empty() {
            "192.168.1.50:54321".to_string()
        } else {
            self.state.wifi_addr.clone()
        };
        let wifi_text_color = if self.state.wifi_addr.is_empty() && !wifi_focused {
            TEXT_MUTED
        } else {
            TEXT_PRIMARY
        };
        let wifi_border_color = if wifi_focused {
            ACCENT_GREEN
        } else {
            BORDER_SUBTLE
        };

        let discovered_rows: Vec<(usize, String)> = self
            .state
            .discovered
            .iter()
            .enumerate()
            .map(|(idx, dev)| {
                (
                    idx,
                    format!(
                        "[{}] {} ({}:{})",
                        dev.transport.label(),
                        dev.name,
                        dev.address,
                        dev.port
                    ),
                )
            })
            .collect();

        let (usb_bg, usb_border) = toggle_colors(mode == ConnectionMode::Usb);
        let (wifi_bg, wifi_border) = toggle_colors(mode == ConnectionMode::Wifi);
        let (audio_bg, audio_border) = toggle_colors(audio_enabled);
        let (aeaf_bg, aeaf_border) = toggle_colors(focus_exposure_locked);
        let (mirror_bg, mirror_border) = toggle_colors(mirror_front);
        let (dim_bg, dim_border) = toggle_colors(dim_screen);

        let preview_stage = match preview_image {
            Some(preview) => div()
                .w_full()
                .h(px(280.0))
                .bg(rgb(BG_PREVIEW))
                .border_1()
                .border_color(rgb(BORDER_SUBTLE))
                .rounded_md()
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    img(preview)
                        .w_full()
                        .h(px(280.0))
                        .object_fit(ObjectFit::Contain),
                ),
            None => div()
                .w_full()
                .h(px(280.0))
                .bg(rgb(BG_PREVIEW))
                .border_1()
                .border_color(rgb(BORDER_SUBTLE))
                .rounded_md()
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(TEXT_MUTED))
                        .child(preview_placeholder),
                ),
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .bg(rgb(BG_CANVAS))
            .text_color(rgb(TEXT_PRIMARY))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .child("Icam Server"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child(format!("Camera ảo: {video_dev_text} | {state_label}")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap_2()
                            .child(self.status_badge("Video", video_ready))
                            .child(self.status_badge("Audio", audio_ready))
                            .child(self.status_badge("USB", usb_ready))
                            .child(
                                div()
                                    .id("btn-refresh-env")
                                    .px_3()
                                    .py_1()
                                    .bg(rgb(BG_CONTROL))
                                    .border_1()
                                    .border_color(rgb(BORDER_SUBTLE))
                                    .rounded_md()
                                    .text_xs()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.state.refresh_environment();
                                        cx.notify();
                                    }))
                                    .child("Kiểm tra lại"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .bg(rgb(BG_SURFACE))
                    .border_1()
                    .border_color(rgb(BORDER_SUBTLE))
                    .rounded_lg()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .w(px(8.0))
                                            .h(px(8.0))
                                            .rounded_lg()
                                            .bg(rgb(preview_dot_color)),
                                    )
                                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(
                                        format!(
                                            "Xem trước trực tiếp ({}x{})",
                                            preview_cfg.width, preview_cfg.height
                                        ),
                                    ))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(TEXT_MUTED))
                                            .child(preview_status_text),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id("btn-toggle-preview")
                                            .px_3()
                                            .py_1()
                                            .rounded_md()
                                            .border_1()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .cursor_pointer()
                                            .bg(rgb(preview_bg))
                                            .border_color(rgb(preview_border))
                                            .on_click(cx.listener(|this, _event, _window, cx| {
                                                this.state.toggle_preview();
                                                cx.notify();
                                            }))
                                            .child(preview_toggle_label),
                                    )
                                    .child(
                                        div()
                                            .id("btn-open-ffplay")
                                            .px_3()
                                            .py_1()
                                            .bg(rgb(ffplay_bg))
                                            .border_1()
                                            .border_color(rgb(ffplay_border))
                                            .rounded_md()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _event, _window, cx| {
                                                this.state.toggle_external_ffplay();
                                                cx.notify();
                                            }))
                                            .child(ffplay_label),
                                    ),
                            ),
                    )
                    .child(preview_stage),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .p_3()
                            .bg(rgb(BG_SURFACE))
                            .border_1()
                            .border_color(rgb(BORDER_SUBTLE))
                            .rounded_lg()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .id("mode-usb")
                                                    .px_3()
                                                    .py_1()
                                                    .rounded_md()
                                                    .border_1()
                                                    .text_xs()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .cursor_pointer()
                                                    .bg(rgb(usb_bg))
                                                    .border_color(rgb(usb_border))
                                                    .on_click(cx.listener(
                                                        |this, _event, _window, cx| {
                                                            this.state
                                                                .set_mode(ConnectionMode::Usb);
                                                            cx.notify();
                                                        },
                                                    ))
                                                    .child("USB (usbmuxd)"),
                                            )
                                            .child(
                                                div()
                                                    .id("mode-wifi")
                                                    .px_3()
                                                    .py_1()
                                                    .rounded_md()
                                                    .border_1()
                                                    .text_xs()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .cursor_pointer()
                                                    .bg(rgb(wifi_bg))
                                                    .border_color(rgb(wifi_border))
                                                    .on_click(cx.listener(
                                                        |this, _event, _window, cx| {
                                                            this.state
                                                                .set_mode(ConnectionMode::Wifi);
                                                            cx.notify();
                                                        },
                                                    ))
                                                    .child("Wi-Fi LAN"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .id("btn-scan")
                                                    .px_3()
                                                    .py_1()
                                                    .bg(rgb(BG_CONTROL))
                                                    .border_1()
                                                    .border_color(rgb(BORDER_SUBTLE))
                                                    .rounded_md()
                                                    .text_xs()
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(
                                                        |this, _event, _window, cx| {
                                                            this.state.scan_devices();
                                                            cx.notify();
                                                        },
                                                    ))
                                                    .child("Quét thiết bị"),
                                            )
                                            .child(
                                                div()
                                                    .id("btn-connect")
                                                    .px_3()
                                                    .py_1()
                                                    .bg(rgb(connect_bg))
                                                    .text_color(rgb(connect_text))
                                                    .rounded_md()
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(
                                                        |this, _event, _window, cx| {
                                                            this.state.toggle_connection();
                                                            cx.notify();
                                                        },
                                                    ))
                                                    .child(connect_label),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .text_xs()
                                    .child(
                                        div().text_color(rgb(TEXT_MUTED)).child("Địa chỉ Wi-Fi:"),
                                    )
                                    .child(
                                        div()
                                            .id("wifi-addr-input")
                                            .key_context("WifiInput")
                                            .track_focus(&self.wifi_focus)
                                            .min_w(px(210.0))
                                            .px_3()
                                            .py_1()
                                            .bg(rgb(BG_CONTROL))
                                            .border_1()
                                            .border_color(rgb(wifi_border_color))
                                            .rounded_md()
                                            .text_color(rgb(wifi_text_color))
                                            .cursor_pointer()
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _ev, window, cx| {
                                                    window.focus(&this.wifi_focus, cx);
                                                    cx.notify();
                                                }),
                                            )
                                            .on_action(cx.listener(Self::on_wifi_backspace))
                                            .on_action(cx.listener(Self::on_wifi_delete))
                                            .on_action(cx.listener(Self::on_wifi_clear))
                                            .on_action(cx.listener(Self::on_wifi_paste))
                                            .on_action(cx.listener(Self::on_wifi_submit))
                                            .on_key_down(cx.listener(Self::on_wifi_key_down))
                                            .child(wifi_display),
                                    )
                                    .child(
                                        div()
                                            .id("btn-wifi-backspace")
                                            .px_2()
                                            .py_1()
                                            .bg(rgb(BG_CONTROL))
                                            .border_1()
                                            .border_color(rgb(BORDER_SUBTLE))
                                            .rounded_md()
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _ev, window, cx| {
                                                window.focus(&this.wifi_focus, cx);
                                                this.state.backspace_wifi_addr();
                                                cx.notify();
                                            }))
                                            .child("Lùi"),
                                    )
                                    .child(
                                        div()
                                            .id("btn-wifi-clear")
                                            .px_2()
                                            .py_1()
                                            .bg(rgb(BG_CONTROL))
                                            .border_1()
                                            .border_color(rgb(BORDER_SUBTLE))
                                            .rounded_md()
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _ev, window, cx| {
                                                window.focus(&this.wifi_focus, cx);
                                                this.state.clear_wifi_addr();
                                                cx.notify();
                                            }))
                                            .child("Xóa"),
                                    )
                                    .child(
                                        div()
                                            .id("btn-wifi-paste")
                                            .px_2()
                                            .py_1()
                                            .bg(rgb(BG_CONTROL))
                                            .border_1()
                                            .border_color(rgb(BORDER_SUBTLE))
                                            .rounded_md()
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _ev, window, cx| {
                                                window.focus(&this.wifi_focus, cx);
                                                if let Some(text) = cx
                                                    .read_from_clipboard()
                                                    .and_then(|item| item.text())
                                                {
                                                    this.state.append_wifi_text(&text);
                                                }
                                                cx.notify();
                                            }))
                                            .child("Dán"),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child("Đích:")
                                    .child(
                                        div()
                                            .text_color(rgb(TEXT_PRIMARY))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(endpoint_label),
                                    )
                                    .child("| Ctrl+V dán | Ctrl+U xóa | Enter kết nối"),
                            )
                            .children((!video_devices.is_empty()).then(|| {
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(TEXT_MUTED))
                                            .child("Thiết bị video:"),
                                    )
                                    .children(video_devices.into_iter().map(|dev| {
                                        let (bg, border) = toggle_colors(dev == video_dev_text);
                                        let dev_click = dev.clone();
                                        div()
                                            .id(SharedString::from(format!("video-dev-{dev}")))
                                            .px_2()
                                            .py_1()
                                            .rounded_md()
                                            .border_1()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .cursor_pointer()
                                            .bg(rgb(bg))
                                            .border_color(rgb(border))
                                            .on_click(cx.listener(
                                                move |this, _event, _window, cx| {
                                                    this.state.set_video_device(dev_click.clone());
                                                    cx.notify();
                                                },
                                            ))
                                            .child(dev)
                                    }))
                            }))
                            .children(discovered_rows.into_iter().map(|(idx, text)| {
                                div()
                                    .id(SharedString::from(format!("discovered-{idx}")))
                                    .px_2()
                                    .py_1()
                                    .bg(rgb(BG_CONTROL))
                                    .border_1()
                                    .border_color(rgb(BORDER_SUBTLE))
                                    .rounded_sm()
                                    .text_xs()
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        this.state.select_discovered(idx);
                                        cx.notify();
                                    }))
                                    .child(text)
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .p_3()
                            .bg(rgb(BG_SURFACE))
                            .border_1()
                            .border_color(rgb(BORDER_SUBTLE))
                            .rounded_lg()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap_2()
                                    .child(self.stat_card("FPS", fps_text))
                                    .child(self.stat_card("Bitrate", bitrate_text)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap_2()
                                    .child(self.stat_card("Gói nhận / Rớt", packets_text))
                                    .child(self.stat_card("Tổng dữ liệu", bytes_text)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(TEXT_MUTED))
                                            .child("Mức micro:"),
                                    )
                                    .child(
                                        div()
                                            .w(px(220.0))
                                            .h(px(10.0))
                                            .bg(rgb(BG_CONTROL))
                                            .border_1()
                                            .border_color(rgb(BORDER_SUBTLE))
                                            .rounded_sm()
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .w(px(mic_bar_width))
                                                    .h(px(10.0))
                                                    .bg(rgb(ACCENT_GREEN)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(TEXT_PRIMARY))
                                            .child(mic_percent),
                                    ),
                            ),
                    ),
            )
            .children(
                remote_info.map(|(device_name, app_version, battery, thermal, dropped)| {
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_4()
                        .px_3()
                        .py_2()
                        .bg(rgb(BG_SURFACE))
                        .border_1()
                        .border_color(rgb(ACCENT_GREEN))
                        .rounded_lg()
                        .text_xs()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(TEXT_PRIMARY))
                                .child(format!("iPhone: {device_name} ({app_version})")),
                        )
                        .child(
                            div()
                                .text_color(rgb(TEXT_MUTED))
                                .child(format!("Pin: {battery}")),
                        )
                        .child(
                            div()
                                .text_color(rgb(TEXT_MUTED))
                                .child(format!("Nhiệt độ: {thermal}")),
                        )
                        .child(
                            div()
                                .text_color(rgb(TEXT_MUTED))
                                .child(format!("Drop (iOS): {dropped}")),
                        )
                }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .bg(rgb(BG_SURFACE))
                    .border_1()
                    .border_color(rgb(BORDER_SUBTLE))
                    .rounded_lg()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child("Ống kính:"),
                            )
                            .children(CameraLens::ALL.into_iter().map(|lens| {
                                let (bg, border) = toggle_colors(lens == selected_lens);
                                div()
                                    .id(SharedString::from(format!("lens-{}", lens.label())))
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .bg(rgb(bg))
                                    .border_color(rgb(border))
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        this.state.set_lens(lens);
                                        cx.notify();
                                    }))
                                    .child(lens.label())
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child("Chất lượng:"),
                            )
                            .children(VideoPreset::ALL.into_iter().map(|preset| {
                                let (bg, border) = toggle_colors(preset == selected_preset);
                                div()
                                    .id(SharedString::from(format!("preset-{}", preset.label())))
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .bg(rgb(bg))
                                    .border_color(rgb(border))
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        this.state.set_preset(preset);
                                        cx.notify();
                                    }))
                                    .child(preset.label())
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child("Hướng xoay:"),
                            )
                            .children(StreamOrientation::ALL.into_iter().map(|item| {
                                let (bg, border) = toggle_colors(item == orientation);
                                div()
                                    .id(SharedString::from(format!("orient-{}", item.label())))
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .bg(rgb(bg))
                                    .border_color(rgb(border))
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        this.state.set_orientation(item);
                                        cx.notify();
                                    }))
                                    .child(item.label())
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child("Chế độ Micro:"),
                            )
                            .children(AudioMode::ALL.into_iter().map(|item| {
                                let (bg, border) = toggle_colors(item == audio_mode);
                                div()
                                    .id(SharedString::from(format!("audio-mode-{}", item.label())))
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .bg(rgb(bg))
                                    .border_color(rgb(border))
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        this.state.set_audio_mode(item);
                                        cx.notify();
                                    }))
                                    .child(item.label())
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child("Khuếch đại:"),
                            )
                            .children(AUDIO_GAIN_PRESETS.into_iter().map(|pct| {
                                let (bg, border) = toggle_colors(pct == audio_gain_percent);
                                let label = format!("{:.1}x", f32::from(pct) / 100.0);
                                div()
                                    .id(SharedString::from(format!("audio-gain-{pct}")))
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .bg(rgb(bg))
                                    .border_color(rgb(border))
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        this.state.set_audio_gain_percent(pct);
                                        cx.notify();
                                    }))
                                    .child(label)
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                div()
                                    .id("btn-audio")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .bg(rgb(audio_bg))
                                    .border_color(rgb(audio_border))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.state.toggle_audio();
                                        cx.notify();
                                    }))
                                    .child(if audio_enabled {
                                        "Micro: Bật"
                                    } else {
                                        "Micro: Tắt"
                                    }),
                            )
                            .child(
                                div()
                                    .id("btn-aeaf")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .bg(rgb(aeaf_bg))
                                    .border_color(rgb(aeaf_border))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.state.toggle_focus_exposure_locked();
                                        cx.notify();
                                    }))
                                    .child(if focus_exposure_locked {
                                        "Khoá AE/AF: Bật"
                                    } else {
                                        "Khoá AE/AF: Tắt"
                                    }),
                            )
                            .child(
                                div()
                                    .id("btn-mirror")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .bg(rgb(mirror_bg))
                                    .border_color(rgb(mirror_border))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.state.toggle_mirror_front();
                                        cx.notify();
                                    }))
                                    .child(if mirror_front {
                                        "Lật gương trước: Bật"
                                    } else {
                                        "Lật gương trước: Tắt"
                                    }),
                            )
                            .child(
                                div()
                                    .id("btn-dim")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .bg(rgb(dim_bg))
                                    .border_color(rgb(dim_border))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.state.toggle_dim_screen();
                                        cx.notify();
                                    }))
                                    .child(if dim_screen {
                                        "Dim Screen: Bật"
                                    } else {
                                        "Dim Screen: Tắt"
                                    }),
                            )
                            .child(
                                div()
                                    .id("btn-keyframe")
                                    .px_3()
                                    .py_1()
                                    .bg(rgb(BG_CONTROL))
                                    .border_1()
                                    .border_color(rgb(BORDER_SUBTLE))
                                    .rounded_md()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.state.request_keyframe();
                                        cx.notify();
                                    }))
                                    .child("Request Keyframe"),
                            ),
                    ),
            )
            .child(
                div()
                    .px_3()
                    .py_2()
                    .bg(rgb(BG_SURFACE))
                    .border_1()
                    .border_color(rgb(BORDER_SUBTLE))
                    .rounded_md()
                    .text_xs()
                    .text_color(rgb(TEXT_MUTED))
                    .child(note_text),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::is_delete_key;

    #[test]
    fn recognizes_backspace_and_delete_variants() {
        assert!(is_delete_key("backspace", None));
        assert!(is_delete_key("BackSpace", None));
        assert!(is_delete_key("delete", None));
        assert!(is_delete_key("Delete", None));
        assert!(is_delete_key("", Some("\u{8}")));
        assert!(is_delete_key("", Some("\u{7f}")));
        assert!(!is_delete_key("enter", None));
        assert!(!is_delete_key("a", Some("a")));
    }
}
