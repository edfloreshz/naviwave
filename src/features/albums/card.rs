use gpui_kit::{
    component::{ActiveTheme as _, Sizable as _},
    prelude::FluentBuilder as _,
    *,
};

use crate::{
    features::{
        artists::{ArtistHandler, artist_links},
        covers::{Covers, cover},
        dragging::{Music, draggable},
        favourites::star_button,
        playback::Playback,
    },
    subsonic::{Album, Favourite},
    ui::MARGIN,
};

pub const GAP: Pixels = px(20.);
const MIN_CELL: Pixels = px(150.);

pub fn columns(width: Pixels) -> (usize, Pixels) {
    let inner = width - MARGIN * 2.;
    let columns = (((inner + GAP) / (MIN_CELL + GAP)) as usize).max(1);
    let gaps = GAP * (columns - 1) as f32;
    (columns, ((inner - gaps) / columns as f32).floor())
}

pub fn album_card(
    index: usize,
    album: &Album,
    size: Pixels,
    covers: &Entity<Covers>,
    playback: &Entity<Playback>,
    open_artist: &ArtistHandler,
    cx: &mut App,
) -> Stateful<Div> {
    let group = SharedString::from(format!("album-{index}"));
    let favourite = Favourite::Album(album.clone());
    let favourites = playback.read(cx).favourites().clone();
    let starred = favourites.read(cx).contains(&favourite);
    let star = div()
        .absolute()
        .top_2()
        .right_2()
        .rounded(px(6.))
        .bg(cx.theme().background)
        .when(!starred, |star| {
            star.opacity(0.)
                .group_hover(group.clone(), |star| star.opacity(1.))
        })
        .child(star_button(favourite, &favourites, cx).small());
    draggable(div().id(("album", index)), Music::Album(album.clone()))
        .group(group)
        .flex()
        .flex_col()
        .flex_none()
        .w(size)
        .cursor_pointer()
        .hover(|card| card.opacity(0.85))
        .child(
            div()
                .relative()
                .child(cover(covers, album.cover.as_deref(), size, cx))
                .child(star),
        )
        .child(
            div()
                .mt_2()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(album.name.clone()),
        )
        .child(
            artist_links(&album.artist, &album.artists, open_artist)
                .text_xs()
                .text_color(cx.theme().muted_foreground),
        )
}
