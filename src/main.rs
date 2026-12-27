mod app;
mod audio;
mod config;
mod features;
mod menu;
mod store;
mod subsonic;
mod ui;

use gpui_kit::*;

use app::Shell;

fn main() {
    application()
        .with_assets(assets::AllAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx| {
            init(cx);
            menu::init(cx);
            menu::show(Default::default(), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1200.), px(760.)), cx)),
                window_min_size: Some(size(px(960.), px(520.))),
                ..Default::default()
            };
            open_window(options, cx, |window, cx| {
                cx.new(|cx| Shell::new(window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
