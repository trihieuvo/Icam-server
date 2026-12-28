//! Màu, phông chữ, icon và kiểu widget.

use iced::font::{Family, Weight};
use iced::widget::{button, container, pick_list, scrollable, svg, text_input, toggler};
use iced::{Background, Border, Color, Font, Shadow, Theme, Vector, color};

pub const CANVAS: Color = color!(0x0b0d0c);
pub const CARD: Color = color!(0x141716);
pub const RAISED: Color = color!(0x1a1e1d);
pub const SUNKEN: Color = color!(0x080a09);
pub const LINE: Color = color!(0x242a28);
pub const LINE_STRONG: Color = color!(0x353d3a);
pub const SELECTED: Color = color!(0x2b3230);
pub const TEXT: Color = color!(0xf8fafc);
pub const TEXT_SOFT: Color = color!(0xcfd6d3);
pub const MUTED: Color = color!(0x9aa5a1);
pub const GREEN: Color = color!(0x22c55e);
pub const GREEN_BG: Color = color!(0x0c2418);
pub const AMBER: Color = color!(0xf59e0b);
pub const AMBER_TEXT: Color = color!(0xfcd34d);
pub const RED_TEXT: Color = color!(0xfca5a5);
const RED_BG: Color = color!(0x2c1116);
const RED_LINE: Color = color!(0x70242f);
const AMBER_BG: Color = color!(0x211a0a);
const AMBER_LINE: Color = color!(0x6b5012);

pub const FONT_FILES: [&[u8]; 5] = [
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Inter-Bold.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
];

pub const fn inter(weight: Weight) -> Font {
    Font {
        family: Family::Name("Inter"),
        weight,
        ..Font::DEFAULT
    }
}

pub const REGULAR: Font = inter(Weight::Normal);
pub const MEDIUM: Font = inter(Weight::Medium);
pub const SEMIBOLD: Font = inter(Weight::Semibold);
pub const BOLD: Font = inter(Weight::Bold);
pub const MONO: Font = Font {
    family: Family::Name("JetBrains Mono"),
    ..Font::DEFAULT
};

#[derive(Debug, Clone, Copy)]
pub enum Icon {
    Camera,
    Usb,
    Wifi,
    Mic,
    MicOff,
    Eye,
    EyeOff,
    PopOut,
    Search,
    Refresh,
    Warning,
    Power,
    Sliders,
    Copy,
    Phone,
    Network,
    Battery,
    Drop,
}

impl Icon {
    const fn body(self) -> &'static str {
        match self {
            Self::Camera => {
                r#"<path d="M15 10l6-3v10l-6-3z"/><rect x="3" y="6" width="12" height="12" rx="3"/>"#
            }
            Self::Usb => {
                r#"<path d="M12 21V4M9 7l3-4 3 4M12 17l-5-3v-4M12 14l5-3V8"/><circle cx="7" cy="9" r="1"/><rect x="16" y="6" width="2" height="2"/>"#
            }
            Self::Wifi => {
                r#"<path d="M5 12.5a10 10 0 0 1 14 0M8.5 16a5 5 0 0 1 7 0M2 9a15 15 0 0 1 20 0"/><circle cx="12" cy="19.5" r=".5"/>"#
            }
            Self::Mic => {
                r#"<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3"/>"#
            }
            Self::MicOff => {
                r#"<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3M4 4l16 16"/>"#
            }
            Self::Eye => {
                r#"<path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>"#
            }
            Self::EyeOff => r#"<path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM4 4l16 16"/>"#,
            Self::PopOut => {
                r#"<path d="M14 4h6v6M20 4l-9 9M19 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1h5"/>"#
            }
            Self::Search => r#"<circle cx="11" cy="11" r="7"/><path d="M20 20l-4-4"/>"#,
            Self::Refresh => r#"<path d="M20 11a8 8 0 1 0-2 6M20 4v7h-7"/>"#,
            Self::Warning => r#"<path d="M12 3l10 17H2zM12 9v5M12 17.5v.1"/>"#,
            Self::Power => r#"<path d="M12 3v9M6.5 6.5a8 8 0 1 0 11 0"/>"#,
            Self::Sliders => {
                r#"<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>"#
            }
            Self::Copy => {
                r#"<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V5a1 1 0 0 1 1-1h9"/>"#
            }
            Self::Phone => {
                r#"<rect x="7" y="2" width="10" height="20" rx="3"/><path d="M11 18h2"/>"#
            }
            Self::Network => r#"<path d="M3 17l5-6 4 3 5-8 4 5"/>"#,
            Self::Battery => {
                r#"<rect x="2" y="8" width="17" height="9" rx="2"/><path d="M22 11v3M5 11v3M8 11v3M11 11v3"/>"#
            }
            Self::Drop => r#"<path d="M12 3s6 6.5 6 11a6 6 0 0 1-12 0c0-4.5 6-11 6-11z"/>"#,
        }
    }
}

pub fn icon<'a>(icon: Icon, size: f32, tint: Color) -> svg::Svg<'a> {
    let source = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
        icon.body()
    );
    svg(svg::Handle::from_memory(source.into_bytes()))
        .width(size)
        .height(size)
        .style(move |_: &Theme, _| svg::Style { color: Some(tint) })
}

