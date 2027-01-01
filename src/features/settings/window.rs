use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Icon, Sizable as _,
        input::{Input, InputEvent, InputState},
        scroll::ScrollableElement as _,
        slider::{SliderEvent, SliderState},
    },
    prelude::FluentBuilder as _,
    *,
};

use super::{
    Settings,
    style::{group, palette},
};
use crate::{
    audio::{BANDS, BOOST_LIMIT, Equalizer, OutputDevice},
    config::Account,
    features::{
        catalog::{Catalog, Filter},
        covers::Covers,
        downloads::Downloads,
        updates::Updates,
    },
    glass,
    menu::{self, Search},
    titlebar::{
        self, CONTROLS_INSET, HEADER_HEIGHT, REPLACES_TITLEBAR, Side, window_controls,
        window_handle,
    },
    ui::heading,
};

const SIZE: Size<Pixels> = size(px(700.), px(500.));
const SMALLEST: Size<Pixels> = size(px(620.), px(400.));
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
    Equalizer(Equalizer),
    Switch(Account),
    AddServer,
    SignOut(Account),
}

pub struct SettingsView {
    pub(super) settings: Entity<Settings>,
    equalizer: Option<Equalizer>,
    pub(super) account: Account,
    pub(super) accounts: Vec<Account>,
    pub(super) catalog: Entity<Catalog>,
    pub(super) covers: Entity<Covers>,
    pub(super) downloads: Entity<Downloads>,
    pub(super) updates: Entity<Updates>,
    pub(super) covers_size: Option<u64>,
    pub(super) outputs: Vec<OutputDevice>,
    pub(super) bands: [Entity<SliderState>; BANDS],
    pane: Pane,
    search: Option<Entity<InputState>>,
    filter: Filter,
    focus: FocusHandle,
    scroll: ScrollHandle,
    measure: Task<()>,
    finding_outputs: Task<()>,
    searching: Option<Subscription>,
    _updated: [Subscription; 2],
    _bands: [Subscription; BANDS],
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
            Self::About => "About Naviwave",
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
            window_decorations: titlebar::DECORATIONS,
            window_min_size: Some(SMALLEST),
            is_minimizable: false,
            window_background: glass::background(),
            ..Default::default()
        };
        let view = view.clone();
        let opened = open_window(options, cx, move |window, cx| {
            window.set_window_title("Settings");
            glass::reveal(window, cx);
            view.update(cx, |view, cx| view.prepare(window, cx));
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
        settings: Entity<Settings>,
        account: Account,
        accounts: Vec<Account>,
        catalog: Entity<Catalog>,
        covers: Entity<Covers>,
        downloads: Entity<Downloads>,
        cx: &mut Context<Self>,
    ) -> Self {
        let updates = Updates::shared(cx);
        let values = settings.read(cx).equalizer.bands();
        let bands = values.map(|value| {
            cx.new(|_| {
                SliderState::new()
                    .min(-BOOST_LIMIT)
                    .max(BOOST_LIMIT)
                    .step(0.5)
                    .default_value(value)
            })
        });
        let watched = std::array::from_fn(|index| {
            cx.subscribe(&bands[index], move |this, _, event, cx| match event {
                SliderEvent::Change(value) => {
                    let mut equalizer = this.equalizer(cx);
                    equalizer.set_band(index, value.end());
                    this.equalizer = Some(equalizer);
                    cx.emit(SettingsEvent::Equalizer(equalizer));
                    cx.notify();
                }
                SliderEvent::Release(_) => {
                    if let Some(equalizer) = this.equalizer.take() {
                        this.change(|settings| settings.equalizer = equalizer, cx);
                    }
                }
            })
        });
        Self {
            equalizer: None,
            account,
            accounts,
            catalog,
            covers,
            downloads,
            covers_size: None,
            outputs: Vec::new(),
            bands,
            pane: Pane::General,
            search: None,
            filter: Filter::default(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            measure: Task::ready(()),
            finding_outputs: Task::ready(()),
            searching: None,
            _updated: [
                cx.observe(&updates, |_, _, cx| cx.notify()),
                cx.observe(&settings, |_, _, cx| cx.notify()),
            ],
            settings,
            _bands: watched,
            updates,
        }
    }

    fn prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search")
                .clean_on_escape()
        });
        self.searching = Some(cx.subscribe(&search, |this, input, event, cx| {
            if let InputEvent::Change = event {
                this.filter = Filter::new(&input.read(cx).value());
                this.scroll.set_offset(Point::default());
                cx.notify();
            }
        }));
        self.search = Some(search);
        self.focus.focus(window, cx);
        self.measure_covers(cx);
        self.find_outputs(cx);
    }

    fn open(&mut self, pane: Pane, window: &mut Window, cx: &mut Context<Self>) {
        self.pane = pane;
        self.filter = Filter::default();
        if let Some(search) = &self.search {
            search.update(cx, |search, cx| search.set_value("", window, cx));
        }
        self.focus.focus(window, cx);
        self.scroll.set_offset(Point::default());
        match pane {
            Pane::Library => self.measure_covers(cx),
            Pane::Playback => self.find_outputs(cx),
            _ => {}
        }
        cx.notify();
    }

    fn find_outputs(&mut self, cx: &mut Context<Self>) {
        let outputs = cx.background_spawn(async { OutputDevice::all() });
        self.finding_outputs = cx.spawn(async move |this, cx| {
            let outputs = outputs.await;
            this.update(cx, |this, cx| {
                this.outputs = outputs;
                cx.notify();
            })
            .ok();
        });
    }

    fn measure_covers(&mut self, cx: &mut Context<Self>) {
        let size = self.covers.read(cx).saved_size(cx);
        self.show_size(size, cx);
    }

    fn results(&self, cx: &mut Context<Self>) -> Div {
        let panes = Pane::MAIN.into_iter().chain([Pane::About]);
        let groups: Vec<_> = panes
            .filter_map(|pane| {
                let rows: Vec<_> = self
                    .settings_in(pane)
                    .filter(|it| self.filter.starts(it.words()))
                    .map(|it| self.setting(it, cx))
                    .collect();
                (!rows.is_empty()).then(|| group(Some(pane.title()), rows, cx))
            })
            .collect();
        if groups.is_empty() {
            return div().child(self.filter.no_match(cx).pt_8());
        }
        div().children(groups)
    }

    fn pane(&self, pane: Pane, cx: &mut Context<Self>) -> Div {
        if pane == Pane::General {
            return self.general(cx);
        }
        if pane == Pane::About {
            return self.about(cx);
        }
        let rows: Vec<_> = self
            .settings_in(pane)
            .map(|it| self.setting(it, cx))
            .collect();
        div().child(group(None, rows, cx))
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

    pub(super) fn equalizer(&self, cx: &App) -> Equalizer {
        self.equalizer
            .unwrap_or_else(|| self.settings.read(cx).equalizer)
    }

    pub(super) fn change(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let (before, after) = self.settings.update(cx, |settings, cx| {
            let before = settings.cover_limit;
            change(settings);
            cx.notify();
            (before, settings.cover_limit)
        });
        if before != after {
            let limit = after.bytes();
            self.covers_size = None;
            let size = self
                .covers
                .update(cx, |covers, cx| covers.set_limit(limit, cx));
            self.show_size(size, cx);
        }
    }

    fn sidebar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let controls = window_controls(Side::Left, window, cx);
        let top = div()
            .flex()
            .flex_none()
            .items_center()
            .px(px(10.))
            .h(if REPLACES_TITLEBAR || controls.is_some() {
                HEADER_HEIGHT
            } else {
                px(12.)
            })
            .children(controls);
        let main = Pane::MAIN.map(|pane| self.item(pane, cx));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(SIDEBAR_WIDTH)
            .h_full()
            .bg(glass::tint(palette(cx).sidebar, window))
            .child(window_handle("settings-buttons", top))
            .children(self.search.as_ref().map(|search| {
                let icon = Icon::new(IconName::Search)
                    .small()
                    .text_color(palette(cx).muted);
                let search = Input::new(search)
                    .aria_label("Search settings")
                    .prefix(icon)
                    .small()
                    .cleanable(true);
                div()
                    .flex_none()
                    .px(px(10.))
                    .pb(px(10.))
                    .child(glass::field(search, cx))
            }))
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
        let selected = pane == self.pane && self.filter.is_empty();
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
            .when(selected, |item| {
                item.bg(palette.accent).text_color(palette.on_accent)
            })
            .when(!selected, |item| {
                item.hover(move |item| item.bg(palette.hover))
            })
            .on_click(cx.listener(move |this, _, window, cx| this.open(pane, window, cx)))
            .child(Icon::new(pane.icon()).small())
            .child(pane.title())
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, content) = if self.filter.is_empty() {
            (self.pane.title(), self.pane(self.pane, cx))
        } else {
            ("Search results", self.results(cx))
        };
        let title = div()
            .flex()
            .flex_none()
            .items_center()
            .h(HEADER_HEIGHT)
            .justify_between()
            .pl_5()
            .pr(CONTROLS_INSET)
            .text_base()
            .font_weight(FontWeight::SEMIBOLD)
            .child(heading(title))
            .children(window_controls(Side::Right, window, cx));
        div()
            .key_context(menu::SETTINGS)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Search, window, cx| {
                if let Some(search) = &this.search {
                    search.update(cx, |search, cx| {
                        search.focus(window, cx);
                        search.select_all(window, cx);
                    });
                }
            }))
            .flex()
            .size_full()
            .text_color(cx.theme().foreground)
            .text_sm()
            .child(self.sidebar(window, cx))
            .child(
                div()
                    .bg(palette(cx).window)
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
