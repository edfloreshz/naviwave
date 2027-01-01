use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants as _},
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    *,
};

use super::{Order, SortBy};
use crate::ui::MenuButton as _;

pub type SortOption = (SortBy, &'static str);

pub fn sort_button(
    options: &'static [SortOption],
    order: Order,
    choose: impl Fn(Order, &mut App) + Clone + 'static,
) -> AnyElement {
    Button::new("sort")
        .icon(IconName::ArrowUpDown)
        .ghost()
        .tooltip("Sort")
        .opens_menu()
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let item = |label, chosen: Order| {
                let choose = choose.clone();
                PopupMenuItem::new(label)
                    .checked(chosen == order)
                    .on_click(move |_, _, cx| choose(chosen, cx))
            };
            let menu = options.iter().fold(menu, |menu, (by, label)| {
                let chosen = if *by == order.by {
                    order
                } else {
                    Order::by(*by)
                };
                menu.item(item(*label, chosen))
            });
            let fixed = order.by == SortBy::Original;
            let direction = |descending| Order {
                descending,
                ..order
            };
            menu.separator()
                .item(item("Ascending", direction(false)).disabled(fixed))
                .item(item("Descending", direction(true)).disabled(fixed))
        })
        .into_any_element()
}
