use gpui_kit::{
    assets::IconName,
    component::button::{Button, ButtonVariants as _},
    prelude::FluentBuilder as _,
    *,
};

pub const HEADER_HEIGHT: Pixels = px(56.);
pub const REPLACES_TITLEBAR: bool = cfg!(target_os = "macos");
pub const DECORATIONS: Option<WindowDecorations> = if cfg!(target_os = "linux") {
    Some(WindowDecorations::Client)
} else {
    None
};

const BUTTON_SIZE: f32 = 14.;
const BUTTONS_LEFT: Pixels = px(20.);
const CONTROL_SIZE: Pixels = px(40.);
pub const CONTROLS_INSET: Pixels = px(8.);

#[derive(Clone, Copy)]
pub enum Side {
    Left,
    Right,
}

fn client_decorated(window: &Window) -> bool {
    cfg!(target_os = "linux") && matches!(window.window_decorations(), Decorations::Client { .. })
}

#[cfg(target_os = "linux")]
fn button_layout(cx: &App) -> WindowButtonLayout {
    cx.button_layout()
        .unwrap_or_else(WindowButtonLayout::linux_default)
}

#[cfg(not(target_os = "linux"))]
fn button_layout(_: &App) -> WindowButtonLayout {
    WindowButtonLayout {
        left: Default::default(),
        right: Default::default(),
    }
}

fn buttons(side: Side, window: &Window, cx: &App) -> Vec<WindowButton> {
    if !client_decorated(window) {
        return Vec::new();
    }
    let layout = button_layout(cx);
    let supported = window.window_controls();
    let side = match side {
        Side::Left => layout.left,
        Side::Right => layout.right,
    };
    side.into_iter()
        .flatten()
        .filter(|button| match button {
            WindowButton::Minimize => supported.minimize && window.is_minimizable(),
            WindowButton::Maximize => supported.maximize && window.is_resizable(),
            WindowButton::Close => true,
        })
        .collect()
}

pub fn controls_width(side: Side, window: &Window, cx: &App) -> Pixels {
    CONTROL_SIZE * buttons(side, window, cx).len() as f32
}

pub fn window_controls(side: Side, window: &Window, cx: &App) -> Option<Div> {
    let buttons = buttons(side, window, cx);
    if buttons.is_empty() {
        return None;
    }
    let maximized = window.is_maximized();
    let buttons = buttons.into_iter().map(|button| {
        let (id, label, icon) = match button {
            WindowButton::Minimize => ("minimize", "Minimize", IconName::WindowMinimize),
            WindowButton::Maximize if maximized => ("restore", "Restore", IconName::WindowRestore),
            WindowButton::Maximize => ("maximize", "Maximize", IconName::WindowMaximize),
            WindowButton::Close => ("close", "Close", IconName::WindowClose),
        };
        Button::new(id)
            .icon(icon)
            .ghost()
            .size(CONTROL_SIZE)
            .accessibility_label(label)
            .on_click(move |_, window, _| match button {
                WindowButton::Minimize => window.minimize_window(),
                WindowButton::Maximize => window.zoom_window(),
                WindowButton::Close => window.remove_window(),
            })
    });
    Some(div().flex().flex_none().items_center().children(buttons))
}

pub fn options() -> TitlebarOptions {
    if !REPLACES_TITLEBAR {
        return TitlebarOptions::default();
    }
    let top = (HEADER_HEIGHT - px(BUTTON_SIZE)) / 2.;
    TitlebarOptions {
        title: None,
        appears_transparent: true,
        traffic_light_position: Some(point(BUTTONS_LEFT, top)),
    }
}

#[derive(IntoElement)]
pub struct WindowHandle {
    id: &'static str,
    content: Div,
}

pub fn window_handle(id: &'static str, content: Div) -> WindowHandle {
    WindowHandle { id, content }
}

impl RenderOnce for WindowHandle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pressed = window.use_keyed_state(self.id, cx, |_, _| false);
        let client = client_decorated(window);
        self.content.when(REPLACES_TITLEBAR || client, |content| {
            content
                .when(client, |content| {
                    content.on_mouse_down(MouseButton::Right, |event, window, _| {
                        if !window.default_prevented() {
                            window.show_window_menu(event.position);
                        }
                    })
                })
                .on_mouse_down(
                    MouseButton::Left,
                    window.listener_for(
                        &pressed,
                        move |pressed, event: &MouseDownEvent, window, _| {
                            let free = !window.default_prevented();
                            *pressed = free && event.click_count == 1;
                            if free && event.click_count == 2 {
                                if !client {
                                    window.titlebar_double_click();
                                } else if window.is_resizable() {
                                    window.zoom_window();
                                }
                            }
                        },
                    ),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    window.listener_for(&pressed, |pressed, _, _, _| *pressed = false),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    window.listener_for(&pressed, |pressed, _, _, _| *pressed = false),
                )
                .on_mouse_move(window.listener_for(
                    &pressed,
                    |pressed, event: &MouseMoveEvent, window, _| {
                        let held = event.pressed_button == Some(MouseButton::Left);
                        if std::mem::take(pressed) && held {
                            window.start_window_move();
                        }
                    },
                ))
        })
    }
}
