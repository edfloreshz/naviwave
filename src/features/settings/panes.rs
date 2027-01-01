use gpui_kit::{
    component::{
        ActiveTheme as _, Disableable as _,
        menu::{DropdownMenu as _, PopupMenuItem},
        slider::Slider,
        switch::Switch,
    },
    *,
};

use super::{
    Appearance, Layout, Limit, Settings, SettingsEvent, SettingsView,
    style::{button, group, palette, row},
    window::Pane,
};
use crate::{
    audio::{Crossfade, Equalizer, Levelling, OutputDevice, Preset},
    config::{Account, Kind},
    features::{
        downloads::confirm_remove_all,
        library::{SECTIONS, Section},
        updates::{CURRENT, Check, open_download_page},
    },
    server::Quality,
    ui::{MenuButton as _, app_icon, count, file_size, heading, label},
};

#[derive(Clone, Copy, PartialEq)]
pub enum Setting {
    Servers,
    StartPage,
    Appearance,
    Layout,
    AdaptiveAccent,
    StreamingQuality,
    Output,
    Levelling,
    Crossfade,
    Equalizer,
    Autoplay,
    ReportPlays,
    SyncQueue,
    Music,
    DownloadQuality,
    Downloads,
    DownloadLimit,
    Covers,
    CoverLimit,
    Version,
    CheckUpdates,
}

impl Setting {
    pub const ALL: [Self; 21] = [
        Self::Servers,
        Self::StartPage,
        Self::Appearance,
        Self::Layout,
        Self::AdaptiveAccent,
        Self::StreamingQuality,
        Self::Output,
        Self::Levelling,
        Self::Crossfade,
        Self::Equalizer,
        Self::Autoplay,
        Self::ReportPlays,
        Self::SyncQueue,
        Self::Music,
        Self::DownloadQuality,
        Self::Downloads,
        Self::DownloadLimit,
        Self::Covers,
        Self::CoverLimit,
        Self::Version,
        Self::CheckUpdates,
    ];

    pub fn pane(self) -> Pane {
        match self {
            Self::Servers | Self::StartPage => Pane::General,
            Self::Appearance | Self::Layout | Self::AdaptiveAccent => Pane::Appearance,
            Self::StreamingQuality
            | Self::Output
            | Self::Levelling
            | Self::Crossfade
            | Self::Equalizer
            | Self::Autoplay
            | Self::ReportPlays
            | Self::SyncQueue => Pane::Playback,
            Self::Music
            | Self::DownloadQuality
            | Self::Downloads
            | Self::DownloadLimit
            | Self::Covers
            | Self::CoverLimit => Pane::Library,
            Self::Version | Self::CheckUpdates => Pane::About,
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Self::Servers => "servers account sign out log out user username address switch add",
            Self::StartPage => "open naviwave on startup start page launch home",
            Self::Appearance => "appearance theme system light dark mode colour color",
            Self::Layout => {
                "album and playlist pages layout design default compact header title large cover artwork"
            }
            Self::AdaptiveAccent => {
                "accent colour color match album playlist cover artwork adaptive dynamic theme"
            }
            Self::StreamingQuality => {
                "streaming quality bitrate original lossless high medium low data convert"
            }
            Self::Levelling => {
                "even out volume levelling leveling normalize normalise loudness replaygain replay gain song album"
            }
            Self::Output => {
                "output device play through speakers headphones sound card audio interface"
            }
            Self::Crossfade => "crossfade cross fade blend songs overlap transition gapless",
            Self::Equalizer => {
                "equalizer equaliser eq sound bass treble voices preset frequency tone"
            }
            Self::Autoplay => {
                "autoplay similar songs radio instant mix keep playing when the queue ends"
            }
            Self::DownloadQuality => {
                "download quality bitrate original lossless flac high medium low offline convert"
            }
            Self::ReportPlays => {
                "report plays to the server scrobble play counts recently played most played history"
            }
            Self::SyncQueue => {
                "continue on other devices sync queue resume pick up position phone server"
            }
            Self::Music => "music library refresh sync update songs albums",
            Self::Downloads => {
                "downloads downloaded music offline storage disk space remove delete"
            }
            Self::DownloadLimit => "download limit cap maximum size storage disk space",
            Self::CoverLimit => {
                "saved cover limit cap maximum size cache artwork storage disk space"
            }
            Self::Covers => "saved covers clear cache artwork images storage disk space",
            Self::Version => "about naviwave version update independent navidrome jellyfin",
            Self::CheckUpdates => "check for updates automatically new version release github",
        }
    }
}

