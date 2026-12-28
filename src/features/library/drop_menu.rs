use gpui_kit::{
    component::{
        ActiveTheme as _, Collapsible,
        sidebar::{SidebarItem, SidebarMenu},
    },
    prelude::FluentBuilder as _,
    *,
};

use crate::features::{
    dragging::{DropTarget, Music, accepts},
    playback::{DraggedEntry, Playback},
    playlists::DraggedSong,
};

#[derive(Clone)]
pub struct DropMenu {
    menu: SidebarMenu,
    playback: Entity<Playback>,
    targets: Vec<Option<DropTarget>>,
}

impl DropMenu {
    pub fn new(
        menu: SidebarMenu,
        targets: Vec<Option<DropTarget>>,
        playback: &Entity<Playback>,
    ) -> Self {
        Self {
            menu,
            targets,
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
        let areas = self.targets.iter().map(|target| {
            let area = div()
                .flex_1()
                .rounded(cx.theme().radius)
                .border_1()
                .border_color(transparent_black());
            match target {
                Some(target) => drop_area(area, target, &self.playback, color),
                None => area,
            }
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
            .when(!self.targets.is_empty(), |menu| menu.child(areas))
    }
}

pub fn drop_area(area: Div, target: &DropTarget, playback: &Entity<Playback>, color: Hsla) -> Div {
    let area = accepts::<Music>(area, target, playback, color);
    let area = accepts::<DraggedSong>(area, target, playback, color);
    accepts::<DraggedEntry>(area, target, playback, color)
}
