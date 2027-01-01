use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Icon,
        menu::{PopupMenu, PopupMenuItem},
    },
    prelude::FluentBuilder as _,
    *,
};

use super::catalog::Catalog;
use crate::{server::Rated, ui::count};

const MOST: u8 = 5;

pub fn rating_stars(item: Rated, size: Pixels, catalog: &Entity<Catalog>, cx: &App) -> Option<Div> {
    if !catalog.read(cx).rates() {
        return None;
    }
    let rating = catalog.read(cx).rating(&item);
    let color = cx.theme().warning;
    let muted = cx.theme().muted_foreground;
    let stars = (1..=MOST).map(|star| {
        let filled = star <= rating;
        let (item, catalog) = (item.clone(), catalog.clone());
        let icon = match filled {
            true => IconName::StarFill,
            false => IconName::Star,
        };
        let label = match star == rating {
            true => format!("Remove {star}-star rating"),
            false => format!("Rate {}", count(star.into(), "star")),
        };
        div()
            .id(("rate", usize::from(star)))
            .role(Role::Button)
            .aria_label(label)
            .flex_none()
            .px(px(1.))
            .cursor_pointer()
            .text_color(if filled { color } else { muted })
            .when(!filled, |star| {
                star.hover(move |star| star.text_color(color))
            })
            .child(Icon::new(icon).size(size))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                let rating = if star == rating { 0 } else { star };
                catalog.update(cx, |catalog, cx| {
                    catalog.rate(std::slice::from_ref(&item), rating, cx);
                });
            })
    });
    Some(div().flex().flex_none().items_center().children(stars))
}

pub fn rate_submenu(
    menu: PopupMenu,
    items: Vec<Rated>,
    catalog: &Entity<Catalog>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    if items.is_empty() || !catalog.read(cx).rates() {
        return menu;
    }
    let catalog = catalog.clone();
    let icon = Some(Icon::new(IconName::Star));
    menu.submenu_with_icon(icon, "Rate", window, cx, move |menu, _, cx| {
        let current = catalog.read(cx);
        let rated: Vec<_> = items.iter().map(|item| current.rating(item)).collect();
        (0..=MOST).rev().fold(menu, |menu, rating| {
            let label = match rating {
                0 => "No rating".to_owned(),
                _ => count(rating.into(), "star"),
            };
            let (items, catalog) = (items.clone(), catalog.clone());
            menu.item(
                PopupMenuItem::new(label)
                    .checked(rated.iter().all(|it| *it == rating))
                    .on_click(move |_, _, cx| {
                        catalog.update(cx, |catalog, cx| catalog.rate(&items, rating, cx));
                    }),
            )
        })
    })
}
