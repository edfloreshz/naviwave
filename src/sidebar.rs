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

use crate::{
    library::Library,
    pages::Page,
    subsonic::{AlbumOrder, AlbumSource},
};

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

impl AlbumSource {
    pub fn title(&self) -> &str {
        match self {
            Self::Library(order) => order.title(),
            Self::Artist(artist) => &artist.name,
        }
    }
}

impl Library {
    pub fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let searching = !self.search.read(cx).value().trim().is_empty();
        let selected = match self.pages.root() {
            Page::Albums(grid) => match grid.source {
                AlbumSource::Library(order) => order,
                AlbumSource::Artist(_) => AlbumOrder::Name,
            },
            _ => AlbumOrder::Name,
        };
        let items = AlbumOrder::ALL.map(|order| {
            SidebarMenuItem::new(order.title())
                .icon(order.icon())
                .active(!searching && order == selected)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.show_albums(order, window, cx)),
                )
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