const OUTPUT_WIDTH: Pixels = px(200.);
const PREVIEW: Size<Pixels> = size(px(104.), px(68.));

impl SettingsView {
    pub(super) fn setting(&self, setting: Setting, cx: &mut Context<Self>) -> Div {
        match setting {
            Setting::Servers => self.servers(cx),
            Setting::StartPage => {
                let page = self.choice(
                    "Open Naviwave on",
                    self.settings.read(cx).start_page,
                    &SECTIONS,
                    Section::title,
                    |settings, page| settings.start_page = page,
                    cx,
                );
                row("Open Naviwave on", "", page, cx)
            }
            Setting::Appearance => self.appearance(cx),
            Setting::Layout => {
                let detail = match self.settings.read(cx).layout {
                    Layout::Compact => "The cover and title sit in the header bar.",
                    Layout::Default => "A large cover and the title sit above the songs.",
                };
                let layout = self.choice(
                    "Album and playlist pages",
                    self.settings.read(cx).layout,
                    &Layout::ALL,
                    Layout::name,
                    |settings, layout| settings.layout = layout,
                    cx,
                );
                row("Album and playlist pages", detail, layout, cx)
            }
            Setting::AdaptiveAccent => self.adaptive_accent(cx),
            Setting::StreamingQuality => {
                let chosen = self.settings.read(cx).streaming_quality;
                let detail = match chosen {
                    Quality::Original => "Plays the files as they are on the server.",
                    _ => "The server converts larger files. Applies from the next song.",
                };
                let quality = self.choice(
                    "Streaming quality",
                    chosen,
                    &Quality::STREAMING,
                    Quality::name,
                    |settings, quality| settings.streaming_quality = quality,
                    cx,
                );
                row("Streaming quality", detail, quality, cx)
            }
            Setting::Levelling => {
                let chosen = self.settings.read(cx).levelling;
                let detail = match chosen {
                    Levelling::Off => "Plays every song at the level it was recorded.",
                    Levelling::Song => {
                        "Makes songs equally loud. Songs without ReplayGain tags don't change."
                    }
                    Levelling::Album => {
                        "Makes albums equally loud. Songs without ReplayGain tags don't change."
                    }
                };
                let levelling = self.choice(
                    "Even out volume",
                    chosen,
                    &Levelling::ALL,
                    Levelling::name,
                    |settings, levelling| settings.levelling = levelling,
                    cx,
                );
                row("Even out volume", detail, levelling, cx)
            }
            Setting::Output => self.output(cx),
            Setting::Crossfade => {
                let crossfade = self.choice(
                    "Crossfade",
                    self.settings.read(cx).crossfade,
                    &Crossfade::ALL,
                    Crossfade::name,
                    |settings, crossfade| settings.crossfade = crossfade,
                    cx,
                );
                let detail =
                    "Blends each song into the next. Albums played in order stay as they are.";
                row("Crossfade", detail, crossfade, cx)
            }
            Setting::Equalizer => self.equalizer_row(cx),
            Setting::DownloadQuality => {
                let chosen = self.settings.read(cx).download_quality;
                let detail = match chosen {
                    Quality::Original => "Saves the files as they are on the server.",
                    Quality::Lossless => {
                        "Converts other lossless formats to FLAC and keeps the rest as they are."
                    }
                    _ => "The server converts larger files. Applies to new downloads.",
                };
                let quality = self.choice(
                    "Download quality",
                    chosen,
                    &Quality::DOWNLOADS,
                    Quality::name,
                    |settings, quality| settings.download_quality = quality,
                    cx,
                );
                row("Download quality", detail, quality, cx)
            }
            Setting::Autoplay => self.autoplay(cx),
            Setting::ReportPlays => self.report_plays(cx),
            Setting::SyncQueue => self.sync_queue(cx),
            Setting::Music => self.music(cx),
            Setting::Downloads => self.downloads(cx),
            Setting::Covers => self.saved_covers(cx),
            Setting::DownloadLimit => {
                let limit = self.choice(
                    "Download limit",
                    self.settings.read(cx).download_limit,
                    &Limit::DOWNLOADS,
                    Limit::name,
                    |settings, limit| settings.download_limit = limit,
                    cx,
                );
                let detail = "Downloads stop when it's full. Nothing is removed.";
                row("Download limit", detail, limit, cx)
            }
            Setting::CoverLimit => {
                let limit = self.choice(
                    "Saved cover limit",
                    self.settings.read(cx).cover_limit,
                    &Limit::COVERS,
                    Limit::name,
                    |settings, limit| settings.cover_limit = limit,
                    cx,
                );
                let detail = "The oldest covers are removed to make room.";
                row("Saved cover limit", detail, limit, cx)
            }
            Setting::Version => self.version(cx),
            Setting::CheckUpdates => self.check_updates(cx),
        }
    }

