use std::{ops::Range, sync::Arc};

use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme as _, button::Button, scroll::ScrollableElement as _},
    prelude::FluentBuilder as _,
    *,
};

use super::{
    albums::OpenAlbum,
    artists::{OpenArtist, artist_handler, artist_links},
    catalog::Catalog,
    covers::{Covers, cover},
    playback::{Playback, song_row},
};
use crate::{
    subsonic::Song,
    ui::{MARGIN, heading, message},
};

pub struct SongsPage {
    catalog: Entity<Catalog>,
    covers: Entity<Covers>,
    playback: Entity<Playback>,
    songs: Option<Vec<Arc<Song>>>,
    scroll: UniformListScrollHandle,
    _subscription: Subscription,
}

impl EventEmitter<OpenAlbum> for SongsPage {}
impl EventEmitter<OpenArtist> for SongsPage {}

impl SongsPage {
    pub fn new(
        catalog: Entity<Catalog>,
        covers: Entity<Covers>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.observe(&catalog, |this, catalog, cx| {
            this.songs = catalog.read(cx).songs();
            cx.notify();
        });
        Self {
            songs: catalog.read(cx).songs(),
            catalog,
            covers,
            playback,
            scroll: UniformListScrollHandle::new(),
            _subscription: subscription,
        }
    }

    pub fn view(&mut self, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let count = self.songs.as_ref().map_or(0, Vec::len);
        let unit = if count == 1 { "song" } else { "songs" };
        let view = div().flex().flex_col().size_full().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .pr(MARGIN)
                .child(heading("Songs"))
                .when(count > 0, |header| {
                    header.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_4()
                            .child(
                                div()
                                    .text_color(muted)
                                    .child(format!("{} {unit}", grouped(count))),
                            )
                            .child(
                                Button::new("shuffle-songs")
                                    .icon(IconName::Shuffle)
                                    .label("Shuffle")
                                    .on_click(cx.listener(|this, _, _, cx| this.shuffle(cx))),
                            ),
                    )
                }),
        );
        if self.songs.is_none() {
            return view.child(match self.catalog.read(cx).error() {
                Some(error) => {
                    message(error).child(Button::new("retry-songs").label("Try again").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.catalog.update(cx, |catalog, cx| catalog.sync(cx));
                        }),
                    ))
                }
                None => message("Loading songs…").text_color(muted),
            });
        }
        if count == 0 {
            return view.child(message("No songs on this server yet.").text_color(muted));
        }
        view.child(
            div()
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list("songs", count, cx.processor(Self::rows))
                        .size_full()
                        .track_scroll(&self.scroll),
                )
                .vertical_scrollbar(&self.scroll),
        )
    }

    fn rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let open_artist = artist_handler(cx);
        let songs = self.songs.as_deref().unwrap_or_default();
        range
            .filter_map(|index| Some((index, songs.get(index)?)))
            .map(|(index, song)| {
                let cover = cover(&self.covers, song.cover.as_deref(), px(32.), cx);
                let album = div()
                    .id("album-link")
                    .truncate()
                    .child(song.album.clone())
                    .when_some(song.album_id.clone(), |link, id| {
                        link.cursor_pointer()
                            .hover(|link| link.underline())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if let Some(album) = this.catalog.read(cx).album(&id) {
                                    cx.emit(OpenAlbum(album));
                                }
                            }))
                    });
                let detail = div()
                    .flex()
                    .min_w_0()
                    .gap_4()
                    .child(artist_links(&song.artist, &song.artists, &open_artist).flex_1())
                    .child(div().flex().flex_1().min_w_0().child(album));
                song_row(index, song, cover, Some(detail), &self.playback, cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.play(index, cx)))
            })
            .collect()
    }

    fn play(&self, index: usize, cx: &mut Context<Self>) {
        if let Some(songs) = &self.songs {
            self.playback.update(cx, |playback, cx| {
                playback.play_all(songs, Some(index), cx);
            });
        }
    }

    fn shuffle(&self, cx: &mut Context<Self>) {
        if let Some(songs) = &self.songs {
            self.playback
                .update(cx, |playback, cx| playback.shuffle_all(songs, cx));
        }
    }
}

fn grouped(count: usize) -> String {
    let digits = count.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}
