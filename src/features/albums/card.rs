use gpui_kit::{component::ActiveTheme as _, *};

use crate::{
    features::covers::{Covers, cover},
    subsonic::Album,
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
    cx: &mut App,
) -> Stateful<Div> {
    div()
        .id(("album", index))
        .flex()
        .flex_col()
        .flex_none()
        .w(size)
        .cursor_pointer()
        .hover(|card| card.opacity(0.85))
        .child(cover(covers, album.cover.as_deref(), size, cx))
        .child(
            div()
                .mt_2()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(album.name.clone()),
        )
        .child(
            div()
                .truncate()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(album.artist.clone()),
        )
}
