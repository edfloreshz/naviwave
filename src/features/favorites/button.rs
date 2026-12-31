use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Icon,
        button::{Button, ButtonVariants as _},
    },
    *,
};

use super::Favorites;
use crate::subsonic::Favorite;

pub fn star_button(item: Favorite, favorites: &Entity<Favorites>, cx: &App) -> Button {
    let (icon, label) = if favorites.read(cx).contains(&item) {
        let icon = Icon::new(IconName::StarFill).text_color(cx.theme().warning);
        (icon, "Remove from favorites")
    } else {
        (Icon::new(IconName::Star), "Add to favorites")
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
