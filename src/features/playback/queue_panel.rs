use std::{ops::Range, rc::Rc, sync::Arc};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Icon, Selectable as _, Sizable as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        menu::ContextMenuExt as _,
        notification::Notification,
        scroll::ScrollableElement as _,
        spinner::Spinner,
    },
    prelude::FluentBuilder as _,
    *,
};

use super::{Playback, Repeat, UNAVAILABLE, song_row::song_label};
use crate::{
    features::{
        artists::{artist_handler, artist_links},
        artwork::play_cover,
        covers::cover,
        dragging::{Dragged, Music, card, draggable},
        menus::{Removal, song_menu},
        playlists::DraggedSong,
        selection::{Picked, Selection, SongList},
    },
    server::{Song, relocate},
    titlebar::{HEADER_HEIGHT, Side, window_controls, window_handle},
    ui::{self, SMALL_COVER, clock},
};

#[derive(Clone)]
pub struct DraggedEntry {
    id: u64,
    picked: Picked,
}

pub struct Reorder {
    lifted: WeakEntity<Lifted>,
    ids: Vec<u64>,
    to: Option<usize>,
    outside: bool,
}

struct Lifted {
    playback: Entity<Playback>,
    id: u64,
    start: Pixels,
    card: AnyView,
}

impl Render for Lifted {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reorder = self.playback.read(cx).reorder.as_ref();
        if reorder.is_some_and(|reorder| reorder.outside) {
            return self.card.clone().into_any_element();
        }
        let id = self.id;
        let row = self.playback.update(cx, |playback, cx| {
            let mut entries = playback.queue.entries().iter();
            let index = entries.position(|entry| entry.id == id)?;
            playback.queue_row(index, true, cx)
        });
        div()
            .relative()
            .left(self.start - window.mouse_position().x)
            .w(self.playback.read(cx).panel_width - px(1.))
            .h(ROW_HEIGHT)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .font_family(cx.theme().font_family.clone())
            .shadow_lg()
            .children(row)
            .into_any_element()
    }
}

const ROW_HEIGHT: Pixels = px(48.);
const PLAYED: f32 = 0.6;

#[derive(Debug, PartialEq)]
enum Item {
    Heading(&'static str),
    Row(usize),
}

#[derive(Clone, Copy)]
struct Sections {
    count: usize,
    history: usize,
    playing: bool,
}

impl Sections {
    fn upcoming_heading(self) -> bool {
        let upcoming = self.count > self.history + usize::from(self.playing);
        upcoming && (self.playing || self.history > 0)
    }

    fn history_items(self) -> usize {
        match self.history {
            0 => 0,
            history => history + 1,
        }
    }

    fn len(self) -> usize {
        self.count
            + usize::from(self.history > 0)
            + usize::from(self.playing)
            + usize::from(self.upcoming_heading())
    }

    fn item(self, index: usize) -> Item {
        let history = self.history_items();
        if index < history {
            return match index {
                0 => Item::Heading("History"),
                _ => Item::Row(index - 1),
            };
        }
        let mut after = index - history;
        let mut row = self.history;
        if self.playing {
            match after {
                0 => return Item::Heading("Now playing"),
                1 => return Item::Row(row),
                _ => {
                    after -= 2;
                    row += 1;
                }
            }
        }
        match self.upcoming_heading() {
            true if after == 0 => Item::Heading("Up next"),
            true => Item::Row(row + after - 1),
            false => Item::Row(row + after),
        }
    }

    fn index_of(self, row: usize) -> usize {
        if row < self.history {
            return row + 1;
        }
        let playing = usize::from(self.playing);
        if self.playing && row == self.history {
            return self.history_items() + 1;
        }
        let after = row - self.history - playing;
        self.history_items() + 2 * playing + usize::from(self.upcoming_heading()) + after
    }
}

impl Dragged for DraggedEntry {
    fn music(&self) -> Music {
        Music::Songs(self.picked.clone())
    }
}

impl Playback {
    fn sections(&self) -> Sections {
        Sections {
            count: self.queue.entries().len(),
            history: self.queue.history_len(),
            playing: self.queue.position().is_some(),
        }
    }

    pub(super) fn scroll_to_current(&self) {
        let sections = self.sections();
        if let Some(last) = sections.len().checked_sub(1) {
            let current = sections.history_items().min(last);
            self.queue_scroll
                .scroll_to_item(current, ScrollStrategy::Top);
        }
    }

