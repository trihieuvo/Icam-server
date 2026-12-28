//! Bố cục giao diện. Cửa sổ hẹp thì cột bên xuống dưới và cả trang cuộn.

use std::time::Instant;

use icam_linux::AUDIO_GAIN_PRESETS;
use icam_protocol::{AudioMode, CameraLens, StreamOrientation, VideoPreset};
use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    Column, Row, button, column, container, image, pick_list, responsive, row, scrollable, space,
    stack, text, text_input, toggler, tooltip,
};
use iced::{Color, ContentFit, Element, Fill, Length, Padding, Shrink};

use crate::Message;
use crate::state::{ConnectionMode, GuiState, Phase, audio_meter_level, format_bytes};
use crate::theme::{self, Icon, icon};

const SIDE_WIDTH: f32 = 310.0;
const NARROW: f32 = 780.0;
const V4L2_COMMAND: &str =
    "sudo modprobe v4l2loopback devices=1 video_nr=2 card_label=\"Icam Camera\" exclusive_caps=1";

type El<'a> = Element<'a, Message>;

pub fn view<'a>(
    state: &'a GuiState,
    preview: Option<image::Handle>,
    advanced_open: bool,
    now: Instant,
) -> El<'a> {
    let body = responsive(move |size| {
        if size.width < NARROW {
            let inner = column![
                stage(
                    state,
                    preview.clone(),
                    now,
                    size.width - 28.0,
                    f32::INFINITY
                ),
                side(state, advanced_open),
            ]
            .spacing(10)
            .padding(14);
            scrollable(inner).style(theme::scroll).height(Fill).into()
        } else {
            let left_width = size.width - SIDE_WIDTH - 42.0;
            let left = scrollable(
                container(stage(
                    state,
                    preview.clone(),
                    now,
                    left_width,
                    size.height - 110.0,
                ))
                .padding(14),
            )
            .style(theme::scroll)
            .width(Fill)
            .height(Fill);
            let right = scrollable(container(side(state, advanced_open)).padding(Padding {
                top: 14.0,
                right: 14.0,
                bottom: 14.0,
                left: 0.0,
            }))
            .style(theme::scroll)
            .width(SIDE_WIDTH + 14.0)
            .height(Fill);
            row![left, right].into()
        }
    });

    container(column![header(state, now), divider(), body])
        .style(theme::fill(theme::CANVAS, 0.0))
        .width(Fill)
        .height(Fill)
        .into()
}

fn divider<'a>() -> El<'a> {
    container(space().width(Fill).height(1))
        .style(theme::fill(theme::LINE, 0.0))
        .into()
}

fn label<'a>(value: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(value).size(12).color(theme::MUTED)
}

fn caption<'a>(value: &'a str) -> El<'a> {
    text(value.to_uppercase())
        .size(10.5)
        .font(theme::SEMIBOLD)
        .color(theme::MUTED)
        .into()
}

fn card<'a>(content: Column<'a, Message>) -> El<'a> {
    container(content.spacing(10))
        .padding(12)
        .width(Fill)
        .style(theme::boxed(theme::CARD, theme::LINE, 14.0))
        .into()
}

fn action<'a>(glyph: Icon, value: &'a str, message: Message) -> El<'a> {
    button(
        row![
            icon(glyph, 14.0, theme::TEXT),
            text(value).size(12).font(theme::MEDIUM)
        ]
        .spacing(6)
        .align_y(Vertical::Center),
    )
    .padding([6, 11])
    .style(theme::secondary)
    .on_press(message)
    .into()
}

fn hint<'a>(content: El<'a>, value: &'a str) -> El<'a> {
    tooltip(
        content,
        container(text(value).size(12))
            .padding([4, 8])
            .style(theme::boxed(theme::RAISED, theme::LINE_STRONG, 7.0)),
        tooltip::Position::Top,
    )
    .into()
}

// ----- Thanh tiêu đề -----

fn missing_parts(state: &GuiState) -> usize {
    let report = &state.env_report;
    usize::from(!report.video_ready())
        + usize::from(!report.audio_ready())
        + usize::from(state.mode == ConnectionMode::Usb && !report.usb_ready())
}

