use std::time::Duration;

use gpui::{Context, FontWeight, SharedString, Window, div, prelude::*, px, rgb};
use icam_protocol::{CameraLens, VideoPreset};

use crate::state::{ConnectionMode, GuiState, audio_bar_fraction, format_bytes};

const BG_CANVAS: u32 = 0x0f1115;
const BG_SURFACE: u32 = 0x171b22;
const BG_CONTROL: u32 = 0x212733;
const BORDER_SUBTLE: u32 = 0x2d3545;
const TEXT_PRIMARY: u32 = 0xf1f5f9;
const TEXT_MUTED: u32 = 0x94a3b8;
const ACCENT_GREEN: u32 = 0x22c55e;
const ACCENT_GREEN_DIM: u32 = 0x14532d;
const STATUS_WARN: u32 = 0xf59e0b;
const STATUS_DANGER: u32 = 0xef4444;

/// Cửa sổ chính của `icam-gui` dựng trên `gpui 0.3.0`.
pub struct IcamGuiApp {
    state: GuiState,
}

impl IcamGuiApp {
    pub fn new(initial_wifi_addr: Option<String>, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let updated = this.update(cx, |view, cx| {
                    view.state.refresh_snapshot();
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();

        Self {
            state: GuiState::new(initial_wifi_addr),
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
            .min_w(px(130.0))
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .bg(rgb(BG_CONTROL))
            .border_1()
            .border_color(rgb(BORDER_SUBTLE))
            .rounded_md()
            .child(div().text_xs().text_color(rgb(TEXT_MUTED)).child(title))
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(TEXT_PRIMARY))
                    .child(value),
            )
    }
}

impl Render for IcamGuiApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.state.is_active();
        let video_ready = self.state.env_report.video_ready();
        let audio_ready = self.state.env_report.audio_ready();
        let usb_ready = self.state.env_report.usb_ready();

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

        let fps_text = format!("{:.1}", snap.stats.fps);
        let bitrate_text = format!("{:.0} kbps", snap.stats.bitrate_kbps);
        let packets_text = format!(
            "{} / {}",
            snap.stats.video_packets, snap.stats.dropped_packets
        );
        let bytes_text = format_bytes(snap.stats.total_bytes);

        let mic_fraction = audio_bar_fraction(snap.stats.audio_level.peak);
        let mic_bar_width = 240.0 * mic_fraction;
        let mic_percent = format!("{:.0}%", mic_fraction * 100.0);

