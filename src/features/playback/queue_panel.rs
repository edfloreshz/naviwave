use std::{ops::Range, rc::Rc, sync::Arc};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        menu::ContextMenuExt as _,
        scroll::ScrollableElement as _,
    },
    prelude::FluentBuilder as _,
    *,
};

use super::Playback;
use crate::{
    features::{
        artists::{artist_handler, artist_links},
        dragging::{Dragged, Music},
        menus::{Removal, song_menu},
    },
    subsonic::Song,
    titlebar::{HEADER_HEIGHT, window_handle},
    ui::{clock, drag_label},
};

pub const QUEUE_WIDTH: Pixels = px(300.);

#[derive(Clone)]
pub struct DraggedEntry {
    id: u64,
    song: Arc<Song>,
}

impl Dragged for DraggedEntry {
    fn music(&self) -> Music {
        Music::Song(self.song.clone())
    }
}

impl Render for DraggedEntry {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        drag_label(self.song.title.clone(), cx)
    }
}

impl Playback {
    pub fn queue_panel(&mut self, cx: &mut Context<Self>) -> Div {
        let count = self.queue.entries().len();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(QUEUE_WIDTH)
            .h_full()
            .border_l_1()
            .border_color(cx.theme().border)
            .child(window_handle(
                "queue-heading",
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .h(HEADER_HEIGHT)
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Queue"))
                    .child(
                        Button::new("clear-queue")
                            .label("Clear")
                            .ghost()
                            .small()
                            .tooltip("Remove everything after the current song")
                            .disabled(self.queue.following(false).is_none())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.edit_queue(cx, |queue| queue.clear_upcoming());
                            })),
                    ),
            ))
            .child(if count == 0 {
                div()
                    .p_4()
                    .text_color(cx.theme().muted_foreground)
                    .child("Songs you play or add will show up here.")
            } else {
                div()
                    .flex_1()
                    .min_h_0()
                    .child(
                        uniform_list("queue", count, cx.processor(Self::queue_rows))
                            .size_full()
                            .track_scroll(&self.queue_scroll),
                    )
                    .vertical_scrollbar(&self.queue_scroll)
            })
    }

    fn queue_rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let current = self.queue.current().map(|entry| entry.id);
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().list_hover;
        let target = cx.theme().primary;
        let open_artist = artist_handler(cx);
        let playback = cx.entity();
        range
            .filter_map(|index| Some((index, self.queue.entries().get(index)?)))
            .map(|(index, entry)| {
                let id = entry.id;
                let active = current == Some(id);
                let group = SharedString::from(format!("queue-{id}"));
                let removes = playback.clone();
                let removal: Option<Removal> = (!active).then(|| {
                    let remove: Rc<dyn Fn(&mut App)> = Rc::new(move |cx| {
                        removes.update(cx, |this, cx| {
                            this.edit_queue(cx, |queue| queue.remove(id));
                        });
                    });
                    ("Remove from queue", remove)
                });
                let dragged = DraggedEntry {
                    id,
                    song: entry.song.clone(),
                };
                div()
                    .id(("queue", id))
                    .group(group.clone())
                    .flex()
                    .items_center()
                    .gap_3()
                    .w_full()
                    .h(px(48.))
                    .px_4()
                    .border_t_2()
                    .border_color(transparent_black())
                    .cursor_pointer()
                    .hover(move |row| row.bg(hover))
                    .when(active, |row| row.bg(cx.theme().list_active))
                    .on_click(cx.listener(move |this, _, _, cx| this.play(id, cx)))
                    .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
                    .drag_over::<DraggedEntry>(move |row, _, _, _| row.border_color(target))
                    .on_drop(cx.listener(move |this, dragged: &DraggedEntry, _, cx| {
                        this.edit_queue(cx, |queue| queue.move_to(dragged.id, index));
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .when(active, |title| title.font_weight(FontWeight::SEMIBOLD))
                                    .child(entry.song.title.clone()),
                            )
                            .child(
                                artist_links(&entry.song.artist, &entry.song.artists, &open_artist)
                                    .text_xs()
                                    .text_color(muted),
                            ),
                    )
                    .when(!active, |row| {
                        row.child(
                            div()
                                .flex_none()
                                .opacity(0.)
                                .group_hover(group, |button| button.opacity(1.))
                                .child(
                                    Button::new("remove")
                                        .icon(IconName::X)
                                        .ghost()
                                        .xsmall()
                                        .tooltip("Remove from queue")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.edit_queue(cx, |queue| queue.remove(id));
                                        })),
                                ),
                        )
                    })
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(muted)
                            .child(clock(entry.song.duration)),
                    )
                    .context_menu(song_menu(entry.song.clone(), playback.clone(), removal))
                    .into_any_element()
            })
            .collect()
    }
}
