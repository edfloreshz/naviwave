use std::rc::Rc;

use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme as _, Collapsible, Icon, Sizable as _, sidebar::SidebarItem},
    prelude::FluentBuilder as _,
    *,
};
use serde::{Deserialize, Serialize};

use super::{Library, LibraryEvent, drop_menu::DropMenu};

const HEADER: Pixels = px(32.);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Group {
    Library,
    Discover,
    Playlists,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Folded {
    library: bool,
    discover: bool,
    playlists: bool,
}

impl Folded {
    fn group(&mut self, group: Group) -> &mut bool {
        match group {
            Group::Library => &mut self.library,
            Group::Discover => &mut self.discover,
            Group::Playlists => &mut self.playlists,
        }
    }
}

impl Group {
    fn title(self) -> &'static str {
        match self {
            Self::Library => "Library",
            Self::Discover => "Discover",
            Self::Playlists => "Playlists",
        }
    }
}

#[derive(Clone)]
pub struct FoldingGroup {
    group: Group,
    folded: bool,
    library: Entity<Library>,
    suffix: Option<Rc<dyn Fn() -> AnyElement>>,
    menu: DropMenu,
}

impl FoldingGroup {
    pub fn suffix(mut self, suffix: impl Fn() -> AnyElement + 'static) -> Self {
        self.suffix = Some(Rc::new(suffix));
        self
    }
}

impl Library {
    pub fn folding_group(
        &self,
        group: Group,
        menu: DropMenu,
        cx: &mut Context<Self>,
    ) -> FoldingGroup {
        let mut folded = self.panes.folded;
        FoldingGroup {
            group,
            folded: *folded.group(group),
            library: cx.entity(),
            suffix: None,
            menu,
        }
    }

    fn fold(&mut self, group: Group, cx: &mut Context<Self>) {
        let folded = self.panes.folded.group(group);
        *folded = !*folded;
        cx.emit(LibraryEvent::Panes(self.panes));
        cx.notify();
    }
}

impl Collapsible for FoldingGroup {
    fn is_collapsed(&self) -> bool {
        self.menu.is_collapsed()
    }

    fn collapsed(mut self, collapsed: bool) -> Self {
        self.menu = self.menu.collapsed(collapsed);
        self
    }
}

impl SidebarItem for FoldingGroup {
    fn render(
        self,
        id: impl Into<ElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement {
        let id = id.into();
        let color = cx.theme().sidebar_foreground;
        let title = self.group.title();
        let hovered = SharedString::from(format!("{title}-title"));
        let icon = match self.folded {
            true => IconName::ChevronRight,
            false => IconName::ChevronDown,
        };
        let arrow = div()
            .flex_none()
            .when(!self.folded, |arrow| {
                arrow
                    .opacity(0.)
                    .group_hover(hovered.clone(), |arrow| arrow.opacity(1.))
            })
            .child(Icon::new(icon).xsmall());
        let (group, library) = (self.group, self.library);
        let title = div()
            .id("title")
            .role(Role::Button)
            .aria_label(title)
            .aria_expanded(!self.folded)
            .group(hovered)
            .flex()
            .flex_1()
            .items_center()
            .gap_1()
            .h_full()
            .min_w_0()
            .cursor_pointer()
            .hover(move |title| title.text_color(color))
            .on_click(move |_, _, cx| library.update(cx, |this, cx| this.fold(group, cx)))
            .child(title)
            .child(arrow);
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .h(HEADER)
            .px_2()
            .text_xs()
            .text_color(color.opacity(0.7))
            .child(title)
            .children(self.suffix.map(|suffix| suffix()));
        let menu = (!self.folded).then(|| {
            let id = SharedString::from(format!("{id}-0"));
            self.menu.render(id, window, cx).into_any_element()
        });
        div().id(id).child(header).children(menu)
    }
}
