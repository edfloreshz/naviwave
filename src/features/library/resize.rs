use gpui_kit::{component::window_paddings, prelude::FluentBuilder as _, *};
use serde::{Deserialize, Serialize};

use super::{Library, LibraryEvent, sidebar_group::Folded};
use crate::features::playback::{ARTWORK_MAX, ARTWORK_MIN};

const SIDEBAR_DEFAULT: f32 = 210.;
const SIDEBAR_MIN: Pixels = px(180.);
const SIDEBAR_MAX: Pixels = px(480.);
const PANEL_DEFAULT: f32 = 300.;
const PANEL_MIN: Pixels = px(260.);
const PANEL_MAX: Pixels = px(560.);
const CONTENT_MIN: Pixels = px(440.);
const GRIP: Pixels = px(6.);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Panes {
    sidebar_width: f32,
    artwork_size: f32,
    panel_width: f32,
    pub folded: Folded,
}

impl Default for Panes {
    fn default() -> Self {
        Self {
            sidebar_width: SIDEBAR_DEFAULT,
            artwork_size: f32::from(ARTWORK_MIN),
            panel_width: PANEL_DEFAULT,
            folded: Folded::default(),
        }
    }
}

#[derive(Clone, Copy)]
pub enum Edge {
    Sidebar,
    Player,
    Panel,
}

#[derive(Clone, Copy)]
pub struct Resize {
    edge: Edge,
    from: Point<Pixels>,
    size: Pixels,
}

fn frame_size(window: &Window) -> Size<Pixels> {
    let frame = window_paddings(window);
    let viewport = window.viewport_size();
    size(
        viewport.width - frame.left - frame.right,
        viewport.height - frame.top - frame.bottom,
    )
}

impl Library {
    pub fn sidebar_width(&self, window: &Window, cx: &App) -> Pixels {
        let panel = match self.playback.read(cx).shows_panel() {
            true => self.panel_width(window),
            false => Pixels::ZERO,
        };
        let room = frame_size(window).width - panel - CONTENT_MIN;
        px(self.panes.sidebar_width).clamp(SIDEBAR_MIN, room.clamp(SIDEBAR_MIN, SIDEBAR_MAX))
    }

    pub fn panel_width(&self, window: &Window) -> Pixels {
        let room = frame_size(window).width - SIDEBAR_MIN - CONTENT_MIN;
        px(self.panes.panel_width).clamp(PANEL_MIN, room.clamp(PANEL_MIN, PANEL_MAX))
    }

    pub fn artwork_size(&self) -> Pixels {
        px(self.panes.artwork_size).clamp(ARTWORK_MIN, ARTWORK_MAX)
    }

    pub fn grip(&self, edge: Edge, size: Pixels, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = match edge {
            Edge::Sidebar => "resize-sidebar",
            Edge::Player => "resize-player",
            Edge::Panel => "resize-panel",
        };
        let library = cx.entity();
        div()
            .id(id)
            .absolute()
            .top_0()
            .occlude()
            .map(|grip| match edge {
                Edge::Sidebar => grip.right_0().bottom_0().w(GRIP).cursor_col_resize(),
                Edge::Player => grip.left_0().right_0().h(GRIP).cursor_row_resize(),
                Edge::Panel => grip.left_0().bottom_0().w(GRIP).cursor_col_resize(),
            })
            .on_drag(edge, move |_, _, window, cx| {
                let from = window.mouse_position();
                library.update(cx, |this, _| {
                    this.resizing = Some(Resize { edge, from, size });
                });
                cx.new(|_| Empty)
            })
    }

    pub fn resize(
        &mut self,
        event: &DragMoveEvent<Edge>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Resize { edge, from, size }) = self.resizing else {
            return;
        };
        let position = event.event.position;
        let cursor = match edge {
            Edge::Sidebar => {
                self.panes.sidebar_width = f32::from(size + position.x - from.x);
                self.panes.sidebar_width = f32::from(self.sidebar_width(window, cx));
                CursorStyle::ResizeColumn
            }
            Edge::Player => {
                self.panes.artwork_size = f32::from(size + from.y - position.y);
                self.panes.artwork_size = f32::from(self.artwork_size());
                CursorStyle::ResizeRow
            }
            Edge::Panel => {
                self.panes.panel_width = f32::from(size + from.x - position.x);
                self.panes.panel_width = f32::from(self.panel_width(window));
                CursorStyle::ResizeColumn
            }
        };
        cx.set_active_drag_cursor_style(cursor, window);
        cx.notify();
    }

    pub fn finish_resize(&mut self, cx: &mut Context<Self>) {
        if !cx.has_active_drag() && self.resizing.take().is_some() {
            cx.emit(LibraryEvent::Panes(self.panes));
        }
    }
}