        let mode = self.state.mode;
        let selected_lens = self.state.selected_lens;
        let selected_preset = self.state.selected_preset;
        let audio_enabled = self.state.audio_enabled;
        let dim_screen = self.state.dim_screen;
        let note_text = self.state.note.clone();
        let video_dev_text = self.state.video_device.clone();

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

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_5()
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
                    .gap_3()
                    .p_4()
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
                                    .gap_2()
                                    .child(
                                        div()
                                            .id("mode-usb")
                                            .px_3()
                                            .py_2()
                                            .rounded_md()
                                            .border_1()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .cursor_pointer()
                                            .bg(rgb(if mode == ConnectionMode::Usb {
                                                ACCENT_GREEN_DIM
                                            } else {
                                                BG_CONTROL
                                            }))
                                            .border_color(rgb(if mode == ConnectionMode::Usb {
                                                ACCENT_GREEN
                                            } else {
                                                BORDER_SUBTLE
                                            }))
                                            .on_click(cx.listener(|this, _event, _window, cx| {
                                                this.state.set_mode(ConnectionMode::Usb);
                                                cx.notify();
                                            }))
                                            .child("USB (usbmuxd)"),
                                    )
                                    .child(
                                        div()
                                            .id("mode-wifi")
                                            .px_3()
                                            .py_2()
                                            .rounded_md()
                                            .border_1()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .cursor_pointer()
                                            .bg(rgb(if mode == ConnectionMode::Wifi {
                                                ACCENT_GREEN_DIM
                                            } else {
                                                BG_CONTROL
                                            }))
                                            .border_color(rgb(if mode == ConnectionMode::Wifi {
                                                ACCENT_GREEN
                                            } else {
                                                BORDER_SUBTLE
                                            }))
                                            .on_click(cx.listener(|this, _event, _window, cx| {
                                                this.state.set_mode(ConnectionMode::Wifi);
                                                cx.notify();
                                            }))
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
                                            .py_2()
                                            .bg(rgb(BG_CONTROL))
                                            .border_1()
                                            .border_color(rgb(BORDER_SUBTLE))
                                            .rounded_md()
                                            .text_sm()
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _event, _window, cx| {
                                                this.state.scan_devices();
                                                cx.notify();
                                            }))
                                            .child("Quét thiết bị"),
                                    )
                                    .child(
                                        div()
                                            .id("btn-connect")
                                            .px_4()
                                            .py_2()
                                            .bg(rgb(connect_bg))
                                            .text_color(rgb(connect_text))
                                            .rounded_md()
                                            .text_sm()
                                            .font_weight(FontWeight::BOLD)
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _event, _window, cx| {
                                                this.state.toggle_connection();
                                                cx.notify();
                                            }))
                                            .child(connect_label),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .text_color(rgb(TEXT_MUTED))
                            .child("Đích kết nối:")
                            .child(
                                div()
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(endpoint_label),
                            ),
                    )
                    .children(discovered_rows.into_iter().map(|(idx, text)| {
                        div()
                            .id(SharedString::from(format!("discovered-{idx}")))
                            .px_3()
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
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_4()
                    .bg(rgb(BG_SURFACE))
                    .border_1()
                    .border_color(rgb(BORDER_SUBTLE))
                    .rounded_lg()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap_3()
                            .child(self.stat_card("FPS", fps_text))
                            .child(self.stat_card("Bitrate", bitrate_text))
                            .child(self.stat_card("Gói nhận / Rớt", packets_text))
                            .child(self.stat_card("Tổng dữ liệu", bytes_text)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child("Mức micro:"),
                            )
                            .child(
                                div()
                                    .w(px(240.0))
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
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_4()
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
                                let selected = lens == selected_lens;
                                div()
                                    .id(SharedString::from(format!("lens-{}", lens.label())))
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .bg(rgb(if selected {
                                        ACCENT_GREEN_DIM
                                    } else {
                                        BG_CONTROL
                                    }))
                                    .border_color(rgb(if selected {
                                        ACCENT_GREEN
                                    } else {
                                        BORDER_SUBTLE
                                    }))
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        this.state.set_lens(lens);
                                        cx.notify();
                                    }))
                                    .child(lens.label())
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
                                    .child("Chất lượng:"),
                            )
                            .children(VideoPreset::ALL.into_iter().map(|preset| {
                                let selected = preset == selected_preset;
                                div()
                                    .id(SharedString::from(format!("preset-{}", preset.label())))
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .bg(rgb(if selected {
                                        ACCENT_GREEN_DIM
                                    } else {
                                        BG_CONTROL
                                    }))
                                    .border_color(rgb(if selected {
                                        ACCENT_GREEN
                                    } else {
                                        BORDER_SUBTLE
                                    }))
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
                            .gap_2()
                            .child(
                                div()
                                    .id("btn-audio")
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .border_1()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .bg(rgb(if audio_enabled {
                                        ACCENT_GREEN_DIM
                                    } else {
                                        BG_CONTROL
                                    }))
                                    .border_color(rgb(if audio_enabled {
                                        ACCENT_GREEN
                                    } else {
                                        BORDER_SUBTLE
                                    }))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.state.toggle_audio();
                                        cx.notify();
                                    }))
                                    .child(if audio_enabled {
                                        "Micro RAW 48kHz: Bật"
                                    } else {
                                        "Micro RAW 48kHz: Tắt"
                                    }),
                            )
                            .child(
                                div()
                                    .id("btn-dim")
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .border_1()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .bg(rgb(if dim_screen {
                                        ACCENT_GREEN_DIM
                                    } else {
                                        BG_CONTROL
                                    }))
                                    .border_color(rgb(if dim_screen {
                                        ACCENT_GREEN
                                    } else {
                                        BORDER_SUBTLE
                                    }))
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
                                    .py_2()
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
