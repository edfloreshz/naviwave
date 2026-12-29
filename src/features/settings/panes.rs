use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Icon,
        menu::{DropdownMenu as _, PopupMenuItem},
        switch::Switch,
    },
    *,
};

use super::{
    Appearance, SettingsEvent, SettingsView,
    style::{button, group, palette, row},
};
use crate::{features::library::SECTIONS, ui::count};

const PREVIEW: Size<Pixels> = size(px(104.), px(68.));

impl SettingsView {
    pub(super) fn general(&self, cx: &mut Context<Self>) -> Div {
        let initial = self.account.username.chars().next().unwrap_or('?');
        let account = div()
            .flex()
            .items_center()
            .gap_3()
            .py_3()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(38.))
                    .rounded_full()
                    .bg(palette(cx).accent)
                    .text_color(white())
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(initial.to_uppercase().to_string()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(self.account.username.clone()))
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(palette(cx).muted)
                            .child(self.account.url.clone()),
                    ),
            )
            .child(
                button("sign-out", "Sign Out", cx)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::SignOut))),
            );
        let start = row("Open naviui on", "", self.start_page(cx), cx);
        div()
            .child(group(Some("Account"), [account], cx))
            .child(group(Some("Startup"), [start], cx))
    }

    pub(super) fn appearance(&self, cx: &mut Context<Self>) -> Div {
        let choices = Appearance::ALL.map(|appearance| self.preview(appearance, cx));
        let choices = div().flex().justify_around().py_4().children(choices);
        div().child(group(None, [choices], cx))
    }

    pub(super) fn playback(&self, cx: &mut Context<Self>) -> Div {
        let report = Switch::new("report-plays")
            .checked(self.settings.report_plays)
            .color(palette(cx).accent)
            .accessibility_label("Report plays to the server")
            .on_click(cx.listener(|this, checked, _, cx| {
                this.change(|settings| settings.report_plays = *checked, cx);
            }));
        let detail = "Keeps play counts, Recently played and Most played up to date.";
        let report = row("Report plays to the server", detail, report, cx);
        div().child(group(None, [report], cx))
    }

    pub(super) fn library(&self, cx: &mut Context<Self>) -> Div {
        let catalog = self.catalog.read(cx);
        let refreshing = catalog.is_syncing();
        let music = match catalog.counts() {
            Some((songs, albums)) => {
                format!("{}, {}", count(songs, "song"), count(albums, "album"))
            }
            None => "Not loaded yet".to_owned(),
        };
        let refresh = if refreshing {
            "Refreshing…"
        } else {
            "Refresh"
        };
        let refresh = button("refresh", refresh, cx)
            .disabled(refreshing)
            .on_click(cx.listener(|this, _, _, cx| {
                this.catalog.update(cx, |catalog, cx| catalog.refresh(cx));
            }));
        let covers = match self.covers_size {
            Some(0) => "None saved".to_owned(),
            Some(size) => format!("{} on this computer", megabytes(size)),
            None => "Checking…".to_owned(),
        };
        let clear = button("clear-covers", "Clear", cx)
            .disabled(self.covers_size.is_none_or(|size| size == 0))
            .on_click(cx.listener(|this, _, _, cx| this.clear_covers(cx)));
        let rows = [
            row("Music", music, refresh, cx),
            row("Saved covers", covers, clear, cx),
        ];
        div().child(group(None, rows, cx))
    }

    pub(super) fn about(&self, cx: &mut Context<Self>) -> Div {
        let muted = palette(cx).muted;
        let version = div().text_color(muted).child(env!("CARGO_PKG_VERSION"));
        div()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .pt_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(64.))
                            .rounded(px(15.))
                            .bg(palette(cx).accent)
                            .text_color(white())
                            .child(Icon::new(IconName::Music).size(px(32.))),
                    )
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("naviui"),
                    )
                    .child(
                        div()
                            .text_color(muted)
                            .child("A music player for Navidrome and Subsonic servers"),
                    ),
            )
            .child(group(None, [row("Version", "", version, cx)], cx))
    }

    fn start_page(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        let chosen = self.settings.start_page;
        button("start-page", chosen.title(), cx)
            .dropdown_caret(true)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                SECTIONS.into_iter().fold(menu, |menu, section| {
                    let view = view.clone();
                    menu.item(
                        PopupMenuItem::new(section.title())
                            .checked(section == chosen)
                            .on_click(move |_, _, cx| {
                                view.update(cx, |view, cx| {
                                    view.change(|settings| settings.start_page = section, cx);
                                });
                            }),
                    )
                })
            })
    }

    fn preview(&self, appearance: Appearance, cx: &mut Context<Self>) -> Stateful<Div> {
        let selected = appearance == self.settings.appearance;
        let ring = if selected {
            palette(cx).accent
        } else {
            transparent_black()
        };
        let halves: &[bool] = match appearance {
            Appearance::System => &[false, true],
            Appearance::Light => &[false],
            Appearance::Dark => &[true],
        };
        let halves = halves.iter().map(|dark| sample(*dark, cx));
        div()
            .id(appearance.name())
            .role(Role::RadioButton)
            .aria_label(appearance.name())
            .aria_selected(selected)
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.change(|settings| settings.appearance = appearance, cx);
            }))
            .child(
                div()
                    .p(px(2.))
                    .rounded(px(10.))
                    .border_2()
                    .border_color(ring)
                    .child(
                        div()
                            .flex()
                            .w(PREVIEW.width)
                            .h(PREVIEW.height)
                            .rounded(px(6.))
                            .overflow_hidden()
                            .border_1()
                            .border_color(cx.theme().border)
                            .children(halves),
                    ),
            )
            .child(appearance.name())
    }
}

fn sample(dark: bool, cx: &App) -> Div {
    let color = |light, night| rgb(if dark { night } else { light });
    let line = |width: f32| {
        div()
            .h(px(5.))
            .w(relative(width))
            .rounded_full()
            .bg(color(0xd4d4d8, 0x4a4a4d))
    };
    div()
        .flex()
        .flex_1()
        .h_full()
        .overflow_hidden()
        .bg(color(0xffffff, 0x1e1e1e))
        .child(
            div()
                .flex_none()
                .w(relative(0.3))
                .h_full()
                .bg(color(0xe6e6e9, 0x363638)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .gap(px(6.))
                .p(px(8.))
                .child(line(0.6).bg(palette(cx).accent))
                .child(line(1.))
                .child(line(0.8)),
        )
}

fn megabytes(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1_000_000.;
    if megabytes < 0.1 {
        "Less than 0.1 MB".to_owned()
    } else {
        format!("{megabytes:.1} MB")
    }
}
