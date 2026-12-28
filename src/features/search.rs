use std::rc::Rc;

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, button::Button, menu::ContextMenuExt as _, scroll::ScrollableElement as _,
    },
    *,
};

use super::{
    albums::{GAP, album_card, columns},
    artists::{ArtistHandler, song_credits},
    catalog::{Catalog, Filter, SearchResults},
    covers::{Covers, cover},
    dragging::{Music, draggable},
    menus::{album_menu, song_menu},
    playback::{Playback, song_row},
};
use crate::{
    subsonic::{Album, Artist},
    ui::{MARGIN, SMALL_COVER, message, section},
};

const OVERDRAW: Pixels = px(200.);

pub enum SearchEvent {
    OpenAlbum(Album),
    OpenArtist(Artist),
}

#[derive(Clone, Copy)]
enum Row {
    Artists,
    Albums,
    SongsTitle,
    Song(usize),
}

pub struct SearchPage {
    catalog: Entity<Catalog>,
    covers: Entity<Covers>,
    playback: Entity<Playback>,
    query: String,
    filter: Filter,
    results: Option<SearchResults>,
    rows: Vec<Row>,
    list: ListState,
    width: Pixels,
    _subscription: Subscription,
}

impl EventEmitter<SearchEvent> for SearchPage {}

impl SearchPage {
    pub fn new(
        catalog: Entity<Catalog>,
        covers: Entity<Covers>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.observe(&catalog, |this, _, cx| {
            let position = this.list.logical_scroll_top();
            this.refresh(cx);
            this.list.scroll_to(position);
        });
        Self {
            catalog,
            covers,
            playback,
            query: String::new(),
            filter: Filter::default(),
            results: None,
            rows: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, OVERDRAW),
            width: Pixels::ZERO,
            _subscription: subscription,
        }
    }

    pub fn search(&mut self, query: String, cx: &mut Context<Self>) {
        if self.query != query {
            self.query = query;
            self.refresh(cx);
        }
    }

    pub fn filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.refresh(cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.results = self.catalog.read(cx).search(&self.query);
        self.rows.clear();
        if let Some(results) = &mut self.results {
            results.artists.retain(|artist| self.filter.artist(artist));
            results.albums.retain(|album| self.filter.album(album));
            results.songs.retain(|song| self.filter.song(song));
            if !results.artists.is_empty() {
                self.rows.push(Row::Artists);
            }
            if !results.albums.is_empty() {
                self.rows.push(Row::Albums);
            }
            if !results.songs.is_empty() {
                self.rows.push(Row::SongsTitle);
                self.rows.extend((0..results.songs.len()).map(Row::Song));
            }
        }
        self.list.reset(self.rows.len());
        cx.notify();
    }

    pub fn view(&mut self, width: Pixels, cx: &mut Context<Self>) -> Div {
        self.width = width;
        let muted = cx.theme().muted_foreground;
        let view = div().flex().flex_col().size_full();

        let Some(results) = &self.results else {
            return view.child(match self.catalog.read(cx).error() {
                Some(error) => {
                    message(error).child(Button::new("retry-sync").label("Try again").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.catalog.update(cx, |catalog, cx| catalog.sync(cx));
                        }),
                    ))
                }
                None => message("Getting your library ready for searching…").text_color(muted),
            });
        };
        if results.is_empty() && !self.filter.is_empty() {
            return view.child(self.filter.no_match(cx));
        }
        if results.is_empty() {
            let text = format!("Nothing found for “{}”.", self.query);
            return view.child(message(text).text_color(muted));
        }

        view.child(
            div()
                .flex_1()
                .min_h_0()
                .child(
                    list(
                        self.list.clone(),
                        cx.processor(|this, index, _, cx| this.row(index, cx)),
                    )
                    .size_full()
                    .pt_4()
                    .pb_6(),
                )
                .vertical_scrollbar(&self.list),
        )
    }

    fn row(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let (Some(results), Some(row)) = (&self.results, self.rows.get(index)) else {
            return div().into_any_element();
        };
        let open_artist: ArtistHandler = Rc::new(cx.listener(|_, artist: &Artist, _, cx| {
            cx.emit(SearchEvent::OpenArtist(artist.clone()));
        }));
        match *row {
            Row::Artists => {
                let artists = results.artists.iter().enumerate().map(|(index, artist)| {
                    let artist = artist.clone();
                    let dragged = Music::Artist(artist.clone());
                    let button = Button::new(("artist", index))
                        .icon(IconName::User)
                        .label(artist.name.clone())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(SearchEvent::OpenArtist(artist.clone()));
                        }));
                    let holder = div().id(("artist-holder", index)).child(button);
                    draggable(holder, dragged, &self.playback)
                });
                section("Artists")
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .px(MARGIN)
                            .pb_6()
                            .children(artists),
                    )
                    .into_any_element()
            }
            Row::Albums => {
                let (columns, cell) = columns(self.width);
                let albums = results.albums.iter().take(columns * 2).enumerate();
                let albums = albums.map(|(index, album)| {
                    let menu = album_menu(album.clone(), self.playback.clone());
                    let album = album.clone();
                    album_card(
                        index,
                        &album,
                        cell,
                        &self.covers,
                        &self.playback,
                        &open_artist,
                        cx,
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(SearchEvent::OpenAlbum(album.clone()))
                    }))
                    .context_menu(menu)
                });
                section("Albums")
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(GAP)
                            .px(MARGIN)
                            .pb_6()
                            .children(albums),
                    )
                    .into_any_element()
            }
            Row::SongsTitle => section("Songs").pb_3().into_any_element(),
            Row::Song(index) => {
                let song = &results.songs[index];
                let cover = cover(&self.covers, song.cover.as_deref(), SMALL_COVER, cx);
                let detail = song_credits(song, &open_artist);
                let row = song_row(index, song, cover, Some(detail), &self.playback, cx);
                draggable(row, Music::Song(song.clone()), &self.playback)
                    .on_click(cx.listener(move |this, _, _, cx| this.play(index, cx)))
                    .context_menu(song_menu(song.clone(), self.playback.clone(), None))
                    .into_any_element()
            }
        }
    }

    fn play(&self, index: usize, cx: &mut Context<Self>) {
        if let Some(results) = &self.results {
            self.playback.update(cx, |playback, cx| {
                playback.play_all(&results.songs, Some(index), cx);
            });
        }
    }
}
