use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Sizable as _,
        button::{Button, ButtonVariants as _},
    },
    prelude::FluentBuilder as _,
    *,
};

use crate::{
    features::{
        artists::{ArtistHandler, artist_links},
        covers::{Covers, cover},
        dragging::{Music, draggable},
        favorites::star_button,
        playback::Playback,
    },
    server::{Album, Favorite},
    ui::{MARGIN, more_actions},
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
    let favorite = Favorite::Album(album.clone());
    let favorites = playback.read(cx).favorites().clone();
    let starred = favorites.read(cx).contains(&favorite);
    let star = div()
        .flex_none()
        .when(!starred, |star| {
            star.opacity(0.)
                .group_hover(group.clone(), |star| star.opacity(1.))
        })
        .child(star_button(favorite, &favorites, cx).small());
    let artwork = SharedString::from(format!("artwork-{index}"));
    let play = div()
        .absolute()
        .bottom_2()
        .right_2()
        .opacity(0.)
        .group_hover(artwork.clone(), |play| play.opacity(1.))
        .child(
            Button::new("play-album")
                .icon(IconName::Play)
                .primary()
                .rounded(px(16.))
                .accessibility_label(format!("Play {}", album.name))
                .tooltip("Play")
                .on_click({
                    let (playback, album) = (playback.clone(), album.id.clone());
                    move |_, _, cx| {
                        cx.stop_propagation();
                        playback.update(cx, |playback, cx| playback.play_album(&album, cx));
                    }
                }),
        );
    draggable(
        div().id(("album", index)),
        Music::Album(album.clone()),
        playback,
    )
    .role(Role::ListItem)
    .aria_label(format!("{}, {}", album.name, album.artist))
    .group(group)
    .flex()
    .flex_col()
    .flex_none()
    .w(size)
    .cursor_pointer()
    .hover(|card| card.opacity(0.85))
    .child(
        div()
            .group(artwork)
            .relative()
            .child(cover(covers, album.cover.as_deref(), size, cx))
            .child(play),
    )
    .child(
        div()
            .mt_2()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(album.name.clone()),
                    )
                    .child(
                        artist_links(&album.artist, &album.artists, open_artist)
                            .text_xs()
                            .text_color(cx.theme().muted_foreground),
                    ),
            )
            .child(star),
    )
    .child(more_actions())
}