fn header<'a>(state: &GuiState, now: Instant) -> El<'a> {
    let (status, tint) = match state.phase() {
        Phase::Idle => ("Chưa kết nối".to_string(), theme::TEXT_SOFT),
        Phase::Connecting => ("Đang kết nối".to_string(), theme::AMBER_TEXT),
        Phase::Retrying => ("Đang thử lại".to_string(), theme::RED_TEXT),
        Phase::Live => {
            let seconds = state
                .snapshot
                .connected_at
                .map_or(0, |at| now.saturating_duration_since(at).as_secs());
            (
                format!("Đang chạy {:02}:{:02}", seconds / 60, seconds % 60),
                theme::GREEN,
            )
        }
    };

    let logo = container(icon(Icon::Camera, 18.0, theme::CANVAS))
        .padding(6)
        .style(theme::fill(theme::GREEN, 9.0));
    let pill = container(
        row![
            container(space().width(7).height(7)).style(theme::fill(tint, 4.0)),
            text(status).size(12).font(theme::MEDIUM).color(tint),
        ]
        .spacing(7)
        .align_y(Vertical::Center),
    )
    .padding([4, 11])
    .style(theme::boxed(theme::RAISED, theme::LINE, 20.0));

    let missing = missing_parts(state);
    let health: El<'a> = if missing == 0 {
        label("Máy tính sẵn sàng").into()
    } else {
        row![
            icon(Icon::Warning, 14.0, theme::AMBER_TEXT),
            text(format!("Thiếu {missing} mục"))
                .size(12)
                .color(theme::AMBER_TEXT)
        ]
        .spacing(6)
        .align_y(Vertical::Center)
        .into()
    };
    let refresh = button(icon(Icon::Refresh, 16.0, theme::TEXT_SOFT))
        .padding(7)
        .style(theme::secondary)
        .on_press(Message::Refresh);

    row![
        logo,
        text("Icam").size(15).font(theme::BOLD),
        pill,
        space().width(Fill),
        health,
        hint(refresh.into(), "Kiểm tra lại máy tính"),
    ]
    .spacing(10)
    .padding([12, 16])
    .align_y(Vertical::Center)
    .into()
}

// ----- Cột hình -----

fn stage<'a>(
    state: &'a GuiState,
    preview: Option<image::Handle>,
    now: Instant,
    width: f32,
    max_height: f32,
) -> El<'a> {
    let mut content = Column::new().spacing(10);
    for item in alerts(state, now) {
        content = content.push(item);
    }
    content = content.push(screen(
        state,
        preview,
        // Chừa chỗ cho dải số liệu khi cửa sổ thấp.
        (width * 9.0 / 16.0).min(max_height).max(230.0),
    ));
    if state.phase() == Phase::Live {
        content = content.push(metrics(state, now));
    }
    if let Some(notice) = &state.notice {
        content = content.push(label(notice.as_str()));
    }
    content.width(Fill).into()
}

fn alert_box<'a>(
    danger: bool,
    glyph: Icon,
    title: &'a str,
    body: String,
    extra: Option<String>,
    actions: Vec<El<'a>>,
) -> El<'a> {
    let tint = if danger {
        theme::RED_TEXT
    } else {
        theme::AMBER_TEXT
    };
    let mut content = column![
        text(title).size(13).font(theme::SEMIBOLD),
        text(body).size(12).color(theme::TEXT_SOFT),
    ]
    .spacing(6)
    .width(Fill);
    if let Some(extra) = extra {
        content = content.push(
            container(text(extra).size(11.5).font(theme::MONO))
                .padding([8, 10])
                .width(Fill)
                .style(theme::fill(theme::SUNKEN, 8.0)),
        );
    }
    if !actions.is_empty() {
        content = content.push(Row::with_children(actions).spacing(6).wrap());
    }
    container(row![icon(glyph, 20.0, tint), content].spacing(11))
        .padding(12)
        .width(Fill)
        .style(theme::alert(danger))
        .into()
}

