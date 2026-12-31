use std::sync::Arc;

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, button::Button, menu::ContextMenuExt as _,
        scroll::ScrollableElement as _,
    },
    *,
};

use super::Favourites;
use crate::{
    features::{
        albums::{GAP, OpenAlbum, album_card, columns},
        artists::{OpenArtist, artist_handler, song_credits},
        artwork::play_cover,
        catalog::{Filter, normalize},
        covers::{Covers, cover},
        dragging::{Music, draggable},
        menus::{album_menu, song_menu},
        playback::{Playback, song_row},
        selection::{Selection, SongList},
        sorting::{Order, OrderChanged, SortBy, SortOption, sort_button},
    },
    subsonic::{Song, Starred},
    ui::{MARGIN, SMALL_COVER, count, message, section},
};

const OVERDRAW: Pixels = px(200.);
const SORTS: &[SortOption] = &[
    (SortBy::Original, "Date starred"),
    (SortBy::Title, "Name"),
    (SortBy::Artist, "Artist"),
    (SortBy::Year, "Year"),
    (SortBy::Added, "Date added"),
    (SortBy::Plays, "Play count"),
];

#[derive(Clone, Copy)]
enum Row {
    Artists,
    AlbumsTitle,
    Albums(usize),
    SongsTitle,
    Song(usize),
}

pub struct FavouritesPage {
    favourites: Entity<Favourites>,
    covers: Entity<Covers>,
    playback: Entity<Playback>,
    order: Order,
    filter: Filter,
    all: Option<Starred>,
    starred: Option<Starred>,
    rows: Vec<Row>,
    list: ListState,
    selection: Selection,
    columns: usize,
    cell: Pixels,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<OpenAlbum> for FavouritesPage {}
impl EventEmitter<OpenArtist> for FavouritesPage {}
impl EventEmitter<OrderChanged> for FavouritesPage {}

impl FavouritesPage {
    pub fn new(
        favourites: Entity<Favourites>,
        covers: Entity<Covers>,
        playback: Entity<Playback>,
        order: Order,
        cx: &mut Context<Self>,
    ) -> Self {
        let catalog = playback.read(cx).catalog().clone();
        let subscriptions = [
            cx.observe(&favourites, |this, favourites, cx| {
                let starred = favourites.read(cx).starred();
                if this.all.as_ref() != starred {
                    this.all = starred.cloned();
                    this.choose(cx);
                }
                cx.notify();
            }),
            cx.observe(&catalog, |this, _, cx| {
                this.choose(cx);
                cx.notify();
            }),
        ];
        let mut this = Self {
            order,
            filter: Filter::default(),
            all: favourites.read(cx).starred().cloned(),
            starred: None,
            favourites,
            covers,
            playback,
            rows: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, OVERDRAW),
            selection: Selection::default(),
            columns: 1,
            cell: Pixels::ZERO,
            _subscriptions: subscriptions,
        };
        this.choose(cx);
        this
    }

