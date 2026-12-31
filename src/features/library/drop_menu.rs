use gpui_kit::{
    component::{
        ActiveTheme as _, Collapsible,
        sidebar::{SidebarItem, SidebarMenu},
    },
    prelude::FluentBuilder as _,
    *,
};

use crate::features::{
    dragging::{DropTarget, Music, accepts, draggable},
    playback::{DraggedEntry, Playback},
    playlists::{DraggedSong, playlist_icon},
};

const ICON_LEFT: Pixels = px(7.);

#[derive(Clone)]
pub struct PlaylistRow {
    pub id: String,
    pub active: bool,
    pub editable: bool,
}

#[derive(Clone)]
pub struct DropMenu {
    menu: SidebarMenu,
    playback: Entity<Playback>,
    playlists: Vec<PlaylistRow>,
}

impl DropMenu {
    pub fn new(
        menu: SidebarMenu,
        playlists: Vec<PlaylistRow>,
        playback: &Entity<Playback>,
    ) -> Self {
        Self {
            menu,
            playlists,
            playback: playback.clone(),
        }
    }
}

impl Collapsible for DropMenu {
    fn is_collapsed(&self) -> bool {
        self.menu.is_collapsed()
    }

    fn collapsed(mut self, collapsed: bool) -> Self {
        self.menu = self.menu.collapsed(collapsed);
        self
    }
}

impl SidebarItem for DropMenu {
    fn render(
        self,
        id: impl Into<ElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement {
        let color = cx.theme().primary;
        let text = cx.theme().sidebar_foreground;
        let active_text = cx.theme().sidebar_accent_foreground;
        let areas = self.playlists.iter().enumerate().map(|(index, playlist)| {
            let group = SharedString::from(format!("playlist-{}", playlist.id));
            let icon = playlist_icon(&playlist.id, group.clone(), &self.playback, cx);
            let icon = div()
                .id(SharedString::from(playlist.id.clone()))
                .child(icon);
            let area = div()
                .group(group)
                .flex()
                .items_center()
                .pl(ICON_LEFT)
                .text_color(if playlist.active { active_text } else { text })
                .flex_1()
                .rounded(cx.theme().radius)
                .border_1()
                .border_color(transparent_black())
                .child(icon);
            let area = match playlist.editable {
                true => {
                    let target = DropTarget::Playlist(playlist.id.clone());
                    drop_area(area, &target, &self.playback, color)
                }
                false => area,
            };
            let dragged = Music::Playlist(playlist.id.clone());
            draggable(area.id(("drag-playlist", index)), dragged, &self.playback)
        });
        let areas = div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .gap_2()
            .children(areas.collect::<Vec<_>>());
        div()
            .relative()
            .child(self.menu.render(id, window, cx))
            .when(!self.playlists.is_empty(), |menu| menu.child(areas))
    }
}

pub fn drop_area(area: Div, target: &DropTarget, playback: &Entity<Playback>, color: Hsla) -> Div {
    let area = accepts::<Music>(area, target, playback, color);
    let area = accepts::<DraggedSong>(area, target, playback, color);
    accepts::<DraggedEntry>(area, target, playback, color)
}