fn alerts<'a>(state: &'a GuiState, now: Instant) -> Vec<El<'a>> {
    let mut list = Vec::new();
    let phase = state.phase();
    let report = &state.env_report;
    let snapshot = &state.snapshot;

    if matches!(phase, Phase::Connecting | Phase::Retrying)
        && let Some(error) = &snapshot.last_error
    {
        let (advice, other_mode, other_label, other_icon) = match state.mode {
            ConnectionMode::Wifi => (
                "Mở app Icam, để màn hình iPhone sáng, dùng cùng mạng Wi-Fi.",
                ConnectionMode::Usb,
                "Dùng cáp USB",
                Icon::Usb,
            ),
            ConnectionMode::Usb => (
                "Cắm cáp, mở khóa iPhone, bấm Tin cậy máy này và mở app Icam.",
                ConnectionMode::Wifi,
                "Dùng Wi-Fi",
                Icon::Wifi,
            ),
        };
        let tries = match snapshot.attempt {
            0 => "Đang thử lại.".to_string(),
            n => format!("Đang thử lần {n}."),
        };
        list.push(alert_box(
            true,
            Icon::Warning,
            "Không kết nối được iPhone",
            format!("{advice} {tries}"),
            Some(error.clone()),
            vec![
                action(Icon::Search, "Tìm lại iPhone", Message::Scan),
                action(other_icon, other_label, Message::Mode(other_mode)),
                action(Icon::Copy, "Chép lỗi", Message::Copy(error.clone())),
            ],
        ));
    }

    if !report.ffmpeg_available {
        list.push(alert_box(
            false,
            Icon::Warning,
            "Thiếu ffmpeg",
            "Chưa xem trước và chưa có camera ảo được. Cài gói ffmpeg rồi kiểm tra lại."
                .to_string(),
            None,
            Vec::new(),
        ));
    } else if !report.video_ready() {
        list.push(alert_box(
            false,
            Icon::Warning,
            "Chưa có camera ảo",
            "Zoom, OBS, trình duyệt chưa thấy camera. Xem trước và micro vẫn dùng được. Chạy lệnh này rồi kiểm tra lại:"
                .to_string(),
            Some(V4L2_COMMAND.to_string()),
            vec![action(
                Icon::Copy,
                "Chép lệnh",
                Message::Copy(V4L2_COMMAND.to_string()),
            )],
        ));
    }

    if !report.audio_ready() {
        list.push(alert_box(
            false,
            Icon::MicOff,
            "Chưa tạo được micro ảo",
            "Cần PipeWire cùng pactl và pw-cat. Xem docs/LINUX_SETUP.md.".to_string(),
            None,
            Vec::new(),
        ));
    } else if state.audio_enabled
        && phase == Phase::Live
        && let Some(error) = &snapshot.audio_error
    {
        list.push(alert_box(
            true,
            Icon::MicOff,
            "Micro ảo gặp lỗi",
            "Hình vẫn chạy. Máy tính sẽ tự thử lại.".to_string(),
            Some(error.clone()),
            vec![action(Icon::Copy, "Chép lỗi", Message::Copy(error.clone()))],
        ));
    } else if state.audio_silent(now) {
        list.push(alert_box(
            false,
            Icon::Mic,
            "Không nhận được tiếng từ iPhone",
            "Đã hơn 5 giây không có tiếng. Kiểm tra quyền Micro của Icam trong Cài đặt trên iPhone."
                .to_string(),
            None,
            vec![action(Icon::Refresh, "Bật lại micro", Message::RestartAudio)],
        ));
    }

    list
}

fn badge<'a>(content: String, tint: Color) -> El<'a> {
    container(text(content).size(11).font(theme::SEMIBOLD).color(tint))
        .padding([4, 9])
        .style(theme::fill(
            Color {
                a: 0.8,
                ..theme::SUNKEN
            },
            8.0,
        ))
        .into()
}