    fn current_offscreen(&self, window: &Window) -> Option<IconName> {
        self.queue.position()?;
        let state = self.queue_scroll.0.borrow();
        if state.deferred_scroll_to_item.is_some() {
            window.request_animation_frame();
            return None;
        }
        let height = state.base_handle.bounds().size.height;
        let row = self.sections().history_items() + 1;
        let top = ROW_HEIGHT * row as f32 + state.base_handle.offset().y;
        if height == px(0.) {
            None
        } else if top + ROW_HEIGHT <= px(0.) {
            Some(IconName::ArrowUp)
        } else if top >= height {
            Some(IconName::ArrowDown)
        } else {
            None
        }
    }

    pub fn queue_panel(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let count = self.queue.entries().len();
        let autoplay = self.autoplay.is_enabled();
        let autoplay_tooltip = match (autoplay, self.repeat) {
            (false, _) => "Autoplay: off",
            (true, Repeat::Off) => "Autoplay: on",
            (true, _) => "Autoplay: waits while repeat is on",
        };
        let panel = div()
            .track_focus(&self.queue_focus)
            .on_drop(cx.listener(|this, _: &DraggedEntry, _, cx| this.settle(cx)))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.settle(cx)),
            )
            .flex()
            .flex_col()
            .flex_none()
            .w(self.panel_width)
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
                    .child(ui::heading("Queue").font_weight(FontWeight::SEMIBOLD))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("autoplay")
                                    .icon(IconName::Infinity)
                                    .ghost()
                                    .small()
                                    .selected(autoplay)
                                    .accessibility_label("Autoplay")
                                    .toggled(autoplay)
                                    .tooltip(autoplay_tooltip)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_autoplay(!autoplay, cx);
                                    })),
                            )
                            .child(
                                Button::new("clear-queue")
                                    .icon(IconName::ListX)
                                    .accessibility_label("Clear queue")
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
                    .child(ui::label(
                        "empty-queue",
                        "Songs you play or add will show up here.",
                    ))
            } else {
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .on_drag_move(cx.listener(
                        |this, event: &DragMoveEvent<DraggedEntry>, _, cx| {
                            this.sort_to(event.event.position, event.bounds, cx);
                        },
                    ))
                    .child(
                        uniform_list(
                            "queue",
                            self.sections().len(),
                            cx.processor(Self::queue_rows),
                        )
                        .size_full()
                        .track_scroll(&self.queue_scroll),
                    )
                    .vertical_scrollbar(&self.queue_scroll)
                    .when_some(self.current_offscreen(window), |list, arrow| {
                        list.child(
                            div()
                                .absolute()
                                .bottom_2()
                                .left_0()
                                .right_0()
                                .flex()
                                .justify_center()
                                .child(
                                    div().occlude().child(
                                        Button::new("show-current")
                                            .icon(arrow)
                                            .label("Now playing")
                                            .small()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let heading = this.sections().history_items();
                                                this.queue_scroll.scroll_to_item_strict(
                                                    heading,
                                                    ScrollStrategy::Top,
                                                );
                                                cx.notify();
                                            })),
                                    ),
                                ),
                        )
                    })
            })
            .when(self.autoplay.is_filling(), |panel| {
                panel.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_2()
                        .px_4()
                        .py_3()
                        .border_t_1()
                        .border_color(cx.theme().sidebar_border)
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(Spinner::new().small())
                        .child("Finding similar songs…"),
                )
            });
        let tint = cx.theme().primary.opacity(0.08);
        let panel = panel
            .drag_over::<Music>(move |panel, _, _, _| panel.bg(tint))
            .drag_over::<DraggedSong>(move |panel, _, _, _| panel.bg(tint));
        let panel = Self::takes::<Music, _>(panel, None, cx);
        Self::takes::<DraggedSong, _>(panel, None, cx)
    }

    fn takes<T: Dragged, E: InteractiveElement>(
        element: E,
        at: Option<usize>,
        cx: &mut Context<Self>,
    ) -> E {
        element.on_drop(cx.listener(move |this, dragged: &T, window, cx| {
            cx.stop_propagation();
            this.receive(dragged.music(), at, window, cx);
        }))
    }

    fn receive(
        &mut self,
        music: Music,
        at: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let songs = music.songs(&self.catalog, &self.playlists, cx);
        if songs.is_empty() {
            let reason = music.unavailable(&self.playlists, cx);
            window.push_notification(Notification::warning(reason), cx);
            return;
        }
        match at.filter(|_| self.queue.current().is_some()) {
            Some(at) => self.edit_queue(cx, |queue| queue.insert(&songs, at)),
            None => self.enqueue(&songs, cx),
        }
    }

    fn queue_rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let muted = cx.theme().muted_foreground;
        let sections = self.sections();
        let entries = self.queue.entries();
        let mut order: Vec<usize> = (0..entries.len()).collect();
        let mut lifted = Vec::new();
        if let Some(reorder) = self.reordering().filter(|reorder| !reorder.outside) {
            lifted.clone_from(&reorder.ids);
            if let Some(to) = reorder.to {
                let from: Vec<usize> = (self.queue.history_len()..entries.len())
                    .filter(|index| reorder.ids.contains(&entries[*index].id))
                    .collect();
                relocate(&mut order, &from, to);
            }
        }
        range
            .filter_map(|item| {
                let index = match sections.item(item) {
                    Item::Row(slot) => *order.get(slot)?,
                    Item::Heading(title) => {
                        let heading = heading(title, muted);
                        if title == "History" {
                            return Some(heading.into_any_element());
                        }
                        let top =
                            self.queue.history_len() + usize::from(self.queue.position().is_some());
                        let tint = cx.theme().primary.opacity(0.15);
                        let heading = heading
                            .drag_over::<Music>(move |heading, _, _, _| heading.bg(tint))
                            .drag_over::<DraggedSong>(move |heading, _, _, _| heading.bg(tint));
                        let heading = Self::takes::<Music, _>(heading, Some(top), cx);
                        let heading = Self::takes::<DraggedSong, _>(heading, Some(top), cx);
                        return Some(heading.into_any_element());
                    }
                };
                let row = self.queue_row(index, false, cx)?;
                let id = self.queue.entries().get(index)?.id;
                Some(match lifted.contains(&id) {
                    true => div().opacity(0.).child(row).into_any_element(),
                    false => row,
                })
            })
            .collect()
    }

    fn queue_row(
        &mut self,
        index: usize,
        lifted: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().list_hover;
        let open_artist = artist_handler(cx);
        let playback = cx.entity();
        let entry = self.queue.entries().get(index)?;
        let id = entry.id;
        let played = index < self.queue.history_len();
        let active = self.queue.current().is_some_and(|current| current.id == id);
        let group = SharedString::from(format!("queue-{id}"));
        let removes = playback.clone();
        let selected = self.is_selected(index, cx);
        let removable = !played && (!active || (selected && self.targets(index, cx).len() > 1));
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
        let cover = play_cover(cover, &entry.song.title, play);
        let row = div()
            .id(("queue", id))
            .group(group.clone())
            .flex()
            .items_center()
            .gap_3()
            .w_full()
            .h(ROW_HEIGHT)
            .px_4()
            .border_t_2()
            .border_color(transparent_black())
            .role(Role::ListItem)
            .aria_label(song_label(&entry.song, active, available))
            .aria_selected(selected)
            .when(played, |row| row.opacity(PLAYED))
            .when(!available, |row| row.opacity(UNAVAILABLE))
            .when(lifted, |row| row.bg(hover))
            .map(|row| match selected {
                true => row.bg(cx.theme().list_active),
                false => row
                    .when(active, |row| row.bg(hover))
                    .hover(move |row| row.bg(hover)),
            })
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
                            .child(div().min_w_0().truncate().child(entry.song.title.clone())),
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
                        .when(!lifted, |actions| actions.opacity(0.))
                        .group_hover(group.clone(), |button| button.opacity(1.))
                        .child(match played {
                            true => {
                                let song = entry.song.clone();
                                Button::new("requeue")
                                    .icon(IconName::ListPlus)
                                    .ghost()
                                    .xsmall()
                                    .accessibility_label("Add to queue")
                                    .tooltip("Add to queue")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.enqueue(std::slice::from_ref(&song), cx);
                                    }))
                            }
                            false => Button::new("remove")
                                .icon(IconName::X)
                                .ghost()
                                .xsmall()
                                .tooltip("Remove from queue")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.edit_queue(cx, |queue| queue.remove(&[id]));
                                })),
                        }),
                )
            })
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(muted)
                    .child(clock(entry.song.duration)),
            )
            .child(ui::more_actions());
        let row = Self::clickable(row, index, cx);
        if lifted {
            return Some(row.into_any_element());
        }
        let row = match played {
            true => row,
            false => {
                let target = cx.theme().primary;
                let at = index + usize::from(active);
                let line = move |row: StyleRefinement| match active {
                    true => row.border_t_0().border_b_2().border_color(target),
                    false => row.border_color(target),
                };
                let row = row
                    .drag_over::<Music>(move |row, _, _, _| line(row))
                    .drag_over::<DraggedSong>(move |row, _, _, _| line(row));
                let row = Self::takes::<Music, _>(row, Some(at), cx);
                Self::takes::<DraggedSong, _>(row, Some(at), cx)
            }
        };
        let dragged = DraggedEntry {
            id,
            picked: Self::picked(index, cx),
        };
        let menu = song_menu(index, playback.clone(), playback.clone(), removal);
        let row = match played || active {
            true => draggable(row, dragged, &playback),
            false => row.on_drag(dragged, move |dragged, grabbed, window, cx| {
                let card = card(dragged.music(), grabbed, &playback, cx).into();
                let lifted = cx.new(|_| Lifted {
                    card,
                    playback: playback.clone(),
                    id: dragged.id,
                    start: window.mouse_position().x,
                });
                playback.update(cx, |playback, cx| {
                    playback.reorder = Some(Reorder {
                        lifted: lifted.downgrade(),
                        ids: playback.target_entries(dragged.id, cx),
                        to: None,
                        outside: false,
                    });
                });
                lifted
            }),
        };
        Some(row.context_menu(menu).into_any_element())
    }

    fn reordering(&self) -> Option<&Reorder> {
        let reorder = self.reorder.as_ref()?;
        reorder.lifted.upgrade().map(|_| reorder)
    }

    fn sort_to(&mut self, pointer: Point<Pixels>, list: Bounds<Pixels>, cx: &mut Context<Self>) {
        if self.reordering().is_none() {
            return;
        }
        let sections = self.sections();
        let scrolled = self.queue_scroll.0.borrow().base_handle.offset().y;
        let inside = pointer.x >= list.left() && pointer.x <= list.right();
        let to = inside.then(|| {
            let item = ((pointer.y - list.top() - scrolled) / ROW_HEIGHT).max(0.) as usize;
            let item = item.min(sections.len().saturating_sub(1));
            let row = match sections.item(item) {
                Item::Row(row) => row,
                Item::Heading(_) => match sections.item(item + 1) {
                    Item::Row(row) => row,
                    Item::Heading(_) => 0,
                },
            };
            let first = self.queue.history_len() + usize::from(self.queue.position().is_some());
            row.max(first).min(sections.count.saturating_sub(1))
        });
        if let Some(reorder) = &mut self.reorder
            && (reorder.to != to || reorder.outside == inside)
        {
            reorder.to = to;
            reorder.outside = !inside;
            cx.notify();
        }
    }

    fn settle(&mut self, cx: &mut Context<Self>) {
        if let Some(Reorder {
            ids, to: Some(to), ..
        }) = self.reorder.take()
        {
            self.edit_queue(cx, |queue| queue.move_to(&ids, to));
        }
        cx.notify();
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

fn heading(title: &'static str, color: Hsla) -> Div {
    div()
        .flex()
        .items_end()
        .w_full()
        .h(ROW_HEIGHT)
        .px_4()
        .pb_2()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .child(ui::heading(title))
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
            .scroll_to_item(self.sections().index_of(row), ScrollStrategy::Nearest);
    }

    fn play_row(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.queue.entries().get(row) else {
            return;
        };
        let (mut id, song) = (entry.id, entry.song.clone());
        if !self.can_play(&[song], cx) {
            return;
        }
        if row < self.queue.history_len() {
            let mut copy = None;
            self.edit_queue(cx, |queue| copy = queue.replay(id));
            let Some(copy) = copy else {
                return;
            };
            id = copy;
        }
        self.play(id, cx);
    }
}
