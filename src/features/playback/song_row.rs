use std::sync::Arc;

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
    },
    prelude::FluentBuilder as _,
    *,
};

use super::{Playback, UNAVAILABLE};
use crate::features::{favorites::star_button, playlists::add_button, rating::rating_stars};
use crate::{
    server::{Favorite, Rated, Song},
    ui::{MARGIN, SMALL_COVER, clock, more_actions},
};

const STAR_WIDTH: Pixels = px(24.);
const RATING_STAR: Pixels = px(12.);
const RATING_WIDTH: Pixels = px(70.);
const ADD_WIDTH: Pixels = px(52.);
const TIME_WIDTH: Pixels = px(48.);

pub fn song_heading(
    title: impl IntoElement,
    detail: Div,
    rating: Option<impl IntoElement>,
    time: impl IntoElement,
) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .w_full()
        .h(px(32.))
        .px(MARGIN)
        .gap_4()
        .child(div().flex_none().w(SMALL_COVER))
        .child(div().flex().flex_1().min_w_0().child(title))
        .child(detail.flex_1())
        .children(rating.map(|rating| div().flex().flex_none().w(RATING_WIDTH).child(rating)))
        .child(div().flex_none().w(STAR_WIDTH))
        .child(div().flex_none().w(ADD_WIDTH))
        .child(
            div()
                .flex()
                .flex_none()
                .justify_end()
                .min_w(TIME_WIDTH)
                .child(time),
        )
}

pub fn song_row(
    index: usize,
    song: &Arc<Song>,
    lead: Div,
    detail: Option<Div>,
    selected: bool,
    playback: &Entity<Playback>,
    cx: &mut App,
) -> Stateful<Div> {
    let active = playback.read(cx).is_current(song);
    let available = playback.read(cx).is_available(song, cx);
    let downloaded = playback.read(cx).downloads().read(cx).has(&song.id);
    let muted = cx.theme().muted_foreground;
    let hover = cx.theme().list_hover;
    let group = SharedString::from(format!("song-{index}"));
    let added = song.clone();
    let favorites = playback.read(cx).favorites().clone();
    let favorite = Favorite::Song(song.clone());
    let starred = favorites.read(cx).contains(&favorite);
    let catalog = playback.read(cx).catalog().clone();
    let rated = Rated::Song(song.clone());
    let unrated = catalog.read(cx).rating(&rated) == 0;
    let rating = rating_stars(rated, RATING_STAR, &catalog, cx);
    let add = add_button(
        Button::new("add-to-playlist").ghost().small(),
        Anchor::TopRight,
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
        .role(Role::ListItem)
        .aria_label(song_label(song, active, available))
        .aria_selected(selected)
        .when(!available, |row| row.opacity(UNAVAILABLE))
        .map(|row| match selected {
            true => row.bg(cx.theme().list_active),
            false => row.hover(move |row| row.bg(hover)),
        })
        .when(active, |row| row.font_weight(FontWeight::SEMIBOLD))
        .child(lead)
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .when(active, |title| {
                    title.child(Icon::new(IconName::Volume2).small().flex_none())
                })
                .child(div().min_w_0().truncate().child(song.title.clone()))
                .when(downloaded, |title| {
                    title.child(
                        Icon::new(IconName::Download)
                            .xsmall()
                            .flex_none()
                            .text_color(muted),
                    )
                }),
        )
        .when_some(detail, |row, detail| {
            row.child(detail.flex_1().text_color(muted))
        })
        .children(rating.map(|rating| {
            rating.w(RATING_WIDTH).when(unrated, |rating| {
                rating
                    .opacity(0.)
                    .group_hover(group.clone(), |rating| rating.opacity(1.))
            })
        }))
        .child(
            div()
                .flex_none()
                .w(STAR_WIDTH)
                .when(!starred, |button| {
                    button
                        .opacity(0.)
                        .group_hover(group.clone(), |button| button.opacity(1.))
                })
                .child(star_button(favorite, &favorites, cx).small()),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .w(ADD_WIDTH)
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
                .min_w(TIME_WIDTH)
                .text_right()
                .text_color(muted)
                .child(clock(song.duration)),
        )
        .child(more_actions())
}

pub fn song_label(song: &Song, active: bool, available: bool) -> String {
    let mut label = format!("{}, {}, {}", song.title, song.artist, clock(song.duration));
    if active {
        label.push_str(", current song");
    }
    if !available {
        label.push_str(", not available offline");
    }
    label
}
