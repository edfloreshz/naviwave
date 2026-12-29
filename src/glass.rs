use gpui_kit::{
    base::Root,
    component::{ActiveTheme as _, input::Input},
    *,
};

const TINT: f32 = 0.8;

pub fn background() -> WindowBackgroundAppearance {
    if cfg!(target_os = "macos") {
        WindowBackgroundAppearance::Blurred
    } else {
        WindowBackgroundAppearance::Opaque
    }
}

pub fn reveal(window: &mut Window, cx: &mut App) {
    if cfg!(target_os = "macos") {
        window.defer(cx, |window, cx| {
            Root::update(window, cx, |root, _, cx| {
                root.style().background = Some(transparent_black().into());
                cx.notify();
            });
        });
    }
}

pub fn tint(color: Hsla, window: &Window) -> Hsla {
    if !cfg!(target_os = "macos") || !window.is_window_active() || reduces_transparency() {
        color
    } else {
        color.opacity(TINT)
    }
}

pub fn field(input: Input, cx: &App) -> Input {
    let ink = cx.theme().foreground;
    input.bg(ink.opacity(0.06)).border_color(ink.opacity(0.14))
}

#[cfg(target_os = "macos")]
fn reduces_transparency() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency()
}

#[cfg(not(target_os = "macos"))]
fn reduces_transparency() -> bool {
    false
}
