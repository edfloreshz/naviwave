use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        input::Input,
        menu::{DropdownMenu as _, PopupMenuItem},
        sidebar::{Sidebar, SidebarCollapsible, SidebarMenu, SidebarMenuItem},
    },
    *,
};

use super::{
    Library, LibraryEvent,
    drop_menu::{DropMenu, PlaylistRow, drop_area},
    pages::Section,
    resize::Edge,
    sidebar_group::Group,
};
use crate::{
    features::{
        dragging::DropTarget,
        menus::playlist_menu,
        playlists::{name_new, new_smart},
        servers::server_items,
        updates::open_download_page,
    },
    glass,
    server::AlbumOrder,
    titlebar::{CONTROLS_INSET, HEADER_HEIGHT, Side, window_controls, window_handle},
    ui::MenuButton as _,
};

const SEARCH_GAP: Pixels = px(12.);
const SIDEBAR_PADDING: Pixels = px(25.);
const SETTINGS_RIGHT: Pixels = px(12.);
const SELECTOR_WIDTH: Pixels = px(190.);
const SELECTOR_MAX_WIDTH: Pixels = px(320.);

pub const SECTIONS: [Section; 11] = [
    Section::Albums(AlbumOrder::Name),
    Section::Artists,
    Section::Songs,
    Section::Genres,
    Section::Years,
    Section::Favorites,
    Section::Albums(AlbumOrder::Added),
    Section::Albums(AlbumOrder::Played),
    Section::Albums(AlbumOrder::MostPlayed),
    Section::Albums(AlbumOrder::Random),
    Section::Downloads,
];