    pub(super) fn general(&self, cx: &mut Context<Self>) -> Div {
        let servers = self.setting(Setting::Servers, cx);
        let start = self.setting(Setting::StartPage, cx);
        div()
            .child(group(Some("Servers"), [servers], cx))
            .child(group(Some("Startup"), [start], cx))
    }

    fn servers(&self, cx: &mut Context<Self>) -> Div {
        let accounts = self
            .accounts
            .iter()
            .enumerate()
            .map(|(index, account)| self.server(index, account, cx))
            .collect::<Vec<_>>();
        let add = button("add-server", "Add Server…", cx)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::AddServer)));
        div()
            .children(accounts)
            .child(div().flex().justify_end().py_2().child(add))
    }

    fn server(&self, index: usize, account: &Account, cx: &mut Context<Self>) -> Div {
        let palette = palette(cx);
        let current = *account == self.account;
        let (color, text) = match current {
            true => (palette.accent, palette.on_accent),
            false => (palette.button, cx.theme().foreground),
        };
        let initial = account.username.chars().next().unwrap_or('?');
        let switch = (!current).then(|| {
            let account = account.clone();
            button(("switch", index), "Switch", cx)
                .accessibility_label(format!("Switch to {}", account.host()))
                .on_click(
                    cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::Switch(account.clone()))),
                )
        });
        let leaving = account.clone();
        let leave = button(("sign-out", index), "Sign Out", cx)
            .accessibility_label(format!("Sign Out of {}", account.host()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.accounts.retain(|account| *account != leaving);
                cx.emit(SettingsEvent::SignOut(leaving.clone()));
                cx.notify();
            }));
        div()
            .flex()
            .items_center()
            .gap_3()
            .py_3()
            .border_b_1()
            .border_color(palette.line)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(38.))
                    .rounded_full()
                    .bg(color)
                    .text_color(text)
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(initial.to_uppercase().to_string()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(label(("host", index), account.host()).truncate())
                    .child(
                        label(
                            ("username", index),
                            match current {
                                true => format!("{} · In use", account.username),
                                false => account.username.clone(),
                            },
                        )
                        .truncate()
                        .text_xs()
                        .text_color(palette.muted),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap_2()
                    .children(switch)
                    .child(leave),
            )
    }

    fn appearance(&self, cx: &mut Context<Self>) -> Div {
        let choices = Appearance::ALL.map(|appearance| self.preview(appearance, cx));
        div().flex().justify_around().py_4().children(choices)
    }

    fn adaptive_accent(&self, cx: &mut Context<Self>) -> Div {
        let adapt = Switch::new("adaptive-accent")
            .checked(self.settings.read(cx).adaptive_accent)
            .color(palette(cx).accent)
            .accessibility_label("Match accent to artwork")
            .on_click(cx.listener(|this, checked, _, cx| {
                this.change(|settings| settings.adaptive_accent = *checked, cx);
            }));
        let detail = "Follows the page you're on. The player follows the playing song.";
        row("Match accent to artwork", detail, adapt, cx)
    }

    fn output(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.settings.read(cx).output.clone();
        let missing = chosen.as_ref().filter(|it| !self.outputs.contains(it));
        let detail = match missing {
            Some(_) if !self.outputs.is_empty() => {
                "Not connected. Music plays through the system default."
            }
            _ => "",
        };
        let choices = [None].into_iter().chain(self.outputs.iter().map(Some));
        let choices: Vec<_> = choices
            .chain(missing.map(Some))
            .map(|it| it.cloned())
            .collect();
        let name = |output: &Option<OutputDevice>| {
            let name = output.as_ref().map(|output| output.name.clone());
            SharedString::from(name.unwrap_or_else(|| "System default".to_owned()))
        };
        let view = cx.entity();
        let button = button("output", name(&chosen), cx)
            .accessibility_label(format!("Play through: {}", name(&chosen)))
            .max_w(OUTPUT_WIDTH)
            .dropdown_caret(true)
            .opens_menu()
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                choices.iter().fold(menu, |menu, choice| {
                    let (view, picked) = (view.clone(), choice.clone());
                    menu.item(
                        PopupMenuItem::new(name(choice))
                            .checked(*choice == chosen)
                            .on_click(move |_, _, cx| {
                                view.update(cx, |view, cx| {
                                    view.change(|settings| settings.output = picked.clone(), cx);
                                });
                            }),
                    )
                })
            });
        row("Play through", detail, button, cx)
    }

    fn equalizer_row(&self, cx: &mut Context<Self>) -> Div {
        let equalizer = self.equalizer(cx);
        let view = cx.entity();
        let preset = button("equalizer", equalizer.preset.name(), cx)
            .accessibility_label(format!("Equalizer: {}", equalizer.preset.name()))
            .dropdown_caret(true)
            .opens_menu()
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                Preset::ALL.into_iter().fold(menu, |menu, preset| {
                    let view = view.clone();
                    menu.item(
                        PopupMenuItem::new(preset.name())
                            .checked(preset == equalizer.preset)
                            .on_click(move |_, window, cx| {
                                view.update(cx, |view, cx| view.choose_preset(preset, window, cx));
                            }),
                    )
                })
            });
        let heading = row("Equalizer", "", preset, cx);
        if equalizer.preset == Preset::Off {
            return heading;
        }
        let palette = palette(cx);
        let labels = Equalizer::labels().into_iter().zip(equalizer.bands());
        let bands = labels.zip(&self.bands).map(|((label, value), band)| {
            let value = match value {
                0. => "0".to_owned(),
                value => format!("{value:+}"),
            };
            div()
                .flex()
                .flex_col()
                .flex_1()
                .items_center()
                .gap_2()
                .text_xs()
                .child(value)
                .child(
                    Slider::new(band)
                        .vertical()
                        .flex_none()
                        .bg(palette.accent)
                        .accessibility_label(format!("{label} hertz")),
                )
                .child(div().text_color(palette.muted).child(label))
        });
        div()
            .child(heading)
            .child(div().flex().pt_2().pb_3().children(bands))
    }

    fn choose_preset(&mut self, preset: Preset, window: &mut Window, cx: &mut Context<Self>) {
        self.change(|settings| settings.equalizer.preset = preset, cx);
        let values = self.settings.read(cx).equalizer.bands();
        for (band, value) in self.bands.iter().zip(values) {
            band.update(cx, |band, cx| band.set_value(value, window, cx));
        }
    }

    fn autoplay(&self, cx: &mut Context<Self>) -> Div {
        let autoplay = Switch::new("autoplay")
            .checked(self.settings.read(cx).autoplay)
            .color(palette(cx).accent)
            .accessibility_label("Autoplay")
            .on_click(cx.listener(|this, checked, _, cx| {
                this.change(|settings| settings.autoplay = *checked, cx);
            }));
        let detail = "Keeps playing similar songs when the queue ends.";
        row("Autoplay", detail, autoplay, cx)
    }

    fn report_plays(&self, cx: &mut Context<Self>) -> Div {
        let report = Switch::new("report-plays")
            .checked(self.settings.read(cx).report_plays)
            .color(palette(cx).accent)
            .accessibility_label("Report plays to the server")
            .on_click(cx.listener(|this, checked, _, cx| {
                this.change(|settings| settings.report_plays = *checked, cx);
            }));
        let detail = "Keeps play counts, Recently played and Most played up to date.";
        row("Report plays to the server", detail, report, cx)
    }

    fn sync_queue(&self, cx: &mut Context<Self>) -> Div {
        let sync = Switch::new("sync-queue")
            .checked(self.settings.read(cx).sync_queue)
            .color(palette(cx).accent)
            .accessibility_label("Continue on other devices")
            .on_click(cx.listener(|this, checked, _, cx| {
                this.change(|settings| settings.sync_queue = *checked, cx);
            }));
        let detail = "Saves the queue and your place in it on the server.";
        row("Continue on other devices", detail, sync, cx)
    }

    pub(super) fn settings_in(&self, pane: Pane) -> impl Iterator<Item = Setting> + use<> {
        let syncs = self.account.kind == Kind::Subsonic;
        Setting::ALL
            .into_iter()
            .filter(move |it| it.pane() == pane && (syncs || *it != Setting::SyncQueue))
    }

    fn music(&self, cx: &mut Context<Self>) -> Div {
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
        row("Music", music, refresh, cx)
    }

    fn downloads(&self, cx: &mut Context<Self>) -> Div {
        let downloads = self.downloads.read(cx);
        let detail = match downloads.totals() {
            (0, _) => "Download albums, playlists and songs to play them offline.".to_owned(),
            (songs, size) => {
                let (songs, size) = (count(songs, "song"), file_size(size));
                format!("{songs}, {size} on this computer")
            }
        };
        let remove = button("remove-downloads", "Remove All…", cx)
            .accessibility_label("Remove All Downloads…")
            .disabled(downloads.is_empty())
            .on_click(cx.listener(|this, _, window, cx| {
                confirm_remove_all(&this.downloads, window, cx);
            }));
        row("Downloads", detail, remove, cx)
    }

    fn saved_covers(&self, cx: &mut Context<Self>) -> Div {
        let covers = match self.covers_size {
            Some(0) => "None saved".to_owned(),
            Some(size) => format!("{} on this computer", file_size(size)),
            None => "Checking…".to_owned(),
        };
        let clear = button("clear-covers", "Clear", cx)
            .accessibility_label("Clear Saved Covers")
            .disabled(self.covers_size.is_none_or(|size| size == 0))
            .on_click(cx.listener(|this, _, _, cx| this.clear_covers(cx)));
        row("Saved covers", covers, clear, cx)
    }

    fn version(&self, cx: &mut Context<Self>) -> Div {
        let updates = self.updates.read(cx);
        let available = updates.available();
        let detail = match (available, updates.state()) {
            (Some(version), _) => format!("Version {version} is out."),
            (None, Check::NotYet) => String::new(),
            (None, Check::Checking) => "Checking for updates…".to_owned(),
            (None, Check::Done) => "You have the latest version.".to_owned(),
            (None, Check::Failed) => "Couldn't check for updates.".to_owned(),
        };
        let button = if available.is_some() {
            button("download-update", "Download", cx).on_click(|_, _, cx| open_download_page(cx))
        } else {
            button("check-updates", "Check Now", cx)
                .disabled(updates.state() == Check::Checking)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.updates.update(cx, |updates, cx| updates.check(cx));
                }))
        };
        row(format!("Version {CURRENT}"), detail, button, cx)
    }

    fn check_updates(&self, cx: &mut Context<Self>) -> Div {
        let check = Switch::new("check-updates-automatically")
            .checked(self.settings.read(cx).check_updates)
            .color(palette(cx).accent)
            .accessibility_label("Check for updates automatically")
            .on_click(cx.listener(|this, checked, _, cx| {
                this.change(|settings| settings.check_updates = *checked, cx);
            }));
        let detail = "Asks GitHub once a day and tells you when a new version is out.";
        row("Check for updates automatically", detail, check, cx)
    }

    pub(super) fn about(&self, cx: &mut Context<Self>) -> Div {
        let muted = palette(cx).muted;
        let version = self.setting(Setting::Version, cx);
        let check = self.setting(Setting::CheckUpdates, cx);
        div()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .pt_4()
                    .child(app_icon(px(80.), cx))
                    .child(
                        heading("Naviwave")
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        label("about", "A music player for Navidrome, Subsonic and Jellyfin servers")
                            .text_color(muted),
                    )
                    .child(
                        label("independence", "An independent app, not affiliated with or endorsed by the Navidrome or Jellyfin projects.")
                            .max_w(px(340.))
                            .text_xs()
                            .text_center()
                            .text_color(muted),
                    ),
            )
            .child(group(None, [version, check], cx))
    }

    fn choice<T: Copy + PartialEq + 'static>(
        &self,
        label: &'static str,
        chosen: T,
        choices: &'static [T],
        name: fn(T) -> &'static str,
        choose: fn(&mut Settings, T),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<T> {
        let view = cx.entity();
        button(label, name(chosen), cx)
            .accessibility_label(format!("{label}: {}", name(chosen)))
            .dropdown_caret(true)
            .opens_menu()
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                choices.iter().fold(menu, |menu, choice| {
                    let (view, choice) = (view.clone(), *choice);
                    menu.item(
                        PopupMenuItem::new(name(choice))
                            .checked(choice == chosen)
                            .on_click(move |_, _, cx| {
                                view.update(cx, |view, cx| {
                                    view.change(|settings| choose(settings, choice), cx);
                                });
                            }),
                    )
                })
            })
    }

    fn preview(&self, appearance: Appearance, cx: &mut Context<Self>) -> Stateful<Div> {
        let selected = appearance == self.settings.read(cx).appearance;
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
            .aria_toggled(if selected {
                Toggled::True
            } else {
                Toggled::False
            })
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
            .bg(color(0xe5e5e5, 0x404040))
    };
    div()
        .flex()
        .flex_1()
        .h_full()
        .overflow_hidden()
        .bg(color(0xffffff, 0x0a0a0a))
        .child(
            div()
                .flex_none()
                .w(relative(0.3))
                .h_full()
                .bg(color(0xf0f0f0, 0x1c1c1c)),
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
