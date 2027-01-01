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
        catalog::ArtistSummary,
        covers::{Covers, cover},
        dragging::{Music, draggable},
        favorites::star_button,
        playback::Playback,
    },
    server::Favorite,
};

pub fn artist_card(
    index: usize,
    summary: &ArtistSummary,
    size: Pixels,
    covers: &Entity<Covers>,
    playback: &Entity<Playback>,
    cx: &mut App,
) -> Stateful<Div> {
    let group = SharedString::from(format!("artist-{index}"));
    let artist = summary.artist.clone();
    let favorite = Favorite::Artist(artist.clone());
    let favorites = playback.read(cx).favorites().clone();
    let starred = favorites.read(cx).contains(&favorite);
    let star = div()
        .flex_none()
        .when(!starred, |star| {
            star.opacity(0.)
                .group_hover(group.clone(), |star| star.opacity(1.))
        })
        .child(star_button(favorite, &favorites, cx).small());
    let picture = covers.update(cx, |covers, cx| {
        covers.portrait(summary.picture.as_ref(), summary.cover.as_ref(), cx)
    });
    let portrait = SharedString::from(format!("portrait-{index}"));
    let play = div()
        .absolute()
        .bottom_2()
        .right_2()
        .opacity(0.)
        .group_hover(portrait.clone(), |play| play.opacity(1.))
        .child(
            Button::new("play-artist")
                .icon(IconName::Play)
                .primary()
                .rounded(px(16.))
                .accessibility_label(format!("Play {}", artist.name))
                .tooltip("Play")
                .on_click({
                    let (playback, artist) = (playback.clone(), artist.clone());
                    move |_, _, cx| {
                        cx.stop_propagation();
                        let catalog = playback.read(cx).catalog().read(cx);
                        let songs = catalog.artist_songs(&artist);
                        if !songs.is_empty() {
                            playback.update(cx, |playback, cx| playback.play_all(&songs, None, cx));
                        }
                    }
                }),
        );
    let name = div()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(artist.name.clone()),
        )
        .when(summary.albums > 0, |name| {
            name.child(
                div()
                    .truncate()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(summary.detail()),
            )
        });
    let card = div()
        .id(("artist", index))
        .role(Role::ListItem)
        .aria_label(artist.name.clone());
    draggable(card, Music::Artist(artist), playback)
        .group(group)
        .flex()
        .flex_col()
        .flex_none()
        .w(size)
        .cursor_pointer()
        .hover(|card| card.opacity(0.85))
        .child(
            div()
                .group(portrait)
                .relative()
                .child(cover(covers, picture.as_deref(), size, cx))
                .child(play),
        )
        .child(
            div()
                .mt_2()
                .flex()
                .items_center()
                .gap_1()
                .child(name)
                .child(star),
        )
}
