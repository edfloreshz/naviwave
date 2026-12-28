use std::sync::Arc;

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Sizable as _,
        button::{Button, ButtonVariants as _},
    },
    prelude::FluentBuilder as _,
    *,
};

use super::Playback;
use crate::features::{favourites::star_button, playlists::add_button};
use crate::{
    subsonic::{Favourite, Song},
    ui::{MARGIN, clock},
};

pub fn song_row(
    index: usize,
    song: &Arc<Song>,
    lead: Div,
    detail: Option<Div>,
    playback: &Entity<Playback>,
    cx: &mut App,
) -> Stateful<Div> {
    let active = playback.read(cx).is_current(song);
    let muted = cx.theme().muted_foreground;
    let hover = cx.theme().list_hover;
    let group = SharedString::from(format!("song-{index}"));
    let added = song.clone();
    let favourites = playback.read(cx).favourites().clone();
    let favourite = Favourite::Song(song.clone());
    let starred = favourites.read(cx).contains(&favourite);
    let add = add_button(
        Button::new("add-to-playlist").ghost().small(),
        vec![song.clone()],
        playback.read(cx).playlists(),
    );
    let playback = playback.clone();
    div()
        .id(("song", index))
        .group(group.clone())
        .flex()
        .items_center()
        .w_full()
        .h(px(44.))
        .px(MARGIN)
        .gap_4()
        .cursor_pointer()
        .hover(move |row| row.bg(hover))
        .when(active, |row| {
            row.bg(cx.theme().list_active)
                .font_weight(FontWeight::SEMIBOLD)
        })
        .child(lead)
        .child(div().flex_1().truncate().child(song.title.clone()))
        .when_some(detail, |row, detail| {
            row.child(detail.flex_1().text_color(muted))
        })
        .child(
            div()
                .flex_none()
                .when(!starred, |button| {
                    button
                        .opacity(0.)
                        .group_hover(group.clone(), |button| button.opacity(1.))
                })
                .child(star_button(favourite, &favourites, cx).small()),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .gap_1()
                .opacity(0.)
                .group_hover(group, |button| button.opacity(1.))
                .child(add)
                .child(
                    Button::new("enqueue")
                        .icon(IconName::ListPlus)
                        .ghost()
                        .small()
                        .tooltip("Add to queue")
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            playback.update(cx, |playback, cx| {
                                playback.enqueue(std::slice::from_ref(&added), cx);
                            });
                        }),
                ),
        )
        .child(
            div()
                .flex_none()
                .text_color(muted)
                .child(clock(song.duration)),
        )
}