impl Library {
    pub fn sidebar(
        &self,
        width: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let searching = !self.search.read(cx).value().trim().is_empty();
        let (discover, library): (Vec<_>, Vec<_>) = SECTIONS
            .into_iter()
            .partition(|section| is_discover(*section));
        let menu = |sections: Vec<Section>| {
            let items = sections.into_iter().map(|section| {
                SidebarMenuItem::new(section.title())
                    .icon(icon(section))
                    .active(!searching && self.section == Some(section))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.show(section, window, cx)),
                    )
            });
            let items = SidebarMenu::new().children(items.collect::<Vec<_>>());
            DropMenu::new(items, Vec::new(), &self.playback)
        };
        let (library, discover) = (menu(library), menu(discover));
        let library = self.folding_group(Group::Library, library, cx);
        let discover = self.folding_group(Group::Discover, discover, cx);
        let shown = self.shown_playlist(cx).cloned();
        let playlists = self.playlists.read(cx).all().iter().map(|playlist| {
            let id = playlist.id.clone();
            let menu = playlist_menu(id.clone(), self.playback.clone());
            SidebarMenuItem::new(playlist.name.clone())
                .id(SharedString::from(id.clone()))
                .icon(Icon::new(IconName::ListMusic).text_color(transparent_black()))
                .active(!searching && shown.as_ref() == Some(&id))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.show_playlist(&id, window, cx)),
                )
                .context_menu(menu)
        });
        let playlists = SidebarMenu::new().children(playlists.collect::<Vec<_>>());
        let rows = self
            .playlists
            .read(cx)
            .all()
            .iter()
            .map(|playlist| PlaylistRow {
                id: playlist.id.clone(),
                active: !searching && shown.as_ref() == Some(&playlist.id),
                editable: playlist.editable,
            });
        let playlists = DropMenu::new(playlists, rows.collect(), &self.playback);
        let entity = self.playlists.clone();
        let playback = self.playback.clone();
        let color = cx.theme().primary;
        let playlists = self
            .folding_group(Group::Playlists, playlists, cx)
            .suffix(move || {
                let playlists = entity.clone();
                let button = Button::new("new-playlist")
                    .icon(IconName::Plus)
                    .ghost()
                    .xsmall()
                    .tooltip("New playlist")
                    .opens_menu()
                    .dropdown_menu(move |menu, _, _| {
                        let (plain, smart) = (playlists.clone(), playlists.clone());
                        menu.item(
                            PopupMenuItem::new("New playlist…")
                                .icon(IconName::ListMusic)
                                .on_click(move |_, window, cx| {
                                    name_new(&plain, Vec::new(), window, cx);
                                }),
                        )
                        .item(
                            PopupMenuItem::new("New smart playlist…")
                                .icon(IconName::ListFilter)
                                .on_click(move |_, window, cx| new_smart(&smart, window, cx)),
                        )
                    });
                let area = div().rounded(px(4.));
                drop_area(area, &DropTarget::NewPlaylist, &playback, color)
                    .child(button)
                    .into_any_element()
            });
        let search = Input::new(&self.search)
            .aria_label("Search")
            .prefix(
                Icon::new(IconName::Search)
                    .small()
                    .text_color(cx.theme().muted_foreground),
            )
            .cleanable(true);
        let color = glass::tint(cx.theme().sidebar, window);
        let settings = Button::new("settings")
            .icon(IconName::Settings)
            .ghost()
            .small()
            .tooltip("Settings")
            .on_click(cx.listener(|this, _, _, cx| this.open_settings(cx)));
        let top = div()
            .relative()
            .flex_none()
            .h(HEADER_HEIGHT - SEARCH_GAP)
            .bg(color)
            .border_r_1()
            .border_color(cx.theme().sidebar_border)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right(SETTINGS_RIGHT)
                    .flex()
                    .items_center()
                    .gap_1()
                    .h(HEADER_HEIGHT)
                    .children(self.update_button(cx))
                    .child(settings),
            )
            .children(window_controls(Side::Left, window, cx).map(|controls| {
                div()
                    .absolute()
                    .top_0()
                    .left(CONTROLS_INSET)
                    .flex()
                    .h(HEADER_HEIGHT)
                    .child(controls)
            }));
        let sidebar = Sidebar::new("sidebar")
            .collapsible(SidebarCollapsible::None)
            .w(width)
            .bg(color)
            .header(glass::field(search, cx))
            .child(library)
            .child(discover)
            .child(playlists)
            .footer(self.server_selector(width, cx));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .relative()
            .w(width)
            .h_full()
            .child(window_handle("window-buttons", top))
            .child(div().flex_1().min_h_0().child(sidebar))
            .child(self.grip(Edge::Sidebar, width, cx))
    }

    fn update_button(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let version = self.updates.read(cx).notice()?;
        let title = SharedString::from(format!("Naviwave {version} is out"));
        let updates = self.updates.clone();
        let icon = Icon::new(IconName::CircleArrowDown).text_color(cx.theme().primary);
        let button = Button::new("update")
            .icon(icon)
            .ghost()
            .small()
            .tooltip(title.clone())
            .opens_menu()
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                let updates = updates.clone();
                menu.label(title.clone())
                    .item(
                        PopupMenuItem::new("Download")
                            .icon(IconName::Download)
                            .on_click(|_, _, cx| open_download_page(cx)),
                    )
                    .item(
                        PopupMenuItem::new("Skip this version")
                            .icon(IconName::X)
                            .on_click(move |_, _, cx| {
                                updates.update(cx, |updates, cx| updates.skip(cx));
                            }),
                    )
            });
        Some(button)
    }

    fn server_selector(&self, width: Pixels, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let host = SharedString::from(self.account.host());
        let detail = if self.catalog.read(cx).is_offline() {
            format!("{} · Offline", self.account.username)
        } else {
            self.account.username.clone()
        };
        let label = format!("Server: {host}, {detail}");
        let library = cx.entity();
        let content = div()
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .min_w_0()
            .child(Icon::new(IconName::Server).flex_none().text_color(muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(host))
                    .child(div().truncate().text_xs().text_color(muted).child(detail)),
            )
            .child(
                Icon::new(IconName::ChevronsUpDown)
                    .small()
                    .flex_none()
                    .text_color(muted),
            );
        Button::new("servers")
            .ghost()
            .w(width - SIDEBAR_PADDING)
            .h_auto()
            .p_2()
            .accessibility_label(label)
            .child(content)
            .opens_menu()
            .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, cx| {
                let (switch, add, leave) = (library.clone(), library.clone(), library.clone());
                let this = library.read(cx);
                let menu = menu.min_w(SELECTOR_WIDTH).max_w(SELECTOR_MAX_WIDTH);
                server_items(
                    menu,
                    &this.accounts,
                    Some(&this.account),
                    move |account, _, cx| {
                        switch.update(cx, |_, cx| cx.emit(LibraryEvent::Switch(account.clone())));
                    },
                )
                .separator()
                .item(
                    PopupMenuItem::new("Add Server…")
                        .icon(IconName::Plus)
                        .on_click(move |_, _, cx| {
                            add.update(cx, |_, cx| cx.emit(LibraryEvent::AddServer));
                        }),
                )
                .item(
                    PopupMenuItem::new(format!("Sign Out of {}", this.account.host()))
                        .icon(IconName::LogOut)
                        .on_click(move |_, _, cx| leave.update(cx, |this, cx| this.sign_out(cx))),
                )
            })
    }
}

fn is_discover(section: Section) -> bool {
    matches!(section, Section::Albums(order) if order != AlbumOrder::Name)
}

fn icon(section: Section) -> IconName {
    match section {
        Section::Artists => IconName::MicVocal,
        Section::Songs => IconName::Music,
        Section::Genres => IconName::Guitar,
        Section::Years => IconName::CalendarRange,
        Section::Favorites => IconName::Heart,
        Section::Downloads => IconName::Download,
        Section::Albums(AlbumOrder::Name) => IconName::DiscAlbum,
        Section::Albums(AlbumOrder::Added) => IconName::CalendarPlus,
        Section::Albums(AlbumOrder::Played) => IconName::Clock,
        Section::Albums(AlbumOrder::MostPlayed) => IconName::TrendingUp,
        Section::Albums(AlbumOrder::Random) => IconName::Dices,
    }
}
