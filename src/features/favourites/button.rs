use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Icon,
        button::{Button, ButtonVariants as _},
    },
    *,
};

use super::Favourites;
use crate::subsonic::Favourite;

pub fn star_button(item: Favourite, favourites: &Entity<Favourites>, cx: &App) -> Button {
    let (icon, label) = if favourites.read(cx).contains(&item) {
        let icon = Icon::new(IconName::StarFill).text_color(cx.theme().warning);
        (icon, "Remove from favourites")
    } else {
        (Icon::new(IconName::Star), "Add to favourites")
    };
    let favourites = favourites.clone();
    Button::new("star")
        .icon(icon)
        .ghost()
        .accessibility_label(label)
        .tooltip(label)
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            favourites.update(cx, |favourites, cx| favourites.toggle(&item, cx));
        })
}
