use gpui_kit::{
    component::{
        ActiveTheme as _, Disableable as _, Selectable as _,
        button::{Button, ButtonGroup},
        menu::{DropdownMenu as _, PopupMenuItem},
        scroll::ScrollableElement as _,
        switch::Switch,
    },
    *,
};

use super::{Appearance, Settings};
use crate::{
    config::Account,
    features::{catalog::Catalog, covers::Covers, library::SECTIONS},
    ui::{MARGIN, count},
};

const WIDTH: Pixels = px(640.);

pub enum SettingsEvent {
    Changed(Settings),
    SignOut,
}

pub struct SettingsPage {
    settings: Settings,
    account: Account,
    catalog: Entity<Catalog>,
    covers: Entity<Covers>,
    covers_size: Option<u64>,
    scroll: ScrollHandle,
    _measure: Task<()>,
}

impl EventEmitter<SettingsEvent> for SettingsPage {}

impl SettingsPage {
    pub fn new(
        settings: Settings,
        account: Account,
        catalog: Entity<Catalog>,
        covers: Entity<Covers>,
        cx: &mut Context<Self>,
    ) -> Self {
        let size = covers.read(cx).saved_size(cx);
        Self {
            settings,
            account,
            catalog,
            covers,
            covers_size: None,
            scroll: ScrollHandle::new(),
            _measure: Self::show_size(size, cx),
        }
    }

    fn show_size(size: Task<u64>, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let size = size.await;
            this.update(cx, |this, cx| {
                this.covers_size = Some(size);
                cx.notify();
            })
            .ok();
        })
    }

    fn change(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        change(&mut self.settings);
        cx.emit(SettingsEvent::Changed(self.settings));
        cx.notify();
    }

    fn clear_covers(&mut self, cx: &mut Context<Self>) {
        self.covers_size = None;
        let size = self.covers.update(cx, |covers, cx| covers.delete_saved(cx));
        self._measure = Self::show_size(size, cx);
        cx.notify();
    }

    pub fn view(&mut self, cx: &mut Context<Self>) -> Div {
        let groups = [
            group(
                "General",
                [
                    row("Appearance", "", self.appearance(cx), cx),
                    row(
                        "Start page",
                        "The page naviui opens on",
                        self.start_page(cx),
                        cx,
                    ),
                ],
                cx,
            ),
            group(
                "Playback",
                [row(
                    "Report plays to the server",
                    "Keeps play counts, Recently played and Most played up to date",
                    Switch::new("report-plays")
                        .checked(self.settings.report_plays)
                        .accessibility_label("Report plays to the server")
                        .on_click(cx.listener(|this, checked, _, cx| {
                            this.change(|settings| settings.report_plays = *checked, cx);
                        })),
                    cx,
                )],
                cx,
            ),
            group("Library", [self.library(cx), self.saved_covers(cx)], cx),
            group(
                "Account",
                [row(
                    self.account.username.clone(),
                    self.account.url.clone(),
                    Button::new("settings-sign-out")
                        .label("Sign out")
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::SignOut))),
                    cx,
                )],
                cx,
            ),
        ];
        div()
            .size_full()
            .child(
                div()
                    .id("settings")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_6()
                            .w_full()
                            .max_w(WIDTH + MARGIN * 2.)
                            .p(MARGIN)
                            .children(groups)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(concat!("naviui ", env!("CARGO_PKG_VERSION"))),
                            ),
                    ),
            )
            .vertical_scrollbar(&self.scroll)
    }

    fn appearance(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let chosen = self.settings.appearance;
        ButtonGroup::new("appearance")
            .outline()
            .children(Appearance::ALL.map(|appearance| {
                Button::new(appearance.name())
                    .label(appearance.name())
                    .selected(appearance == chosen)
            }))
            .on_click(cx.listener(|this, selected: &Vec<usize>, _, cx| {
                if let Some(index) = selected.first() {
                    let appearance = Appearance::ALL[*index];
                    this.change(|settings| settings.appearance = appearance, cx);
                }
            }))
    }

    fn start_page(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let page = cx.entity();
        let chosen = self.settings.start_page;
        Button::new("start-page")
            .label(chosen.title())
            .dropdown_caret(true)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                SECTIONS.into_iter().fold(menu, |menu, section| {
                    let page = page.clone();
                    menu.item(
                        PopupMenuItem::new(section.title())
                            .checked(section == chosen)
                            .on_click(move |_, _, cx| {
                                page.update(cx, |page, cx| {
                                    page.change(|settings| settings.start_page = section, cx);
                                });
                            }),
                    )
                })
            })
    }

    fn library(&self, cx: &mut Context<Self>) -> Div {
        let catalog = self.catalog.read(cx);
        let refreshing = catalog.is_syncing();
        let detail = match catalog.counts() {
            Some((songs, albums)) => {
                format!("{}, {}", count(songs, "song"), count(albums, "album"))
            }
            None => "Not loaded yet".to_owned(),
        };
        let button = Button::new("refresh")
            .label(if refreshing {
                "Refreshing…"
            } else {
                "Refresh"
            })
            .disabled(refreshing)
            .on_click(cx.listener(|this, _, _, cx| {
                this.catalog.update(cx, |catalog, cx| catalog.refresh(cx));
            }));
        row("Music", detail, button, cx)
    }

    fn saved_covers(&self, cx: &mut Context<Self>) -> Div {
        let detail = match self.covers_size {
            Some(0) => "None saved".to_owned(),
            Some(size) => format!("{} on this computer", megabytes(size)),
            None => "Checking…".to_owned(),
        };
        let button = Button::new("clear-covers")
            .label("Clear")
            .disabled(self.covers_size.is_none_or(|size| size == 0))
            .on_click(cx.listener(|this, _, _, cx| this.clear_covers(cx)));
        row("Saved covers", detail, button, cx)
    }
}

fn group<const N: usize>(title: &'static str, rows: [Div; N], cx: &App) -> Div {
    let border = cx.theme().border;
    let rows = rows.into_iter().enumerate().map(|(index, row)| {
        if index == 0 {
            row
        } else {
            row.border_t_1().border_color(border)
        }
    });
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
        .child(
            div()
                .rounded(px(8.))
                .border_1()
                .border_color(border)
                .children(rows),
        )
}

fn row(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    let detail = Some(detail.into()).filter(|detail| !detail.is_empty());
    div()
        .flex()
        .items_center()
        .gap_4()
        .min_h(px(60.))
        .px_4()
        .py_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(title.into()))
                .children(detail.map(|detail| {
                    div()
                        .truncate()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(detail)
                })),
        )
        .child(div().flex_none().child(control))
}

fn megabytes(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1_000_000.;
    if megabytes < 0.1 {
        "Less than 0.1 MB".to_owned()
    } else {
        format!("{megabytes:.1} MB")
    }
}
