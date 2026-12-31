use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Icon,
        button::{Button, ButtonVariants as _},
    },
    *,
};

use super::Favorites;
use crate::server::Favorite;

const FILLED_HEART: &[u8] = include_bytes!("../../../assets/heart-fill.svg");

pub fn star_button(item: Favorite, favorites: &Entity<Favorites>, cx: &App) -> Button {
    let (icon, label) = if favorites.read(cx).contains(&item) {
        let icon = Icon::empty()
            .data(FILLED_HEART)
            .text_color(cx.theme().danger);
        (icon, "Remove from favorites")
    } else {
        (Icon::new(IconName::Heart), "Add to favorites")
    };
    let favorites = favorites.clone();
    Button::new("star")
        .icon(icon)
        .ghost()
        .accessibility_label(label)
        .tooltip(label)
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            favorites.update(cx, |favorites, cx| favorites.toggle(&item, cx));
        })
}