fn placeholder<'a>(state: &GuiState) -> El<'a> {
    let (glyph, tint, title, detail) = match state.phase() {
        Phase::Idle => (
            Icon::Phone,
            theme::GREEN,
            "Chờ iPhone",
            "1. Mở app Icam   2. Cắm cáp hoặc chung Wi-Fi   3. Bấm Kết nối",
        ),
        Phase::Connecting => (
            Icon::Refresh,
            theme::AMBER,
            "Đang kết nối",
            "Đang mở đường truyền tới iPhone",
        ),
        Phase::Retrying => (Icon::Wifi, theme::RED_TEXT, "Mất kết nối", "Đang thử lại"),
        Phase::Live if !state.preview_enabled => (
            Icon::EyeOff,
            theme::MUTED,
            "Đã ẩn xem trước",
            "Camera ảo và micro vẫn chạy",
        ),
        Phase::Live => (
            Icon::Camera,
            theme::GREEN,
            "Đang chờ khung hình đầu tiên",
            "",
        ),
    };
    let content = column![
        container(icon(glyph, 24.0, tint))
            .padding(14)
            .style(theme::boxed(theme::RAISED, theme::LINE_STRONG, 16.0)),
        text(title).size(15).font(theme::SEMIBOLD),
        label(detail).align_x(Horizontal::Center),
    ]
    .spacing(10)
    .align_x(Horizontal::Center);
    container(content)
        .center(Fill)
        .padding(Padding {
            top: 12.0,
            right: 14.0,
            bottom: 54.0,
            left: 14.0,
        })
        .into()
}

fn dock_button<'a>(content: El<'a>, selected: bool, message: Message) -> El<'a> {
    button(container(content).center_x(Shrink).center_y(20))
        .padding([5, 9])
        .style(theme::dock(selected))
        .on_press(message)
        .into()
}

fn dock<'a>(state: &GuiState) -> El<'a> {
    let mut bar = Row::new().spacing(3).align_y(Vertical::Center);
    for lens in CameraLens::ALL {
        let name = match lens {
            CameraLens::Front => "Trước",
            other => other.label(),
        };
        bar = bar.push(dock_button(
            text(name).size(12).font(theme::SEMIBOLD).into(),
            state.selected_lens == lens,
            Message::Lens(lens),
        ));
    }
    bar = bar
        .push(container(space().width(1).height(20)).style(theme::fill(theme::LINE_STRONG, 0.0)));
    let (mic, mic_tint) = if state.audio_enabled {
        (Icon::Mic, theme::TEXT_SOFT)
    } else {
        (Icon::MicOff, theme::RED_TEXT)
    };
    let eye = if state.preview_enabled {
        Icon::Eye
    } else {
        Icon::EyeOff
    };
    for (glyph, tint, tip, message) in [
        (mic, mic_tint, "Bật hoặc tắt micro", Message::ToggleAudio),
        (
            eye,
            theme::TEXT_SOFT,
            "Ẩn hoặc hiện xem trước",
            Message::TogglePreview,
        ),
        (
            Icon::PopOut,
            theme::TEXT_SOFT,
            "Mở cửa sổ riêng",
            Message::ToggleFfplay,
        ),
    ] {
        bar = bar.push(hint(
            dock_button(icon(glyph, 16.0, tint).into(), false, message),
            tip,
        ));
    }
    container(bar)
        .padding(4)
        .style(theme::boxed(
            Color {
                a: 0.86,
                ..theme::SUNKEN
            },
            theme::LINE_STRONG,
            13.0,
        ))
        .into()
}

fn screen<'a>(state: &GuiState, preview: Option<image::Handle>, height: f32) -> El<'a> {
    let live = preview.is_some();
    let picture: El<'a> = match preview {
        Some(handle) => image(handle)
            .width(Fill)
            .height(Fill)
            .content_fit(ContentFit::Contain)
            .into(),
        None => placeholder(state),
    };

    let mut layers = stack![picture].width(Fill).height(Fill);
    if live {
        let size = match state.selected_preset {
            VideoPreset::P720_30 => "720p",
            VideoPreset::P1080_30 | VideoPreset::P1080_60 => "1080p",
        };
        let badges = row![
            badge("● TRỰC TIẾP".to_string(), theme::GREEN),
            space().width(Fill),
            badge(
                format!("{size} · {:.0} fps", state.snapshot.stats.fps),
                theme::TEXT_SOFT
            ),
        ];
        layers = layers.push(container(badges).padding(10).width(Fill));
    }
    layers = layers.push(
        container(dock(state))
            .padding(10)
            .width(Fill)
            .height(Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Bottom),
    );

    container(layers)
        .padding(1)
        .width(Fill)
        .height(Length::Fixed(height))
        .style(theme::boxed(Color::BLACK, theme::LINE, 14.0))
        .into()
}

