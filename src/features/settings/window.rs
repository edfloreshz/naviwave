use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme as _, Icon, Sizable as _, scroll::ScrollableElement as _},
    prelude::FluentBuilder as _,
    *,
};

use super::{Settings, style::palette};
use crate::{
    config::Account,
    features::{catalog::Catalog, covers::Covers},
    titlebar::{self, HEADER_HEIGHT, REPLACES_TITLEBAR, window_handle},
};

const SIZE: Size<Pixels> = size(px(700.), px(500.));
const SIDEBAR_WIDTH: Pixels = px(200.);

#[derive(Clone, Copy, PartialEq)]
pub enum Pane {
    General,
    Appearance,
    Playback,
    Library,
    About,
}

pub enum SettingsEvent {
    Changed(Settings),
    SignOut,
}

pub struct SettingsView {
    pub(super) settings: Settings,
    pub(super) account: Account,
    pub(super) catalog: Entity<Catalog>,
    pub(super) covers: Entity<Covers>,
    pub(super) covers_size: Option<u64>,
    pane: Pane,
    focus: FocusHandle,
    scroll: ScrollHandle,
    measure: Task<()>,
}

#[derive(Default)]
pub struct SettingsWindow {
    handle: Option<AnyWindowHandle>,
    opening: Option<Task<()>>,
}

impl EventEmitter<SettingsEvent> for SettingsView {}

impl Pane {
    const MAIN: [Self; 4] = [
        Self::General,
        Self::Appearance,
        Self::Playback,
        Self::Library,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Playback => "Playback",
            Self::Library => "Library",
            Self::About => "About naviui",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::General => IconName::Settings,
            Self::Appearance => IconName::Palette,
            Self::Playback => IconName::Play,
            Self::Library => IconName::DiscAlbum,
            Self::About => IconName::Info,
        }
    }
}

impl SettingsWindow {
    pub fn show<T: 'static>(
        &mut self,
        view: &Entity<SettingsView>,
        owner: fn(&mut T) -> &mut Self,
        cx: &mut Context<T>,
    ) -> bool {
        if self.opening.is_some() {
            return false;
        }
        let shown = self.handle.is_some_and(|handle| {
            handle
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
        });
        if shown {
            return false;
        }
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, SIZE, cx)),
            titlebar: Some(titlebar::options()),
            app_owns_titlebar_drag: REPLACES_TITLEBAR,
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };
        let view = view.clone();
        let opened = open_window(options, cx, move |window, cx| {
            window.set_window_title("Settings");
            let focus = view.read(cx).focus.clone();
            focus.focus(window, cx);
            view
        });
        self.opening = Some(cx.spawn(async move |this, cx| {
            let handle = opened.await.map(|(handle, _)| handle);
            let kept = this.update(cx, |this, _| {
                let this = owner(this);
                this.opening = None;
                this.handle = handle.as_ref().ok().copied();
            });
            if kept.is_err()
                && let Ok(handle) = handle
            {
                handle
                    .update(cx, |_, window, _| window.remove_window())
                    .ok();
            }
        }));
        true
    }

    pub fn close(&mut self, cx: &mut App) {
        if let Some(opening) = self.opening.take() {
            opening.detach();
        }
        if let Some(handle) = self.handle.take() {
            cx.defer(move |cx| {
                handle
                    .update(cx, |_, window, _| window.remove_window())
                    .ok();
            });
        }
    }
}

impl SettingsView {
    pub fn new(
        settings: Settings,
        account: Account,
        catalog: Entity<Catalog>,
        covers: Entity<Covers>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            settings,
            account,
            catalog,
            covers,
            covers_size: None,
            pane: Pane::General,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            measure: Task::ready(()),
        }
    }

    fn open(&mut self, pane: Pane, cx: &mut Context<Self>) {
        self.pane = pane;
        self.scroll.set_offset(Point::default());
        if pane == Pane::Library {
            let size = self.covers.read(cx).saved_size(cx);
            self.show_size(size, cx);
        }
        cx.notify();
    }

    fn show_size(&mut self, size: Task<u64>, cx: &mut Context<Self>) {
        self.measure = cx.spawn(async move |this, cx| {
            let size = size.await;
            this.update(cx, |this, cx| {
                this.covers_size = Some(size);
                cx.notify();
            })
            .ok();
        });
    }

    pub(super) fn clear_covers(&mut self, cx: &mut Context<Self>) {
        self.covers_size = None;
        let size = self.covers.update(cx, |covers, cx| covers.delete_saved(cx));
        self.show_size(size, cx);
        cx.notify();
    }

    pub(super) fn change(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        change(&mut self.settings);
        cx.emit(SettingsEvent::Changed(self.settings));
        cx.notify();
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let top = div().flex_none().h(if REPLACES_TITLEBAR {
            HEADER_HEIGHT
        } else {
            px(12.)
        });
        let main = Pane::MAIN.map(|pane| self.item(pane, cx));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(SIDEBAR_WIDTH)
            .h_full()
            .bg(palette(cx).sidebar)
            .child(window_handle("settings-buttons", top))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(px(2.))
                    .px(px(10.))
                    .pb(px(10.))
                    .children(main)
                    .child(div().flex_1())
                    .child(self.item(Pane::About, cx)),
            )
    }

    fn item(&self, pane: Pane, cx: &mut Context<Self>) -> Stateful<Div> {
        let palette = palette(cx);
        let selected = pane == self.pane;
        div()
            .id(pane.title())
            .role(Role::Tab)
            .aria_label(pane.title())
            .aria_selected(selected)
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(30.))
            .px(px(10.))
            .rounded(px(7.))
            .when(selected, |item| item.bg(palette.accent).text_color(white()))
            .when(!selected, |item| {
                item.hover(move |item| item.bg(palette.hover))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.open(pane, cx)))
            .child(Icon::new(pane.icon()).small())
            .child(pane.title())
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = div()
            .flex()
            .flex_none()
            .items_center()
            .h(HEADER_HEIGHT)
            .px_5()
            .text_base()
            .font_weight(FontWeight::SEMIBOLD)
            .child(self.pane.title());
        let content = match self.pane {
            Pane::General => self.general(cx),
            Pane::Appearance => self.appearance(cx),
            Pane::Playback => self.playback(cx),
            Pane::Library => self.library(cx),
            Pane::About => self.about(cx),
        };
        div()
            .track_focus(&self.focus)
            .flex()
            .size_full()
            .bg(palette(cx).window)
            .text_color(cx.theme().foreground)
            .text_sm()
            .child(self.sidebar(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(window_handle("settings-title", title))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .child(
                                div()
                                    .id("settings-pane")
                                    .size_full()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll)
                                    .child(content.flex().flex_col().gap_6().px_5().pb_5()),
                            )
                            .vertical_scrollbar(&self.scroll),
                    ),
            )
    }
}
