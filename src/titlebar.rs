use gpui_kit::{prelude::FluentBuilder as _, *};

pub const HEADER_HEIGHT: Pixels = px(56.);
pub const REPLACES_TITLEBAR: bool = cfg!(target_os = "macos");

const BUTTON_SIZE: f32 = 14.;
const BUTTONS_LEFT: Pixels = px(20.);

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
        self.content.when(REPLACES_TITLEBAR, |content| {
            content
                .on_mouse_down(
                    MouseButton::Left,
                    window.listener_for(&pressed, |pressed, event: &MouseDownEvent, window, _| {
                        let free = !window.default_prevented();
                        *pressed = free && event.click_count == 1;
                        if free && event.click_count == 2 {
                            window.titlebar_double_click();
                        }
                    }),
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