fn metric<'a>(glyph: Icon, name: &'a str, value: El<'a>, portion: u16) -> El<'a> {
    column![
        row![icon(glyph, 12.0, theme::MUTED), caption(name)]
            .spacing(5)
            .align_y(Vertical::Center),
        container(value).height(20).align_y(Vertical::Center),
    ]
    .spacing(5)
    .padding([7, 12])
    .width(Length::FillPortion(portion))
    .into()
}

fn metric_value<'a>(value: String) -> El<'a> {
    text(value).size(15).font(theme::MONO).into()
}

fn metrics<'a>(state: &GuiState, now: Instant) -> El<'a> {
    const BARS: u16 = 12;
    let snapshot = &state.snapshot;
    let fresh = snapshot
        .audio_last_at
        .is_some_and(|at| now.saturating_duration_since(at).as_secs_f32() < 1.0);
    let level = if fresh && state.audio_enabled {
        audio_meter_level(snapshot.stats.audio_level.peak)
    } else {
        0.0
    };
    let mic: El<'a> = if !state.audio_enabled {
        label("Đã tắt").into()
    } else if state.audio_silent(now) {
        text("Im lặng").size(15).color(theme::AMBER_TEXT).into()
    } else {
        let mut meter = Row::new().spacing(2);
        for bar in 0..BARS {
            let lit = f32::from(bar) < level * f32::from(BARS);
            let tint = match (lit, bar >= BARS - 3) {
                (false, _) => theme::LINE,
                (true, true) => theme::AMBER,
                (true, false) => theme::GREEN,
            };
            meter =
                meter.push(container(space().width(Fill).height(14)).style(theme::fill(tint, 2.0)));
        }
        meter.into()
    };

    let status = snapshot.remote_status.as_ref();
    let battery = status
        .and_then(|s| s.battery_percent)
        .map_or_else(|| "--".to_string(), |pct| format!("{pct}%"));
    let dropped = status.map_or_else(|| "--".to_string(), |s| s.dropped_frames.to_string());

    container(row![
        metric(Icon::Mic, "Micro", mic, 14),
        metric(
            Icon::Network,
            "Mạng",
            metric_value(
                format!("{:.1} Mbps", snapshot.stats.bitrate_kbps / 1000.0).replace('.', ",")
            ),
            12
        ),
        metric(Icon::Battery, "Pin", metric_value(battery), 8),
        metric(Icon::Drop, "Rớt khung", metric_value(dropped), 10),
    ])
    .padding([4, 0])
    .width(Fill)
    .style(theme::boxed(theme::CARD, theme::LINE, 14.0))
    .into()
}

// ----- Cột bên -----

fn side<'a>(state: &'a GuiState, advanced_open: bool) -> El<'a> {
    column![
        connection_card(state),
        media_card(state),
        advanced_card(state, advanced_open)
    ]
    .spacing(10)
    .width(Fill)
    .into()
}

fn tile<'a>(glyph: Icon, name: &'a str, mode: ConnectionMode, current: ConnectionMode) -> El<'a> {
    let selected = mode == current;
    let tint = if selected { theme::TEXT } else { theme::MUTED };
    button(
        container(
            row![
                icon(glyph, 16.0, tint),
                text(name).size(12.5).font(theme::SEMIBOLD)
            ]
            .spacing(7)
            .align_y(Vertical::Center),
        )
        .center_x(Fill),
    )
    .padding(10)
    .width(Fill)
    .style(theme::tile(selected))
    .on_press(Message::Mode(mode))
    .into()
}

fn row_box<'a>(content: Row<'a, Message>) -> El<'a> {
    container(content.spacing(8).align_y(Vertical::Center))
        .padding([8, 10])
        .width(Fill)
        .style(theme::boxed(theme::SUNKEN, theme::LINE, 10.0))
        .into()
}

