use gpui_kit::*;

struct MainWindow(AnyWindowHandle);

impl Global for MainWindow {}

pub fn keep_open(window: &Window, cx: &mut App) {
    cx.set_global(MainWindow(window.window_handle()));
    #[cfg(target_os = "macos")]
    window.on_window_should_close(cx, |window, cx| {
        hiding::hide(window, cx);
        false
    });
}

pub fn close(window: &mut Window, cx: &mut App) {
    #[cfg(target_os = "macos")]
    if cx.global::<MainWindow>().0 == window.window_handle() {
        return hiding::hide(window, cx);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = cx;
    window.remove_window();
}

pub fn show(cx: &mut App) {
    if let Some(MainWindow(main)) = cx.try_global() {
        let main = *main;
        main.update(cx, |_, window, _| window.activate_window())
            .ok();
    }
}

#[cfg(target_os = "macos")]
mod hiding {
    use std::time::Duration;

    use gpui_kit::*;
    use objc2_app_kit::NSView;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    const CHECK_EVERY: Duration = Duration::from_millis(100);
    const LEAVING_FULL_SCREEN: Duration = Duration::from_secs(1);

    pub fn hide(window: &mut Window, cx: &mut App) {
        let full_screen = window.is_fullscreen();
        if full_screen {
            window.toggle_fullscreen();
        }
        window
            .spawn(cx, async move |cx| {
                if full_screen {
                    while cx.update(|window, _| window.is_fullscreen())? {
                        cx.background_executor().timer(CHECK_EVERY).await;
                    }
                    cx.background_executor().timer(LEAVING_FULL_SCREEN).await;
                }
                let native = cx.update(|window, _| {
                    let handle = HasWindowHandle::window_handle(window).ok()?;
                    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
                        return None;
                    };
                    let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
                    view.window()
                })?;
                if let Some(native) = native {
                    native.orderOut(None);
                }
                anyhow::Ok(())
            })
            .detach_and_log_err(cx);
    }
}
