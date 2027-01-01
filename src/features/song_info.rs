use std::sync::Arc;

use gpui_kit::{
    component::{ActiveTheme as _, WindowExt as _},
    *,
};

use super::{
    covers::{Covers, cover},
    playback::Playback,
};
use crate::{
    server::{Song, SongFile},
    ui::{clock, day, file_size, grouped, heading, label as text},
};

const WIDTH: Pixels = px(440.);
const COVER: Pixels = px(64.);
const LABEL_WIDTH: Pixels = px(96.);

pub fn show(song: Arc<Song>, playback: &Entity<Playback>, window: &mut Window, cx: &mut App) {
    let info = cx.new(|cx| SongInfo::new(song, playback, cx));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog.title("Song info").w(WIDTH).child(info.clone())
    });
}

struct SongInfo {
    song: Arc<Song>,
    covers: Entity<Covers>,
    file: Option<Result<SongFile, SharedString>>,
    _subscription: Subscription,
}

impl SongInfo {
    fn new(song: Arc<Song>, playback: &Entity<Playback>, cx: &mut Context<Self>) -> Self {
        let playback = playback.read(cx);
        let covers = playback.covers().clone();
        let catalog = playback.catalog().read(cx);
        let song = catalog.song(&song.id).cloned().unwrap_or(song);
        let file = catalog.backend().song_file(&song);
        cx.spawn(async move |this, cx| {
            let file = file.await.map_err(|error| error.to_string().into());
            this.update(cx, |this, cx| {
                this.file = Some(file);
                cx.notify();
            })
            .ok();
        })
        .detach();
        Self {
            song,
            file: None,
            _subscription: cx.observe(&covers, |_, _, cx| cx.notify()),
            covers,
        }
    }

    fn about(&self) -> Vec<(&'static str, String)> {
        let song = &self.song;
        let track = song.track.map(|track| match song.disc {
            disc if disc > 1 => format!("{track} on disc {disc}"),
            _ => track.to_string(),
        });
        let plays = usize::try_from(song.plays).unwrap_or_default();
        let rows = [
            ("Album", Some(song.album.clone())),
            ("Track", track),
            ("Year", song.year.map(|year| year.to_string())),
            ("Genre", Some(song.genres.join(", "))),
            ("Length", Some(clock(song.duration))),
            ("Plays", Some(grouped(plays))),
            ("Added", Some(day(&song.added))),
        ];
        filled(rows)
    }

    fn details(&self, file: &SongFile) -> Vec<(&'static str, String)> {
        let format = file.format.as_ref().or(self.song.suffix.as_ref());
        let rows = [
            ("Format", format.map(|format| format.to_uppercase())),
            ("Bitrate", file.kbps.map(|kbps| format!("{kbps} kbps"))),
            ("Sample rate", file.sample_rate.map(kilohertz)),
            (
                "Bit depth",
                file.bit_depth.map(|bits| format!("{bits}-bit")),
            ),
            ("Channels", file.channels.map(channels)),
            ("Size", file.size.map(file_size)),
            ("Location", file.path.clone()),
        ];
        filled(rows)
    }
}

impl Render for SongInfo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let list = |rows: Vec<(&'static str, String)>| {
            let rows = rows.into_iter().map(|(label, value)| {
                div()
                    .id(label)
                    .role(Role::Label)
                    .aria_value(format!("{label}: {value}"))
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_none()
                            .w(LABEL_WIDTH)
                            .text_color(muted)
                            .child(label),
                    )
                    .child(div().flex_1().min_w_0().child(value))
            });
            div().flex().flex_col().gap_1().children(rows)
        };
        let file = match &self.file {
            Some(Ok(file)) => list(self.details(file)),
            Some(Err(error)) => div()
                .text_color(muted)
                .child(text("file-error", error.clone())),
            None => div()
                .text_color(muted)
                .child(text("file-loading", "Loading file details…")),
        };
        let heading = div()
            .flex()
            .items_center()
            .gap_4()
            .child(cover(&self.covers, self.song.cover.as_deref(), COVER, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(heading(self.song.title.clone()).font_weight(FontWeight::SEMIBOLD))
                    .child(
                        div()
                            .text_color(muted)
                            .child(text("artist", self.song.artist.clone())),
                    ),
            );
        div()
            .flex()
            .flex_col()
            .gap_4()
            .text_sm()
            .child(heading)
            .child(list(self.about()))
            .child(div().h_px().bg(border))
            .child(file)
    }
}

fn filled<const N: usize>(
    rows: [(&'static str, Option<String>); N],
) -> Vec<(&'static str, String)> {
    rows.into_iter()
        .filter_map(|(label, value)| Some((label, value.filter(|value| !value.is_empty())?)))
        .collect()
}

fn kilohertz(hertz: u32) -> String {
    format!("{} kHz", f64::from(hertz) / 1000.)
}

fn channels(count: u32) -> String {
    match count {
        1 => "Mono".to_owned(),
        2 => "Stereo".to_owned(),
        count => count.to_string(),
    }
}
