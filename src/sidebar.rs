use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        sidebar::{Sidebar, SidebarCollapsible, SidebarGroup, SidebarMenu, SidebarMenuItem},
    },
    *,
};

use crate::{library::Library, subsonic::AlbumOrder};

pub const SIDEBAR_WIDTH: Pixels = px(210.);

impl AlbumOrder {
    const ALL: [Self; 4] = [Self::Name, Self::Added, Self::Played, Self::MostPlayed];

    pub fn title(self) -> &'static str {
        match self {
            Self::Name => "Albums",
            Self::Added => "Recently added",
            Self::Played => "Recently played",
            Self::MostPlayed => "Most played",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Name => IconName::DiscAlbum,
            Self::Added => IconName::CalendarPlus,
            Self::Played => IconName::Clock,
            Self::MostPlayed => IconName::TrendingUp,
        }
    }
}

impl Library {
    pub fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = self.album_order();
        let items = AlbumOrder::ALL.map(|order| {
            SidebarMenuItem::new(order.title())
                .icon(order.icon())
                .active(order == selected)
                .on_click(cx.listener(move |this, _, _, cx| this.show_albums(order, cx)))
        });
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
                            .child(self.host.clone()),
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
            .child(SidebarGroup::new("Library").child(SidebarMenu::new().children(items)))
            .footer(account)
    }
}