    pub fn filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.choose(cx);
        self.list.scroll_to(ListOffset::default());
        cx.notify();
    }

    pub fn artwork(&self) -> Option<&String> {
        let starred = self.starred.as_ref()?;
        let mut albums = starred.albums.iter();
        let mut songs = starred.songs.iter();
        albums
            .find_map(|album| album.cover.as_ref())
            .or_else(|| songs.find_map(|song| song.cover.as_ref()))
    }

    pub fn details(&self) -> Option<SharedString> {
        let starred = self.starred.as_ref()?;
        let items = starred.artists.len() + starred.albums.len() + starred.songs.len();
        Some(count(items, "item").into())
    }

    pub fn actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let starred = self.starred.as_ref();
        let shuffle = Button::new("shuffle-favourites")
            .icon(IconName::Shuffle)
            .label("Shuffle songs")
            .disabled(starred.is_none_or(|starred| starred.songs.is_empty()))
            .on_click(cx.listener(|this, _, _, cx| this.shuffle(cx)));
        let page = cx.entity();
        let sort = sort_button(SORTS, self.order, move |order, cx| {
            page.update(cx, |page, cx| page.set_order(order, cx));
        });
        vec![sort, shuffle.into_any_element()]
    }

    fn set_order(&mut self, order: Order, cx: &mut Context<Self>) {
        self.order = order;
        self.choose(cx);
        self.list.scroll_to(ListOffset::default());
        cx.emit(OrderChanged(order));
        cx.notify();
    }

    fn choose(&mut self, cx: &App) {
        self.starred = self.all.clone();
        if let Some(starred) = &mut self.starred {
            starred.artists.retain(|artist| self.filter.artist(artist));
            starred.albums.retain(|album| self.filter.album(album));
            starred.songs.retain(|song| self.filter.song(song));
            let catalog = self.playback.read(cx).catalog().read(cx);
            for album in &mut starred.albums {
                if let Some(known) = catalog.album(&album.id) {
                    *album = known;
                }
            }
            for song in &mut starred.songs {
                if let Some(known) = catalog.song(&song.id) {
                    *song = known.clone();
                }
            }
            starred.albums = self.order.sort_albums(std::mem::take(&mut starred.albums));
            let songs = std::mem::take(&mut starred.songs);
            starred.songs = self.order.sort_songs(songs, |song| song);
            if matches!(self.order.by, SortBy::Title | SortBy::Artist) {
                starred
                    .artists
                    .sort_by_cached_key(|artist| normalize(&artist.name));
                if self.order.descending {
                    starred.artists.reverse();
                }
            }
        }
        self.arrange();
    }

    fn arrange(&mut self) {
        let position = self.list.logical_scroll_top();
        self.rows.clear();
        if let Some(starred) = &self.starred {
            if !starred.artists.is_empty() {
                self.rows.push(Row::Artists);
            }
            if !starred.albums.is_empty() {
                self.rows.push(Row::AlbumsTitle);
                let starts = (0..starred.albums.len()).step_by(self.columns);
                self.rows.extend(starts.map(Row::Albums));
            }
            if !starred.songs.is_empty() {
                self.rows.push(Row::SongsTitle);
                self.rows.extend((0..starred.songs.len()).map(Row::Song));
            }
        }
        self.list.reset(self.rows.len());
        self.list.scroll_to(position);
    }

    pub fn view(&mut self, width: Pixels, cx: &mut Context<Self>) -> Div {
        let (columns, cell) = columns(width);
        if (columns, cell) != (self.columns, self.cell) {
            (self.columns, self.cell) = (columns, cell);
            self.arrange();
        }
        let muted = cx.theme().muted_foreground;
        let view = div().flex().flex_col().size_full();
        if self.starred.is_none() {
            return view.child(match self.favourites.read(cx).error() {
                Some(error) => message(error).child(
                    Button::new("retry-favourites")
                        .label("Try again")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.favourites.update(cx, |it, cx| it.refresh(cx));
                        })),
                ),
                None => message("Loading favourites…").text_color(muted),
            });
        }
        if self.rows.is_empty() && !self.filter.is_empty() {
            return view.child(self.filter.no_match(cx));
        }
        if self.rows.is_empty() {
            let text = "Songs, albums and artists you star will show up here.";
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
        let (Some(starred), Some(row)) = (&self.starred, self.rows.get(index)) else {
            return div().into_any_element();
        };
        let open_artist = artist_handler(cx);
        match *row {
            Row::Artists => {
                let artists = starred.artists.iter().enumerate().map(|(index, artist)| {
                    let artist = artist.clone();
                    let dragged = Music::Artist(artist.clone());
                    let button = Button::new(("artist", index))
                        .icon(IconName::User)
                        .label(artist.name.clone())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(OpenArtist(artist.clone()));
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
            Row::AlbumsTitle => section("Albums").pb_3().into_any_element(),
            Row::Albums(start) => {
                let albums = starred.albums.iter().enumerate();
                let albums = albums.skip(start).take(self.columns).map(|(index, album)| {
                    let menu = album_menu(album.clone(), self.playback.clone());
                    let album = album.clone();
                    album_card(
                        index,
                        &album,
                        self.cell,
                        &self.covers,
                        &self.playback,
                        &open_artist,
                        cx,
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(OpenAlbum(album.clone()));
                    }))
                    .context_menu(menu)
                });
                div()
                    .flex()
                    .gap(GAP)
                    .px(MARGIN)
                    .pb_6()
                    .children(albums)
                    .into_any_element()
            }
            Row::SongsTitle => section("Songs").pb_3().into_any_element(),
            Row::Song(index) => {
                let song = &starred.songs[index];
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
        self.starred.as_ref().map_or(&[][..], |it| &it.songs)
    }

    fn play(&self, index: usize, cx: &mut Context<Self>) {
        if let Some(starred) = &self.starred {
            self.playback.update(cx, |playback, cx| {
                playback.play_all(&starred.songs, Some(index), cx);
            });
        }
    }

    fn shuffle(&self, cx: &mut Context<Self>) {
        if let Some(starred) = &self.starred {
            self.playback.update(cx, |playback, cx| {
                playback.shuffle_all(&starred.songs, cx);
            });
        }
    }
}

impl SongList for FavouritesPage {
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
