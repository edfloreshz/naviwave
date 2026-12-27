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

use super::{Library, pages::Section};
use crate::subsonic::AlbumOrder;

pub const SIDEBAR_WIDTH: Pixels = px(210.);

pub const SECTIONS: [Section; 7] = [
    Section::Albums(AlbumOrder::Name),
    Section::Artists,
    Section::Songs,
    Section::Favourites,
    Section::Albums(AlbumOrder::Added),
    Section::Albums(AlbumOrder::Played),
    Section::Albums(AlbumOrder::MostPlayed),
];

impl Library {
    pub fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let searching = !self.search.read(cx).value().trim().is_empty();
        let items = SECTIONS.map(|section| {
            SidebarMenuItem::new(section.title())
                .icon(icon(section))
                .active(!searching && section == self.section)
                .on_click(cx.listener(move |this, _, window, cx| this.show(section, window, cx)))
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

fn icon(section: Section) -> IconName {
    match section {
        Section::Artists => IconName::MicVocal,
        Section::Songs => IconName::Music,
        Section::Favourites => IconName::Star,
        Section::Albums(AlbumOrder::Name) => IconName::DiscAlbum,
        Section::Albums(AlbumOrder::Added) => IconName::CalendarPlus,
        Section::Albums(AlbumOrder::Played) => IconName::Clock,
        Section::Albums(AlbumOrder::MostPlayed) => IconName::TrendingUp,
    }
}
