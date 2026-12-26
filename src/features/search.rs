use std::time::Duration;

use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme as _, button::Button, scroll::ScrollableElement as _},
    prelude::FluentBuilder as _,
    *,
};

use super::{
    albums::{GAP, album_card, columns},
    covers::{Covers, cover},
    playback::{Playback, song_row},
};
use crate::{
    subsonic::{Album, Artist, SearchResults, Subsonic},
    ui::{MARGIN, heading, message},
};

const TYPING_PAUSE: Duration = Duration::from_millis(250);

pub enum SearchEvent {
    OpenAlbum(Album),
    OpenArtist(Artist),
}

pub struct SearchPage {
    subsonic: Subsonic,
    covers: Entity<Covers>,
    playback: Entity<Playback>,
    query: String,
    version: usize,
    results: Option<(String, SearchResults)>,
    error: Option<SharedString>,
    scroll: ScrollHandle,
}

impl EventEmitter<SearchEvent> for SearchPage {}

impl SearchPage {
    pub fn new(subsonic: Subsonic, covers: Entity<Covers>, playback: Entity<Playback>) -> Self {
        Self {
            subsonic,
            covers,
            playback,
            query: String::new(),
            version: 0,
            results: None,
            error: None,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn search(&mut self, query: String, cx: &mut Context<Self>) {
        if self.query != query || self.error.is_some() {
            self.run(query, TYPING_PAUSE, cx);
        }
    }

    fn run(&mut self, query: String, delay: Duration, cx: &mut Context<Self>) {
        self.query = query.clone();
        self.error = None;
        self.version += 1;
        let version = self.version;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let Ok(Some(results)) = this.update(cx, |this, _| {
                (this.version == version).then(|| this.subsonic.search(&query))
            }) else {
                return;
            };
            let results = results.await;
            this.update(cx, |this, cx| {
                if this.version != version {
                    return;
                }
                match results {
                    Ok(results) => {
                        this.results = Some((query, results));
                        this.scroll.set_offset(Point::default());
                    }
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub fn view(&mut self, width: Pixels, cx: &mut Context<Self>) -> Div {
        let error = self.error.clone();
        let results = self.results.clone();
        let scroll = self.scroll.clone();
        let muted = cx.theme().muted_foreground;
        let view = div()
            .flex()
            .flex_col()
            .size_full()
            .child(heading("Search results"));

        if let Some(error) = error {
            return view.child(
                message(error).child(Button::new("retry-search").label("Try again").on_click(
                    cx.listener(|this, _, _, cx| {
                        this.run(this.query.clone(), Duration::ZERO, cx);
                    }),
                )),
            );
        }
        let Some((query, results)) = results else {
            return view.child(message("Searching…").text_color(muted));
        };
        if results.is_empty() {
            return view.child(message(format!("Nothing found for “{query}”.")).text_color(muted));
        }

        let (columns, cell) = columns(width);
        let songs = results.songs;
        let albums: Vec<_> = results
            .albums
            .into_iter()
            .take(columns * 2)
            .enumerate()
            .map(|(index, album)| {
                album_card(index, &album, cell, &self.covers, cx).on_click(
                    cx.listener(move |_, _, _, cx| cx.emit(SearchEvent::OpenAlbum(album.clone()))),
                )
            })
            .collect();
        let rows: Vec<_> = songs
            .iter()
            .enumerate()
            .map(|(index, song)| {
                let cover = cover(&self.covers, song.cover.as_deref(), px(32.), cx);
                let detail = format!("{} — {}", song.artist, song.album);
                let songs = songs.clone();
                song_row(index, song, cover, Some(detail), &self.playback, cx).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.playback
                            .update(cx, |playback, cx| playback.play_all(&songs, index, cx));
                    }),
                )
            })
            .collect();

        view.child(
            div()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .id("search-results")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_6()
                                .pb_6()
                                .when(!results.artists.is_empty(), |page| {
                                    page.child(section("Artists").child(
                                        div().flex().flex_wrap().gap_2().px(MARGIN).children(
                                            results.artists.into_iter().enumerate().map(
                                                |(index, artist)| {
                                                    Button::new(("artist", index))
                                                        .icon(IconName::User)
                                                        .label(artist.name.clone())
                                                        .on_click(cx.listener(
                                                            move |_, _, _, cx| {
                                                                cx.emit(SearchEvent::OpenArtist(
                                                                    artist.clone(),
                                                                ));
                                                            },
                                                        ))
                                                },
                                            ),
                                        ),
                                    ))
                                })
                                .when(!albums.is_empty(), |page| {
                                    page.child(
                                        section("Albums").child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .gap(GAP)
                                                .px(MARGIN)
                                                .children(albums),
                                        ),
                                    )
                                })
                                .when(!rows.is_empty(), |page| {
                                    page.child(section("Songs").child(div().children(rows)))
                                }),
                        ),
                )
                .vertical_scrollbar(&scroll),
        )
    }
}

fn section(title: &'static str) -> Div {
    div().flex().flex_col().gap_3().child(
        div()
            .px(MARGIN)
            .font_weight(FontWeight::SEMIBOLD)
            .child(title),
    )
}
