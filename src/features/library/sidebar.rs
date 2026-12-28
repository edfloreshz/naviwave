use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Icon, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        input::Input,
        sidebar::{Sidebar, SidebarCollapsible, SidebarGroup, SidebarMenu, SidebarMenuItem},
    },
    *,
};

use super::{
    Library,
    drop_menu::{DropMenu, drop_area},
    pages::Section,
};
use crate::{
    features::{dragging::DropTarget, menus::playlist_menu, playlists::name_new},
    subsonic::AlbumOrder,
    titlebar::{HEADER_HEIGHT, REPLACES_TITLEBAR, window_handle},
};

pub const SIDEBAR_WIDTH: Pixels = px(210.);
const SEARCH_GAP: Pixels = px(12.);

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
    pub fn sidebar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let searching = !self.search.read(cx).value().trim().is_empty();
        let items = SECTIONS.map(|section| {
            SidebarMenuItem::new(section.title())
                .icon(icon(section))
                .active(!searching && self.section == Some(section))
                .on_click(cx.listener(move |this, _, window, cx| this.show(section, window, cx)))
        });
        let shown = self.shown_playlist(cx).cloned();
        let playlists = self.playlists.read(cx).all().iter().map(|playlist| {
            let id = playlist.id.clone();
            let menu = playlist_menu(id.clone(), self.playback.clone());
            SidebarMenuItem::new(playlist.name.clone())
                .id(SharedString::from(id.clone()))
                .icon(IconName::ListMusic)
                .active(!searching && shown.as_ref() == Some(&id))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.show_playlist(&id, window, cx)),
                )
                .context_menu(menu)
        });
        let playlists = SidebarMenu::new().children(playlists.collect::<Vec<_>>());
        let targets = self.playlists.read(cx).all().iter().map(|playlist| {
            let target = DropTarget::Playlist(playlist.id.clone());
            playlist.editable.then_some(target)
        });
        let playlists = DropMenu::new(playlists, targets.collect(), &self.playback);
        let items = DropMenu::new(
            SidebarMenu::new().children(items),
            Vec::new(),
            &self.playback,
        );
        let entity = self.playlists.clone();
        let playback = self.playback.clone();
        let color = cx.theme().primary;
        let playlists = SidebarGroup::new("Playlists")
            .suffix(move |_, _| {
                let playlists = entity.clone();
                let button = Button::new("new-playlist")
                    .icon(IconName::Plus)
                    .ghost()
                    .xsmall()
                    .tooltip("New playlist")
                    .on_click(move |_, window, cx| name_new(&playlists, Vec::new(), window, cx));
                let area = div().rounded(px(4.));
                drop_area(area, &DropTarget::NewPlaylist, &playback, color).child(button)
            })
            .child(playlists);
        let status = if self.catalog.read(cx).is_offline() {
            "Offline".into()
        } else {
            self.host.clone()
        };
        let account = div()
            .flex()
            .items_center()
            .gap_1()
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
                Button::new("settings")
                    .icon(IconName::Settings)
                    .ghost()
                    .small()
                    .selected(!searching && self.section == Some(Section::Settings))
                    .tooltip("Settings")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.show(Section::Settings, window, cx);
                    })),
            )
            .child(
                Button::new("sign-out")
                    .icon(IconName::LogOut)
                    .ghost()
                    .small()
                    .tooltip("Sign out")
                    .on_click(cx.listener(|this, _, _, cx| this.sign_out(cx))),
            );

        let buttons = (REPLACES_TITLEBAR && !window.is_fullscreen()).then(|| {
            let space = div()
                .flex_none()
                .h(HEADER_HEIGHT - SEARCH_GAP)
                .bg(cx.theme().sidebar)
                .border_r_1()
                .border_color(cx.theme().sidebar_border);
            window_handle("window-buttons", space)
        });
        let sidebar = Sidebar::new("sidebar")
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
            .child(SidebarGroup::new("Library").child(items))
            .child(playlists)
            .footer(account);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(SIDEBAR_WIDTH)
            .h_full()
            .children(buttons)
            .child(div().flex_1().min_h_0().child(sidebar))
    }
}

fn icon(section: Section) -> IconName {
    match section {
        Section::Artists => IconName::MicVocal,
        Section::Songs => IconName::Music,
        Section::Favourites => IconName::Star,
        Section::Settings => IconName::Settings,
        Section::Albums(AlbumOrder::Name) => IconName::DiscAlbum,
        Section::Albums(AlbumOrder::Added) => IconName::CalendarPlus,
        Section::Albums(AlbumOrder::Played) => IconName::Clock,
        Section::Albums(AlbumOrder::MostPlayed) => IconName::TrendingUp,
    }
}