fn border(color: Color, width: f32, radius: f32) -> Border {
    Border {
        color,
        width,
        radius: radius.into(),
    }
}

pub fn boxed(background: Color, line: Color, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(background)),
        border: border(line, 1.0, radius),
        ..container::Style::default()
    }
}

/// Nền phẳng không viền.
pub fn fill(background: Color, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(background)),
        border: border(Color::TRANSPARENT, 0.0, radius),
        ..container::Style::default()
    }
}

pub fn alert(danger: bool) -> impl Fn(&Theme) -> container::Style {
    if danger {
        boxed(RED_BG, RED_LINE, 12.0)
    } else {
        boxed(AMBER_BG, AMBER_LINE, 12.0)
    }
}

fn button_style(background: Color, text: Color, line: Color, radius: f32) -> button::Style {
    button::Style {
        background: Some(Background::Color(background)),
        text_color: text,
        border: border(line, 1.0, radius),
        ..button::Style::default()
    }
}

/// Nút thường: viền sáng lên khi rê chuột.
pub fn secondary(_: &Theme, status: button::Status) -> button::Style {
    let line = match status {
        button::Status::Hovered | button::Status::Pressed => MUTED,
        _ => LINE_STRONG,
    };
    button_style(RAISED, TEXT, line, 9.0)
}

pub fn primary(_: &Theme, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered | button::Status::Pressed => color!(0x34d46f),
        _ => GREEN,
    };
    button::Style {
        shadow: Shadow {
            color: Color { a: 0.22, ..GREEN },
            offset: Vector::new(0.0, 6.0),
            blur_radius: 18.0,
        },
        ..button_style(background, color!(0x04180c), background, 11.0)
    }
}

pub fn danger(_: &Theme, status: button::Status) -> button::Style {
    let line = match status {
        button::Status::Hovered | button::Status::Pressed => RED_TEXT,
        _ => RED_LINE,
    };
    button_style(RED_BG, RED_TEXT, line, 11.0)
}

/// Một ô trong nhóm chọn liền nhau.
pub fn segment(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let background = if selected {
            SELECTED
        } else if matches!(status, button::Status::Hovered) {
            RAISED
        } else {
            Color::TRANSPARENT
        };
        let text = if selected { TEXT } else { MUTED };
        button_style(background, text, Color::TRANSPARENT, 7.0)
    }
}

/// Nút trên thanh nổi đè lên hình.
pub fn dock(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let (background, text) = if selected {
            (TEXT, CANVAS)
        } else if matches!(status, button::Status::Hovered) {
            (SELECTED, TEXT)
        } else {
            (Color::TRANSPARENT, MUTED)
        };
        button_style(background, text, Color::TRANSPARENT, 9.0)
    }
}

/// Ô chọn cáp USB hoặc Wi-Fi.
pub fn tile(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered);
        if selected {
            button_style(GREEN_BG, TEXT, GREEN, 10.0)
        } else {
            button_style(SUNKEN, MUTED, if hovered { MUTED } else { LINE }, 10.0)
        }
    }
}

/// Nút chỉ có chữ, không nền.
pub fn plain(_: &Theme, _: button::Status) -> button::Style {
    button::Style {
        text_color: TEXT,
        ..button::Style::default()
    }
}

pub fn input(_: &Theme, status: text_input::Status) -> text_input::Style {
    let line = match status {
        text_input::Status::Focused { .. } => GREEN,
        text_input::Status::Hovered => MUTED,
        _ => LINE_STRONG,
    };
    text_input::Style {
        background: Background::Color(SUNKEN),
        border: border(line, 1.0, 10.0),
        icon: MUTED,
        placeholder: MUTED,
        value: TEXT,
        selection: Color { a: 0.35, ..GREEN },
    }
}

pub fn switch(_: &Theme, status: toggler::Status) -> toggler::Style {
    let on = matches!(
        status,
        toggler::Status::Active { is_toggled: true }
            | toggler::Status::Hovered { is_toggled: true }
    );
    toggler::Style {
        background: Background::Color(if on { GREEN } else { LINE_STRONG }),
        background_border_width: 0.0,
        background_border_color: Color::TRANSPARENT,
        foreground: Background::Color(Color::WHITE),
        foreground_border_width: 0.0,
        foreground_border_color: Color::TRANSPARENT,
        text_color: Some(TEXT),
        border_radius: None,
        padding_ratio: 0.1,
    }
}

pub fn select(_: &Theme, status: pick_list::Status) -> pick_list::Style {
    let line = match status {
        pick_list::Status::Active => LINE_STRONG,
        _ => MUTED,
    };
    pick_list::Style {
        text_color: TEXT,
        placeholder_color: MUTED,
        handle_color: MUTED,
        background: Background::Color(RAISED),
        border: border(line, 1.0, 9.0),
    }
}

pub fn scroll(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let mut style = scrollable::default(theme, status);
    style.vertical_rail.background = None;
    style.vertical_rail.scroller.background = Background::Color(LINE_STRONG);
    style
}
