use std::time::Duration;

use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme as _, button::Button, scroll::ScrollableElement as _},
    prelude::FluentBuilder as _,
    *,
};

use crate::{
    browse::{GAP, MARGIN, columns, heading, message},
    library::Library,
    pages::Page,
    subsonic::{AlbumSource, SearchResults},
};

const TYPING_PAUSE: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct SearchPage {
    query: String,
    version: usize,
    results: Option<(String, SearchResults)>,
    error: Option<SharedString>,
    scroll: ScrollHandle,
}

impl Library {
    pub fn search_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().trim().to_owned();
        cx.notify();
        if query.is_empty() {
            if self.pages.search().is_some() {
                self.pages.keep(0);
            }
            return;
        }
        if self.pages.search().is_some() {
            self.pages.keep(1);
        } else {
            self.pages.keep(0);
            self.pages.push(Page::Search(SearchPage::default()));
        }
        self.run_search(query, TYPING_PAUSE, cx);
    }

    fn run_search(&mut self, query: String, delay: Duration, cx: &mut Context<Self>) {
        let Some((id, page)) = self.pages.search() else {
            return;
        };
        if page.query == query && page.error.is_none() {
            return;
        }
        page.query = query.clone();
        page.error = None;
        page.version += 1;
        let version = page.version;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let results = this.update(cx, |this, _| {
                this.search_page(id, version)
                    .is_some()
                    .then(|| this.subsonic.search(&query))
            })?;
            let Some(results) = results else {
                return Ok(());
            };
            let results = results.await;
            this.update(cx, |this, cx| {
                let Some(page) = this.search_page(id, version) else {
                    return;
                };
                match results {
                    Ok(results) => {
                        page.results = Some((query, results));
                        page.scroll.set_offset(Point::default());
                    }
                    Err(error) => page.error = Some(error.to_string().into()),
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
        cx.notify();
    }

    fn search_page(&mut self, id: u64, version: usize) -> Option<&mut SearchPage> {
        self.pages
            .search()
            .filter(|(page_id, page)| *page_id == id && page.version == version)
            .map(|(_, page)| page)
    }

    pub fn search_results(&mut self, width: Pixels, cx: &mut Context<Self>) -> Div {
        let Some((id, page)) = self.pages.search() else {
            return div();
        };
        let error = page.error.clone();
        let results = page.results.clone();
        let scroll = page.scroll.clone();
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
                        let query = this.pages.search().map(|(_, page)| page.query.clone());
                        this.run_search(query.unwrap_or_default(), Duration::ZERO, cx);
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
            .map(|(index, album)| self.album_card(index, album, cell, cx))
            .collect();
        let rows: Vec<_> = songs
            .iter()
            .enumerate()
            .map(|(index, song)| {
                let cover = self.cover(song.cover.as_deref(), px(32.), cx);
                let detail = format!("{} — {}", song.artist, song.album);
                let songs = songs.clone();
                self.song_row(index, song, cover, Some(detail), cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.play_all(&songs, index, cx)))
            })
            .collect();

        view.child(
            div()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .id(("search-results", id))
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
                                                            move |this, _, _, cx| {
                                                                this.open_albums(
                                                                    AlbumSource::Artist(
                                                                        artist.clone(),
                                                                    ),
                                                                    cx,
                                                                );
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
