use std::{sync::Arc, time::Duration};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        slider::Slider,
    },
    prelude::FluentBuilder as _,
    *,
};

use super::{GoToAlbum, Panel, Playback, queue::Repeat};
use crate::{
    features::{
        artists::{artist_handler, artist_links},
        covers::cover,
        favourites::star_button,
        playlists::add_button,
    },
    subsonic::Favourite,
    ui::clock,
};

const HOUR: Duration = Duration::from_secs(3600);

impl Playback {
    pub fn bar(&mut self, cx: &mut Context<Self>) -> Div {
        let song = self.queue.current().map(|entry| entry.song.clone());
        let duration = song.as_ref().map_or(Duration::ZERO, |song| song.duration);
        let idle = song.is_none();
        let last = self.following(cx).is_none();
        let shuffled = self.queue.is_shuffled();
        let (repeat_icon, repeat_label) = match self.repeat {
            Repeat::Off => (IconName::Repeat, "Repeat: off"),
            Repeat::All => (IconName::Repeat, "Repeat: all"),
            Repeat::One => (IconName::Repeat1, "Repeat: one song"),
        };
        let (icon, label) = if self.is_playing() {
            (IconName::Pause, "Pause")
        } else {
            (IconName::Play, "Play")
        };
        let time_width = px(if duration < HOUR { 36. } else { 52. });
        let time = |time: Duration| div().flex_none().w(time_width).child(clock(time));
        let muted = cx.theme().muted_foreground;
        let (volume_icon, volume_label) = if self.is_muted(cx) {
            (IconName::VolumeX, "Unmute")
        } else {
            (IconName::Volume2, "Mute")
        };
        let open_artist = artist_handler(cx);
        let star = song
            .clone()
            .map(|song| star_button(Favourite::Song(song), &self.favourites, cx).small());
        let add = song.clone().map(|song| {
            add_button(
                Button::new("add-current-to-playlist").ghost().small(),
                Anchor::BottomLeft,
                vec![song],
                &self.playlists,
            )
        });
        let cover_id = song.as_ref().and_then(|song| song.cover.as_deref());
        let cover = cover(&self.covers, cover_id, px(48.), cx);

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
                            .w(px(260.))
                            .flex_none()
                            .when_some(song, |row, song| {
                                let album = song.album_id.clone();
                                let link = |part: Stateful<Div>| {
                                    part.when_some(album.clone(), |part, album| {
                                        part.cursor_pointer()
                                            .hover(|part| part.underline())
                                            .on_click(cx.listener(move |_, _, _, cx| {
                                                cx.emit(GoToAlbum(album.clone()))
                                            }))
                                    })
                                };
                                row.child(link(div().id("current-cover").flex_none().child(cover)))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(
                                                link(div().id("current-title"))
                                                    .truncate()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .child(song.title.clone()),
                                            )
                                            .child(
                                                artist_links(
                                                    &song.artist,
                                                    &song.artists,
                                                    &open_artist,
                                                )
                                                .text_xs()
                                                .text_color(muted),
                                            ),
                                    )
                                    .child(div().flex().gap_3().children(star).children(add))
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
                                        Button::new("shuffle")
                                            .icon(IconName::Shuffle)
                                            .ghost()
                                            .small()
                                            .selected(shuffled)
                                            .accessibility_label("Shuffle")
                                            .tooltip(if shuffled {
                                                "Shuffle: on"
                                            } else {
                                                "Shuffle: off"
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.toggle_shuffle(cx)
                                            })),
                                    )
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
                                    )
                                    .child(
                                        Button::new("repeat")
                                            .icon(repeat_icon)
                                            .ghost()
                                            .small()
                                            .selected(self.repeat != Repeat::Off)
                                            .accessibility_label("Repeat")
                                            .tooltip(repeat_label)
                                            .on_click(
                                                cx.listener(|this, _, _, cx| this.cycle_repeat(cx)),
                                            ),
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
                                    .font_features(FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
                                    .child(time(self.position()).text_right())
                                    .child(
                                        div()
                                            .flex_1()
                                            .child(Slider::new(&self.progress).disabled(idle)),
                                    )
                                    .child(time(duration)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap_3()
                            .w(px(216.))
                            .flex_none()
                            .child(
                                Button::new("mute")
                                    .icon(volume_icon)
                                    .ghost()
                                    .small()
                                    .tooltip(volume_label)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_mute(window, cx);
                                    })),
                            )
                            .child(div().w(px(90.)).mr_2().child(Slider::new(&self.volume)))
                            .child(
                                Button::new("lyrics")
                                    .icon(IconName::MessageSquareQuote)
                                    .ghost()
                                    .small()
                                    .selected(self.panel == Some(Panel::Lyrics))
                                    .tooltip("Lyrics")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_panel(Panel::Lyrics, cx);
                                    })),
                            )
                            .child(
                                Button::new("queue")
                                    .icon(IconName::ListMusic)
                                    .ghost()
                                    .small()
                                    .selected(self.panel == Some(Panel::Queue))
                                    .tooltip("Queue")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_panel(Panel::Queue, cx)
                                    })),
                            ),
                    ),
            )
    }
}
