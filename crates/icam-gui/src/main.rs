mod config;
mod state;
mod ui;

use std::env;

use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;

use crate::ui::IcamGuiApp;

fn main() {
    let initial_wifi_addr = env::args()
        .nth(1)
        .or_else(|| env::var("ICAM_WIFI_ADDR").ok());

    application().run(move |cx: &mut App| {
        ui::bind_keys(cx);
        let bounds = Bounds::centered(None, size(px(1040.0), px(780.0)), cx);
        let initial_wifi = initial_wifi_addr.clone();

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Icam Server".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| cx.new(|cx| IcamGuiApp::new(initial_wifi, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
