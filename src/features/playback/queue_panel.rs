use std::{ops::Range, rc::Rc, sync::Arc};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        menu::ContextMenuExt as _,
        scroll::ScrollableElement as _,
    },
    prelude::FluentBuilder as _,
    *,
};

use super::{PANEL_WIDTH, Playback, UNAVAILABLE};
use crate::{
    features::{
        artists::{artist_handler, artist_links},
        artwork::play_cover,
        covers::cover,
        dragging::{Dragged, Music, draggable},
        menus::{Removal, song_menu},
        selection::{Picked, Selection, SongList},
    },
    subsonic::Song,
    titlebar::{HEADER_HEIGHT, Side, window_controls, window_handle},
    ui::{SMALL_COVER, clock},
};

#[derive(Clone)]
pub struct DraggedEntry {
    id: u64,
    picked: Picked,
}

impl Dragged for DraggedEntry {
    fn music(&self) -> Music {
        Music::Songs(self.picked.clone())
    }
}

impl Playback {
    pub fn queue_panel(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let count = self.queue.entries().len();
        div()
            .track_focus(&self.queue_focus)
            .flex()
            .flex_col()
            .flex_none()
            .w(PANEL_WIDTH)
            .h_full()
            .border_l_1()
            .border_color(cx.theme().sidebar_border)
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
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("clear-queue")
                                    .label("Clear")
                                    .ghost()
                                    .small()
                                    .tooltip("Remove everything after the current song")
                                    .disabled(!self.queue.has_upcoming())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.edit_queue(cx, |queue| queue.clear_upcoming());
                                    })),
                            )
                            .children(
                                window_controls(Side::Right, window, cx)
                                    .map(|controls| controls.mr_neg_2()),
                            ),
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
                let selected = self.is_selected(index, cx);
                let removable = !active || (selected && self.targets(index, cx).len() > 1);
                let removal: Option<Removal> = removable.then(|| {
                    let remove: Rc<dyn Fn(&mut App)> = Rc::new(move |cx| {
                        removes.update(cx, |this, cx| {
                            let ids = this.target_entries(id, cx);
                            this.edit_queue(cx, |queue| queue.remove(&ids));
                        });
                    });
                    ("Remove from queue", remove)
                });
                let available = self.is_available(&entry.song, cx);
                let cover = cover(&self.covers, entry.song.cover.as_deref(), SMALL_COVER, cx);
                let play = cx.listener(move |this, _, _, cx| this.play_row(index, cx));
                let cover = play_cover(cover, play);
                let dragged = DraggedEntry {
                    id,
                    picked: Self::picked(index, cx),
                };
                draggable(div().id(("queue", id)), dragged, &playback)
                    .group(group.clone())
                    .flex()
                    .items_center()
                    .gap_3()
                    .w_full()
                    .h(px(48.))
                    .px_4()
                    .border_t_2()
                    .border_color(transparent_black())
                    .aria_selected(selected)
                    .when(!available, |row| row.opacity(UNAVAILABLE))
                    .map(|row| match selected {
                        true => row.bg(cx.theme().list_active),
                        false => row.hover(move |row| row.bg(hover)),
                    })
                    .on_click(cx.listener(move |this, event, _, cx| this.click(index, event, cx)))
                    .drag_over::<DraggedEntry>(move |row, _, _, _| row.border_color(target))
                    .on_drop(cx.listener(move |this, dragged: &DraggedEntry, _, cx| {
                        let ids = this.target_entries(dragged.id, cx);
                        this.edit_queue(cx, |queue| queue.move_to(&ids, index));
                    }))
                    .child(cover)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .when(active, |title| {
                                        title
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(Icon::new(IconName::Volume2).small().flex_none())
                                    })
                                    .child(
                                        div().min_w_0().truncate().child(entry.song.title.clone()),
                                    ),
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
                                            this.edit_queue(cx, |queue| queue.remove(&[id]));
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
                    .context_menu(song_menu(
                        index,
                        playback.clone(),
                        playback.clone(),
                        removal,
                    ))
                    .into_any_element()
            })
            .collect()
    }

    fn target_entries(&self, id: u64, cx: &App) -> Vec<u64> {
        let entries = self.queue.entries();
        let Some(row) = entries.iter().position(|entry| entry.id == id) else {
            return Vec::new();
        };
        let rows = self.targets(row, cx).into_iter();
        rows.filter_map(|row| Some(entries.get(row)?.id)).collect()
    }
}

impl SongList for Playback {
    fn selection(&self) -> &Selection {
        &self.selection
    }

    fn selection_mut(&mut self) -> &mut Selection {
        &mut self.selection
    }

    fn row_count(&self, _: &App) -> usize {
        self.queue.entries().len()
    }

    fn row_song<'a>(&'a self, row: usize, _: &'a App) -> Option<(&'a Arc<Song>, usize)> {
        let entry = self.queue.entries().get(row)?;
        Some((&entry.song, entry.id as usize))
    }

    fn reveal(&self, row: usize) {
        self.queue_scroll
            .scroll_to_item(row, ScrollStrategy::Nearest);
    }

    fn play_row(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(id) = self.queue.entries().get(row).map(|entry| entry.id) {
            self.play(id, cx);
        }
    }
}
