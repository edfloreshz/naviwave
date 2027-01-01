#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod accent;
mod app;
mod audio;
mod closing;
mod config;
mod dock;
mod features;
mod glass;
mod menu;
mod server;
mod store;
mod titlebar;
mod ui;

use gpui_kit::*;

use app::Shell;

fn main() {
    let application = application()
        .with_assets(assets::AllAssets)
        .with_quit_mode(QuitMode::LastWindowClosed);
    application.on_reopen(closing::show);
    application.run(|cx| {
        init(cx);
        cx.on_app_quit(|_| {
            store::flush();
            async {}
        })
        .detach();
        dock::show_icon();
        menu::init(cx);
        menu::show(Default::default(), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1200.), px(760.)), cx)),
            window_min_size: Some(size(px(960.), px(520.))),
            titlebar: Some(titlebar::options()),
            app_owns_titlebar_drag: titlebar::REPLACES_TITLEBAR,
            window_decorations: titlebar::DECORATIONS,
            window_background: glass::background(),
            app_id: Some("dev.edfloreshz.naviwave".into()),
            ..Default::default()
        };
        open_window(options, cx, |window, cx| {
            window.set_window_title("Naviwave");
            glass::reveal(window, cx);
            closing::keep_open(window, cx);
            cx.new(|cx| Shell::new(window, cx))
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