fn connection_card<'a>(state: &'a GuiState) -> El<'a> {
    let phase = state.phase();
    let mut content = column![caption("Kết nối")];

    if matches!(phase, Phase::Idle | Phase::Retrying) {
        content = content.push(
            row![
                tile(Icon::Usb, "Cáp USB", ConnectionMode::Usb, state.mode),
                tile(Icon::Wifi, "Wi-Fi", ConnectionMode::Wifi, state.mode),
            ]
            .spacing(8),
        );
        let search = button(icon(Icon::Search, 16.0, theme::TEXT_SOFT))
            .padding(10)
            .style(theme::secondary)
            .on_press_maybe((!state.scanning).then_some(Message::Scan));
        let search = hint(search.into(), "Tìm iPhone");
        content = content.push(
            match state.mode {
                ConnectionMode::Wifi => row![
                    text_input("192.168.1.50:54321", &state.wifi_addr)
                        .on_input(Message::Address)
                        .on_submit(Message::ToggleConnection)
                        .font(theme::MONO)
                        .size(12.5)
                        .padding(10)
                        .style(theme::input),
                    search
                ],
                ConnectionMode::Usb => row![
                    container(label("iPhone cắm cáp được tự nhận"))
                        .width(Fill)
                        .padding([10, 2]),
                    search
                ],
            }
            .spacing(6)
            .align_y(Vertical::Center),
        );

        if state.scanning {
            content = content.push(label("Đang tìm iPhone…"));
        } else {
            for (index, device) in state.discovered.iter().enumerate() {
                content = content.push(
                    button(row_box(row![
                        icon(Icon::Phone, 16.0, theme::TEXT_SOFT),
                        text(device.name.as_str()).size(12).width(Fill),
                        label(device.transport.label()),
                    ]))
                    .padding(0)
                    .style(theme::plain)
                    .on_press(Message::Select(index)),
                );
            }
        }
    } else {
        let (glyph, name, target) = match state.mode {
            ConnectionMode::Usb => (Icon::Usb, "Cáp USB", String::new()),
            ConnectionMode::Wifi => (Icon::Wifi, "Wi-Fi", state.wifi_addr.clone()),
        };
        content = content.push(row_box(row![
            icon(glyph, 16.0, theme::TEXT_SOFT),
            text(name).size(12),
            space().width(Fill),
            text(target).size(12).font(theme::MONO).color(theme::MUTED),
        ]));
        if let Some(hello) = &state.snapshot.remote_hello {
            let heat = state
                .snapshot
                .remote_status
                .as_ref()
                .and_then(|s| s.thermal_state.as_deref())
                .and_then(|value| match value {
                    "fair" => Some(" · máy hơi ấm"),
                    "serious" => Some(" · máy nóng"),
                    "critical" => Some(" · máy quá nóng"),
                    _ => None,
                })
                .unwrap_or("");
            content = content.push(label(format!("{}{heat}", hello.device_name)));
        }
    }

    let (name, message_style): (&str, fn(&iced::Theme, button::Status) -> button::Style) =
        match phase {
            Phase::Idle => ("Kết nối", theme::primary),
            Phase::Connecting => ("Hủy", theme::danger),
            Phase::Retrying | Phase::Live => ("Ngắt kết nối", theme::danger),
        };
    let tint = if phase == Phase::Idle {
        theme::CANVAS
    } else {
        theme::RED_TEXT
    };
    content = content.push(
        button(
            container(
                row![
                    icon(Icon::Power, 16.0, tint),
                    text(name).size(14).font(theme::BOLD)
                ]
                .spacing(8)
                .align_y(Vertical::Center),
            )
            .center_x(Fill),
        )
        .padding(11)
        .width(Fill)
        .style(message_style)
        .on_press(Message::ToggleConnection),
    );
    card(content)
}

