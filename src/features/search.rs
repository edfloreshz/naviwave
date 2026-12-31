use std::{rc::Rc, sync::Arc};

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
    artwork::play_cover,
    catalog::{Catalog, Filter, SearchResults, best_named},
    covers::{Covers, cover},
    dragging::{Music, draggable},
    menus::{album_menu, playlist_menu, song_menu},
    playback::{Playback, song_row},
    playlists::playlist_icon,
    selection::{Selection, SongList},
};
use crate::{
    server::{Album, Artist, Playlist, Song},
    ui::{MARGIN, SMALL_COVER, count_so_far, message, section},
};

const OVERDRAW: Pixels = px(200.);
const PLAYLISTS: usize = 8;

pub enum SearchEvent {
    Album(Album),
    Artist(Artist),
    Playlist(String),
}

#[derive(Clone, Copy)]
enum Row {
    Artists,
    Playlists,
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
    playlists: Vec<Playlist>,
    rows: Vec<Row>,
    list: ListState,
    selection: Selection,
    width: Pixels,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<SearchEvent> for SearchPage {}

impl SearchPage {
    pub fn new(
        catalog: Entity<Catalog>,
        covers: Entity<Covers>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        let playlists = playback.read(cx).playlists().clone();
        let subscriptions = [
            cx.observe(&catalog, |this, _, cx| this.update(cx)),
            cx.observe(&playlists, |this, _, cx| this.update(cx)),
        ];
        Self {
            catalog,
            covers,
            playback,
            query: String::new(),
            filter: Filter::default(),
            results: None,
            playlists: Vec::new(),
            rows: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, OVERDRAW),
            selection: Selection::default(),
            width: Pixels::ZERO,
            _subscriptions: subscriptions,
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

    fn update(&mut self, cx: &mut Context<Self>) {
        let position = self.list.logical_scroll_top();
        self.refresh(cx);
        self.list.scroll_to(position);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.results = self.catalog.read(cx).search(&self.query);
        let playlists = self.playback.read(cx).playlists().read(cx).all();
        self.playlists = best_named(&self.query, playlists, |it| &it.name, PLAYLISTS + 1);
        let more = self.playlists.len() > PLAYLISTS;
        self.playlists.truncate(PLAYLISTS);
        self.playlists.retain(|it| self.filter.name(&it.name));
        self.rows.clear();
        if let Some(results) = &mut self.results {
            results.more = (results.more || more) && self.filter.is_empty();
            results.artists.retain(|artist| self.filter.artist(artist));
            results.albums.retain(|album| self.filter.album(album));
            results.songs.retain(|song| self.filter.song(song));
            if !results.artists.is_empty() {
                self.rows.push(Row::Artists);
            }
            if !self.playlists.is_empty() {
                self.rows.push(Row::Playlists);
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

    pub fn artwork(&self) -> Option<&String> {
        let results = self.results.as_ref()?;
        let mut albums = results.albums.iter();
        let mut songs = results.songs.iter();
        albums
            .find_map(|album| album.cover.as_ref())
            .or_else(|| songs.find_map(|song| song.cover.as_ref()))
    }

    pub fn details(&self) -> Option<SharedString> {
        let results = self.results.as_ref()?;
        let found = results.artists.len()
            + results.albums.len()
            + results.songs.len()
            + self.playlists.len();
        Some(count_so_far(found, results.more, "result").into())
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
        let nothing = results.is_empty() && self.playlists.is_empty();
        if nothing && !self.filter.is_empty() {
            return view.child(self.filter.no_match(cx));
        }
        if nothing {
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
            cx.emit(SearchEvent::Artist(artist.clone()));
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
                            cx.emit(SearchEvent::Artist(artist.clone()));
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
            Row::Playlists => {
                let playlists = self.playlists.iter().enumerate().map(|(index, playlist)| {
                    let id = playlist.id.clone();
                    let menu = playlist_menu(id.clone(), self.playback.clone());
                    let group = SharedString::from(format!("playlist-{index}"));
                    let icon = playlist_icon(&id, group.clone(), &self.playback, cx);
                    let button = Button::new(("playlist", index))
                        .accessibility_label(playlist.name.clone())
                        .child(icon)
                        .child(playlist.name.clone())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(SearchEvent::Playlist(id.clone()));
                        }));
                    let dragged = Music::Playlist(playlist.id.clone());
                    let holder = div().id(("playlist-holder", index));
                    draggable(holder, dragged, &self.playback)
                        .group(group)
                        .child(button)
                        .context_menu(move |popup, window, cx| menu(popup, window, cx))
                });
                section("Playlists")
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .px(MARGIN)
                            .pb_6()
                            .children(playlists),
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
                    .on_click(
                        cx.listener(move |_, _, _, cx| cx.emit(SearchEvent::Album(album.clone()))),
                    )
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
                let play = cx.listener(move |this, _, _, cx| this.play_row(index, cx));
                let cover = play_cover(cover, play);
                let detail = song_credits(song, &open_artist);
                let selected = self.is_selected(index, cx);
                let row = song_row(
                    index,
                    song,
                    cover,
                    Some(detail),
                    selected,
                    &self.playback,
                    cx,
                );
                draggable(row, Music::Songs(Self::picked(index, cx)), &self.playback)
                    .on_click(cx.listener(move |this, event, _, cx| this.click(index, event, cx)))
                    .context_menu(song_menu(index, cx.entity(), self.playback.clone(), None))
                    .into_any_element()
            }
        }
    }

    fn songs(&self) -> &[Arc<Song>] {
        self.results.as_ref().map_or(&[][..], |it| &it.songs)
    }

    fn play(&self, index: usize, cx: &mut Context<Self>) {
        if let Some(results) = &self.results {
            self.playback.update(cx, |playback, cx| {
                playback.play_all(&results.songs, Some(index), cx);
            });
        }
    }
}

impl SongList for SearchPage {
    fn selection(&self) -> &Selection {
        &self.selection
    }

    fn selection_mut(&mut self) -> &mut Selection {
        &mut self.selection
    }

    fn row_count(&self, _: &App) -> usize {
        self.songs().len()
    }

    fn row_song<'a>(&'a self, row: usize, _: &'a App) -> Option<(&'a Arc<Song>, usize)> {
        Some((self.songs().get(row)?, 0))
    }

    fn reveal(&self, row: usize) {
        let before = self.rows.len() - self.songs().len();
        self.list.scroll_to_reveal_item(before + row);
    }

    fn play_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.play(row, cx);
    }
}
