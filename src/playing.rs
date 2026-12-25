use std::{ops::Range, time::Duration};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Icon, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        scroll::ScrollableElement as _,
        slider::Slider,
    },
    prelude::FluentBuilder as _,
    *,
};

use crate::library::{Library, clock};

pub const QUEUE_WIDTH: Pixels = px(300.);

#[derive(Clone)]
struct DraggedEntry {
    id: u64,
    title: SharedString,
}

impl Render for DraggedEntry {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_2()
            .rounded(px(6.))
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .text_sm()
            .child(self.title.clone())
    }
}

impl Library {
    pub fn player_bar(&mut self, cx: &mut Context<Self>) -> Div {
        let song = self.queue.current().map(|entry| entry.song.clone());
        let duration = song.as_ref().map_or(Duration::ZERO, |song| song.duration);
        let idle = song.is_none();
        let last = self.queue.following().is_none();
        let (icon, label) = if self.is_playing() {
            (IconName::Pause, "Pause")
        } else {
            (IconName::Play, "Play")
        };
        let muted = cx.theme().muted_foreground;
        let cover = song.as_ref().and_then(|song| song.cover.clone());
        let cover = self.cover(cover.as_deref(), px(48.), cx);

        div()
            .flex()
            .flex_col()
            .flex_none()
            .border_t_1()
            .border_color(cx.theme().border)
            .when_some(self.error.clone(), |bar, error| {
                bar.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_4()
                        .pt_2()
                        .text_color(cx.theme().danger)
                        .child(div().truncate().child(error))
                        .child(
                            Button::new("dismiss")
                                .icon(IconName::X)
                                .accessibility_label("Dismiss")
                                .ghost()
                                .xsmall()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.error = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .px_4()
                    .py_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .w(px(220.))
                            .flex_none()
                            .when_some(song, |row, song| {
                                row.child(cover).child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .truncate()
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(song.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_xs()
                                                .text_color(muted)
                                                .child(song.artist.clone()),
                                        ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_1()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .child(
                                        Button::new("previous")
                                            .icon(IconName::SkipBack)
                                            .accessibility_label("Previous")
                                            .ghost()
                                            .small()
                                            .disabled(idle)
                                            .on_click(
                                                cx.listener(|this, _, _, cx| this.previous(cx)),
                                            ),
                                    )
                                    .child(
                                        Button::new("toggle")
                                            .icon(icon)
                                            .accessibility_label(label)
                                            .primary()
                                            .disabled(idle)
                                            .on_click(
                                                cx.listener(|this, _, _, cx| this.toggle(cx)),
                                            ),
                                    )
                                    .child(
                                        Button::new("next")
                                            .icon(IconName::SkipForward)
                                            .accessibility_label("Next")
                                            .ghost()
                                            .small()
                                            .disabled(last)
                                            .on_click(cx.listener(|this, _, _, cx| this.skip(cx))),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .w_full()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(clock(self.position()))
                                    .child(
                                        div()
                                            .flex_1()
                                            .child(Slider::new(&self.progress).disabled(idle)),
                                    )
                                    .child(clock(duration)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap_3()
                            .w(px(180.))
                            .flex_none()
                            .child(Icon::new(IconName::Volume2).small().text_color(muted))
                            .child(div().w(px(90.)).child(Slider::new(&self.volume)))
                            .child(
                                Button::new("queue")
                                    .icon(IconName::ListMusic)
                                    .ghost()
                                    .small()
                                    .selected(self.show_queue)
                                    .tooltip("Queue")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_queue = !this.show_queue;
                                        if let Some(index) = this.queue.position() {
                                            this.queue_scroll
                                                .scroll_to_item(index, ScrollStrategy::Top);
                                        }
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
    }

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
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .py_3()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Queue"))
                    .child(
                        Button::new("clear-queue")
                            .label("Clear")
                            .ghost()
                            .small()
                            .tooltip("Remove everything after the current song")
                            .disabled(self.queue.following().is_none())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.edit_queue(cx, |queue| queue.clear_upcoming());
                            })),
                    ),
            )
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
    ) -> Vec<Stateful<Div>> {
        let current = self.queue.current().map(|entry| entry.id);
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().list_hover;
        let target = cx.theme().primary;
        range
            .filter_map(|index| Some((index, self.queue.entries().get(index)?)))
            .map(|(index, entry)| {
                let id = entry.id;
                let active = current == Some(id);
                let group = SharedString::from(format!("queue-{id}"));
                let dragged = DraggedEntry {
                    id,
                    title: entry.song.title.clone().into(),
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
                                div()
                                    .truncate()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(entry.song.artist.clone()),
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
            })
            .collect()
    }
}
