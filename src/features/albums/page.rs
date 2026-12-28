use std::{ops::Range, sync::Arc, time::Duration};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        scroll::ScrollableElement as _,
    },
    prelude::FluentBuilder as _,
    *,
};

use crate::{
    features::{
        artists::{OpenArtist, artist_handler, artist_links},
        catalog::Catalog,
        covers::{Covers, cover},
        favourites::star_button,
        playback::{Playback, song_row},
        playlists::add_button,
    },
    subsonic::{Album, Favourite, Song, Subsonic},
    ui::{MARGIN, clock, message},
};

pub struct AlbumPage {
    subsonic: Subsonic,
    catalog: Entity<Catalog>,
    covers: Entity<Covers>,
    playback: Entity<Playback>,
    album: Album,
    songs: Option<Vec<Arc<Song>>>,
    error: Option<SharedString>,
    scroll: UniformListScrollHandle,
}

impl EventEmitter<OpenArtist> for AlbumPage {}

impl AlbumPage {
    pub fn new(
        album: Album,
        subsonic: Subsonic,
        catalog: Entity<Catalog>,
        covers: Entity<Covers>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            subsonic,
            catalog,
            covers,
            playback,
            album,
            songs: None,
            error: None,
            scroll: UniformListScrollHandle::new(),
        };
        this.load(cx);
        this
    }

    pub fn title(&self) -> &str {
        &self.album.name
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        cx.notify();
        self.songs = self.catalog.read(cx).album_songs(&self.album.id);
        if self.songs.is_some() {
            return;
        }
        let songs = self.subsonic.songs(&self.album.id);
        cx.spawn(async move |this, cx| {
            let songs = songs.await;
            this.update(cx, |this, cx| {
                match songs {
                    Ok(songs) => this.songs = Some(songs),
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn play(&self, start: Option<usize>, cx: &mut Context<Self>) {
        let songs = self.songs();
        self.playback
            .update(cx, |playback, cx| playback.play_all(&songs, start, cx));
    }

    pub fn view(&mut self, cx: &mut Context<Self>) -> Div {
        let album = self.album.clone();
        let scroll = self.scroll.clone();
        let error = self.error.clone();
        let songs = self.songs.as_deref().unwrap_or_default();
        let count = songs.len();
        let length: Duration = songs.iter().map(|song| song.duration).sum();
        let loading = self.songs.is_none();
        let mut details: Vec<String> = album.year.iter().map(i32::to_string).collect();
        if !loading {
            let unit = if count == 1 { "song" } else { "songs" };
            details.push(format!("{count} {unit}"));
            details.push(clock(length));
        }
        let muted = cx.theme().muted_foreground;
        let open_artist = artist_handler(cx);
        let star = star_button(
            Favourite::Album(album.clone()),
            self.playback.read(cx).favourites(),
            cx,
        );

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_6()
                    .px(MARGIN)
                    .py_4()
                    .child(cover(&self.covers, album.cover.as_deref(), px(180.), cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .text_2xl()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .line_clamp(2)
                                    .child(album.name),
                            )
                            .child(artist_links(&album.artist, &album.artists, &open_artist))
                            .child(div().text_color(muted).child(details.join(" · ")))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .mt_3()
                                    .child(
                                        Button::new("play-album")
                                            .icon(IconName::Play)
                                            .label("Play")
                                            .primary()
                                            .disabled(count == 0)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.play(None, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("shuffle-album")
                                            .icon(IconName::Shuffle)
                                            .label("Shuffle")
                                            .disabled(count == 0)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let songs = this.songs();
                                                this.playback.update(cx, |playback, cx| {
                                                    playback.shuffle_all(&songs, cx)
                                                });
                                            })),
                                    )
                                    .child(
                                        Button::new("queue-album")
                                            .icon(IconName::ListPlus)
                                            .label("Add to queue")
                                            .disabled(count == 0)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let songs = this.songs();
                                                this.playback.update(cx, |playback, cx| {
                                                    playback.enqueue(&songs, cx)
                                                });
                                            })),
                                    )
                                    .child(add_button(
                                        Button::new("add-album-to-playlist")
                                            .ghost()
                                            .disabled(count == 0),
                                        songs.to_vec(),
                                        self.playback.read(cx).playlists(),
                                    ))
                                    .child(star),
                            ),
                    ),
            )
            .when(loading && error.is_none(), |page| {
                page.child(message("Loading songs…").text_color(muted))
            })
            .when_some(error, |page, error| {
                page.child(
                    message(error).child(
                        Button::new("retry-songs")
                            .label("Try again")
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
                    ),
                )
            })
            .when(!loading, |page| {
                page.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(
                            uniform_list(
                                "songs",
                                count,
                                cx.processor(move |this, range, _, cx| this.rows(range, cx)),
                            )
                            .size_full()
                            .track_scroll(&scroll),
                        )
                        .vertical_scrollbar(&scroll),
                )
            })
    }

    fn songs(&self) -> Vec<Arc<Song>> {
        self.songs.clone().unwrap_or_default()
    }

    fn rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let songs = self.songs();
        let discs = songs.last().is_some_and(|song| song.disc > 1);
        let muted = cx.theme().muted_foreground;
        let open_artist = artist_handler(cx);
        range
            .filter_map(|index| Some((index, songs.get(index)?)))
            .map(|(index, song)| {
                let number = match song.track {
                    Some(track) if discs => format!("{}-{track}", song.disc),
                    Some(track) => track.to_string(),
                    None => String::new(),
                };
                let number = div()
                    .w(px(36.))
                    .flex_none()
                    .text_right()
                    .text_color(muted)
                    .child(number);
                let detail = (song.artist != self.album.artist)
                    .then(|| artist_links(&song.artist, &song.artists, &open_artist));
                song_row(index, song, number, detail, &self.playback, cx).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.play(Some(index), cx);
                    },
                ))
            })
            .collect()
    }
}