/// Nhóm lựa chọn liền nhau, chỉ một ô được chọn.
fn segmented<'a>(options: impl IntoIterator<Item = (String, bool, Message)>) -> El<'a> {
    let mut bar = Row::new().spacing(2);
    for (name, selected, message) in options {
        bar = bar.push(
            button(container(text(name).size(12).font(theme::MEDIUM)).center_x(Fill))
                .padding([6, 4])
                .width(Fill)
                .style(theme::segment(selected))
                .on_press(message),
        );
    }
    container(bar)
        .padding(3)
        .style(theme::boxed(theme::SUNKEN, theme::LINE, 10.0))
        .into()
}

fn field<'a>(name: &'a str, control: El<'a>) -> El<'a> {
    column![label(name), control].spacing(5).into()
}

fn switch<'a>(name: &'a str, on: bool, message: Message) -> El<'a> {
    row![
        text(name).size(12.5).width(Fill),
        toggler(on)
            .size(20)
            .style(theme::switch)
            .on_toggle(move |_| message.clone()),
    ]
    .spacing(8)
    .align_y(Vertical::Center)
    .into()
}

fn media_card<'a>(state: &GuiState) -> El<'a> {
    card(column![
        caption("Hình và tiếng"),
        field(
            "Chất lượng",
            segmented(VideoPreset::ALL.map(|preset| (
                preset.label().to_string(),
                state.selected_preset == preset,
                Message::Preset(preset),
            ))),
        ),
        switch("Micro", state.audio_enabled, Message::ToggleAudio),
        field(
            "Khuếch đại",
            segmented(AUDIO_GAIN_PRESETS.map(|percent| {
                let gain = f32::from(percent) / 100.0;
                (
                    format!("{gain}x").replace('.', ","),
                    state.audio_gain_percent == percent,
                    Message::Gain(percent),
                )
            })),
        ),
    ])
}

fn advanced_card<'a>(state: &'a GuiState, open: bool) -> El<'a> {
    let toggle = button(
        row![
            icon(Icon::Sliders, 16.0, theme::TEXT),
            text("Tùy chỉnh thêm").font(theme::SEMIBOLD).size(13),
            space().width(Fill),
            label(if open { "Thu gọn" } else { "Mở" }),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
    )
    .padding(0)
    .width(Fill)
    .style(theme::plain)
    .on_press(Message::ToggleAdvanced);

    let mut content = column![toggle];
    if !open {
        return card(content);
    }

    content = content
        .push(field(
            "Xử lý tiếng",
            segmented(AudioMode::ALL.map(|mode| {
                let name = match mode {
                    AudioMode::Raw => "Âm gốc",
                    AudioMode::VoiceChat => "Lọc ồn",
                };
                (
                    name.to_string(),
                    state.audio_mode == mode,
                    Message::AudioMode(mode),
                )
            })),
        ))
        .push(field(
            "Xoay hình",
            segmented(StreamOrientation::ALL.map(|item| {
                (
                    item.label().to_string(),
                    state.orientation == item,
                    Message::Orientation(item),
                )
            })),
        ))
        .push(switch(
            "Lật gương camera trước",
            state.mirror_front,
            Message::ToggleMirror,
        ))
        .push(switch(
            "Khóa nét và độ sáng",
            state.focus_exposure_locked,
            Message::ToggleFocusLock,
        ))
        .push(switch(
            "Làm tối màn hình iPhone",
            state.dim_screen,
            Message::ToggleDim,
        ));

    if !state.env_report.video_devices.is_empty() {
        content = content.push(field(
            "Camera ảo",
            pick_list(
                state.env_report.video_devices.as_slice(),
                Some(state.video_device.clone()),
                Message::VideoDevice,
            )
            .width(Fill)
            .text_size(12)
            .style(theme::select)
            .into(),
        ));
    }
    content = content.push(action(Icon::Refresh, "Làm mới hình", Message::Keyframe));

    if state.phase() == Phase::Live {
        let stats = &state.snapshot.stats;
        let app = state
            .snapshot
            .remote_hello
            .as_ref()
            .map(|h| format!(" · app iPhone {}", h.app_version))
            .unwrap_or_default();
        content = content.push(label(format!(
            "Đã nhận {} · {} gói hình{app}",
            format_bytes(stats.total_bytes),
            stats.video_packets,
        )));
    }
    card(content)
}
