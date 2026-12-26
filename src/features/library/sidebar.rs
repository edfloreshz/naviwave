use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        input::Input,
        sidebar::{Sidebar, SidebarCollapsible, SidebarGroup, SidebarMenu, SidebarMenuItem},
    },
    *,
};

use super::Library;
use crate::subsonic::AlbumOrder;

pub const SIDEBAR_WIDTH: Pixels = px(210.);

const ORDERS: [AlbumOrder; 4] = [
    AlbumOrder::Name,
    AlbumOrder::Added,
    AlbumOrder::Played,
    AlbumOrder::MostPlayed,
];

impl Library {
    pub fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let searching = !self.search.read(cx).value().trim().is_empty();
        let items = ORDERS.map(|order| {
            SidebarMenuItem::new(order.title())
                .icon(icon(order))
                .active(!searching && order == self.order)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.show_albums(order, window, cx)),
                )
        });
        let status = if self.catalog.read(cx).is_offline() {
            "Offline".into()
        } else {
            self.host.clone()
        };
        let account = div()
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.account.username.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(status),
                    ),
            )
            .child(
                Button::new("sign-out")
                    .icon(IconName::LogOut)
                    .ghost()
                    .small()
                    .tooltip("Sign out")
                    .on_click(cx.listener(|this, _, _, cx| this.sign_out(cx))),
            );

        Sidebar::new("sidebar")
            .collapsible(SidebarCollapsible::None)
            .w(SIDEBAR_WIDTH)
            .header(
                Input::new(&self.search)
                    .prefix(
                        Icon::new(IconName::Search)
                            .small()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .cleanable(true),
            )
            .child(SidebarGroup::new("Library").child(SidebarMenu::new().children(items)))
            .footer(account)
    }
}

fn icon(order: AlbumOrder) -> IconName {
    match order {
        AlbumOrder::Name => IconName::DiscAlbum,
        AlbumOrder::Added => IconName::CalendarPlus,
        AlbumOrder::Played => IconName::Clock,
        AlbumOrder::MostPlayed => IconName::TrendingUp,
    }
}
