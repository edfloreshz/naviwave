use std::{collections::HashMap, path::PathBuf, sync::Arc};

use gpui_kit::{
    component::{
        ActiveTheme as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        menu::ContextMenuExt as _,
        scroll::ScrollableElement as _,
    },
    prelude::FluentBuilder as _,
    *,
};

use super::{
    OpenArtist, artist_handler,
    saved::{self, Details, Saved},
    song_credits,
};
use crate::{
    features::{
        albums::{GAP, OpenAlbum, SORTS, album_card, columns},
        artwork::{cover_button, play_cover},
        catalog::{ArtistAlbums, ArtistSummary, Catalog, Filter},
        covers::{Covers, cover, tile},
        dragging::{Music, draggable},
        favorites::star_button,
        menus::{album_menu, song_menu},
        playback::{Playback, song_row},
        selection::{Selection, SongList},
        sorting::{Order, OrderChanged, sort_button},
    },
    server::{Album, Artist, ArtistInfo, Backend, Favorite, Problem, Song},
    ui::{MARGIN, SMALL_COVER, count, label, message, section},
};

const OVERDRAW: Pixels = px(200.);
const TOP_SONGS: usize = 10;
const TOP_SONGS_AT_FIRST: usize = 5;
const SIMILAR_ARTISTS: usize = 12;
const BIOGRAPHY_WIDTH: Pixels = px(720.);

#[derive(Clone, Copy, PartialEq)]
enum Group {
    Own,
    AppearsOn,
}

#[derive(Clone, Copy)]
enum Row {
    SongsTitle,
    Song(usize),
    AlbumsTitle(Group),
    Albums(Group, usize),
    SimilarTitle,
    Similar(usize),
    Biography,
}

#[derive(Default, PartialEq)]
enum Progress {
    #[default]
    Waiting,
    Loading,
    Done,
}

#[derive(Default)]
struct Request<T> {
    value: Option<T>,
    progress: Progress,
}

impl<T: Default> Request<T> {
    fn is_loading(&self) -> bool {
        self.value.is_none() && self.progress == Progress::Loading
    }

    fn start(&mut self) -> bool {
        let waiting = self.progress == Progress::Waiting;
        if waiting {
            self.progress = Progress::Loading;
        }
        waiting
    }

    fn finish(&mut self, result: anyhow::Result<T>) {
        self.progress = match result {
            Err(error) if Problem::is_unreachable(&error) => Progress::Waiting,
            Err(_) => {
                self.value.get_or_insert_default();
                Progress::Done
            }
            Ok(value) => {
                self.value = Some(value);
                Progress::Done
            }
        };
    }
}

impl<T: Details + Default> Request<T> {
    fn saved(folder: Option<&PathBuf>, artist: &Artist) -> Self {
        let Some(saved) = folder.and_then(|folder| Saved::load(folder, artist)) else {
            return Self::default();
        };
        Self {
            progress: match saved.is_fresh() {
                true => Progress::Done,
                false => Progress::Waiting,
            },
            value: Some(saved.details),
        }
    }
}

pub struct ArtistPage {
    artist: Artist,
    backend: Backend,
    catalog: Entity<Catalog>,
    covers: Entity<Covers>,
    playback: Entity<Playback>,
    order: Order,
    filter: Filter,
    info: Request<ArtistInfo>,
    top: Request<Vec<Arc<Song>>>,
    listed: Request<Vec<Album>>,
    error: Option<SharedString>,
    all: Option<ArtistAlbums>,
    albums: ArtistAlbums,
    songs: Vec<Arc<Song>>,
    ranked: bool,
    more_songs: bool,
    expanded: bool,
    similar: Vec<ArtistSummary>,
    rows: Vec<Row>,
    list: ListState,
    selection: Selection,
    columns: usize,
    cell: Pixels,
    _subscription: Subscription,
}

impl EventEmitter<OpenAlbum> for ArtistPage {}
impl EventEmitter<OpenArtist> for ArtistPage {}
impl EventEmitter<OrderChanged> for ArtistPage {}

impl ArtistPage {
    pub fn new(
        artist: Artist,
        catalog: Entity<Catalog>,
        covers: Entity<Covers>,
        playback: Entity<Playback>,
        order: Order,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.observe(&catalog, |this, catalog, cx| {
            if !catalog.read(cx).is_offline() {
                this.load(cx);
            }
            this.choose(cx);
        });
        let folder = catalog.read(cx).folder();
        let mut this = Self {
            info: Request::saved(folder, &artist),
            top: Request::saved(folder, &artist),
            artist,
            backend: catalog.read(cx).backend().clone(),
            catalog,
            covers,
            playback,
            order,
            filter: Filter::default(),
            listed: Request::default(),
            error: None,
            all: None,
            albums: ArtistAlbums::default(),
            songs: Vec::new(),
            ranked: false,
            more_songs: false,
            expanded: false,
            similar: Vec::new(),
            rows: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, OVERDRAW),
            selection: Selection::default(),
            columns: 1,
            cell: Pixels::ZERO,
            _subscription: subscription,
        };
        this.load(cx);
        this.choose(cx);
        this
    }

    pub fn title(&self) -> &str {
        &self.artist.name
    }

    pub fn shows(&self, artist: &Artist) -> bool {
        self.artist.id == artist.id
    }

    pub fn artwork(&self, cx: &App) -> Option<String> {
        let picture = self.catalog.read(cx).picture(&self.artist);
        self.covers.read(cx).choose(picture, self.album_cover())
    }

    pub fn cover(&self, size: Pixels, cx: &mut App) -> Stateful<Div> {
        let picture = self.catalog.read(cx).picture(&self.artist).cloned();
        let portrait = self.covers.update(cx, |covers, cx| {
            covers.portrait(picture.as_ref(), self.album_cover(), cx)
        });
        let ids = portrait.into_iter().collect();
        cover_button(&self.covers, ids, size, size / 2., cx)
    }

    fn album_cover(&self) -> Option<&String> {
        let albums = self.all.as_ref()?;
        let mut albums = albums.own.iter().chain(&albums.appears_on);
        albums.find_map(|album| album.cover.as_ref())
    }

    pub fn details(&self) -> Option<SharedString> {
        self.all.as_ref()?;
        let albums = &self.albums;
        Some(match albums.own.len() {
            0 if !albums.appears_on.is_empty() => {
                format!("Appears on {}", count(albums.appears_on.len(), "album")).into()
            }
            own => count(own, "album").into(),
        })
    }

    pub fn actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let page = cx.entity();
        let sort = sort_button(SORTS, self.order, move |order, cx| {
            page.update(cx, |page, cx| page.set_order(order, cx));
        });
        let artist = Favorite::Artist(self.artist.clone());
        let star = star_button(artist, self.playback.read(cx).favorites(), cx);
        vec![sort, star.into_any_element()]
    }

    fn set_order(&mut self, order: Order, cx: &mut Context<Self>) {
        self.order = order;
        cx.emit(OrderChanged(order));
        self.choose(cx);
    }

    pub fn filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.choose(cx);
        self.list.scroll_to(ListOffset::default());
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.info.start() {
            let info = self.backend.artist_info(&self.artist);
            let finish = |this: &mut Self, info: anyhow::Result<_>, cx: &mut Context<Self>| {
                this.save(&info, cx);
                this.info.finish(info);
            };
            self.fetch(info, finish, cx);
        }
        if self.top.start() {
            let top = self.backend.top_songs(&self.artist, TOP_SONGS);
            let finish = |this: &mut Self, top: anyhow::Result<_>, cx: &mut Context<Self>| {
                this.save(&top, cx);
                this.top.finish(top);
            };
            self.fetch(top, finish, cx);
        }
        let known = self.catalog.read(cx).artist_albums(&self.artist).is_some();
        if !known && self.listed.start() {
            self.error = None;
            let albums = self.backend.artist_albums(&self.artist);
            let finish = |this: &mut Self, albums: anyhow::Result<_>, _: &mut Context<Self>| {
                this.error = albums.as_ref().err().map(|error| error.to_string().into());
                this.listed.finish(albums);
            };
            self.fetch(albums, finish, cx);
        }
    }

    fn fetch<T: 'static>(
        &self,
        request: impl Future<Output = anyhow::Result<T>> + 'static,
        finish: impl FnOnce(&mut Self, anyhow::Result<T>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                finish(this, result, cx);
                this.choose(cx);
            })
            .ok();
        })
        .detach();
    }

    fn save<T: Details + Clone + Send + 'static>(
        &self,
        details: &anyhow::Result<T>,
        cx: &mut Context<Self>,
    ) {
        let folder = self.catalog.read(cx).folder().cloned();
        let (Some(folder), Ok(details)) = (folder, details) else {
            return;
        };
        let (artist, details) = (self.artist.clone(), details.clone());
        cx.background_spawn(async move { saved::save(&folder, &artist, details) })
            .detach_and_log_err(cx);
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        let catalog = self.catalog.read(cx);
        self.all = catalog.artist_albums(&self.artist).or_else(|| {
            let own = self.listed.value.clone()?;
            Some(ArtistAlbums {
                own,
                appears_on: Vec::new(),
            })
        });

        let mut albums = self.all.clone().unwrap_or_default();
        for albums in [&mut albums.own, &mut albums.appears_on] {
            albums.retain(|album| self.filter.album(album));
            *albums = self.order.sort_albums(std::mem::take(albums));
        }
        self.albums = albums;

        let top = self.top.value.iter().flatten();
        self.songs = top
            .map(|song| catalog.song(&song.id).unwrap_or(song).clone())
            .collect();
        self.ranked = !self.songs.is_empty();
        if !self.ranked && !self.top.is_loading() {
            self.songs = catalog.most_played(&self.artist, TOP_SONGS);
        }
        self.songs.retain(|song| self.filter.song(song));
        self.more_songs = self.songs.len() > TOP_SONGS_AT_FIRST && self.filter.is_empty();
        if self.more_songs && !self.expanded {
            self.songs.truncate(TOP_SONGS_AT_FIRST);
        }

        let known = catalog.artists().into_iter().flatten();
        let mut known: HashMap<_, _> = known
            .map(|summary| (summary.artist.id.clone(), summary))
            .collect();
        let similar = self.info.value.iter().flat_map(|info| &info.similar);
        self.similar = similar
            .filter(|artist| self.filter.artist(artist))
            .filter_map(|artist| known.remove(&artist.id))
            .take(SIMILAR_ARTISTS)
            .collect();
        self.arrange();
        cx.notify();
    }

    fn arrange(&mut self) {
        let position = self.list.logical_scroll_top();
        self.rows.clear();
        if !self.songs.is_empty() {
            self.rows.push(Row::SongsTitle);
            self.rows.extend((0..self.songs.len()).map(Row::Song));
        }
        for group in [Group::Own, Group::AppearsOn] {
            let count = self.group(group).len();
            if count > 0 {
                self.rows.push(Row::AlbumsTitle(group));
                let starts = (0..count).step_by(self.columns);
                self.rows
                    .extend(starts.map(|start| Row::Albums(group, start)));
            }
        }
        if !self.similar.is_empty() {
            self.rows.push(Row::SimilarTitle);
            let starts = (0..self.similar.len()).step_by(self.columns);
            self.rows.extend(starts.map(Row::Similar));
        }
        if self.filter.is_empty() && self.biography().is_some() {
            self.rows.push(Row::Biography);
        }
        self.list.reset(self.rows.len());
        self.list.scroll_to(position);
    }

    fn group(&self, group: Group) -> &[Album] {
        match group {
            Group::Own => &self.albums.own,
            Group::AppearsOn => &self.albums.appears_on,
        }
    }

    fn biography(&self) -> Option<&String> {
        self.info.value.as_ref()?.biography.as_ref()
    }

    pub fn view(&mut self, width: Pixels, cx: &mut Context<Self>) -> Div {
        let (columns, cell) = columns(width);
        if (columns, cell) != (self.columns, self.cell) {
            (self.columns, self.cell) = (columns, cell);
            self.arrange();
        }
        let muted = cx.theme().muted_foreground;
        let view = div().flex().flex_col().size_full();
        if self.rows.is_empty() {
            let loading = self.listed.is_loading();
            return view.child(match self.error.clone().filter(|_| self.all.is_none()) {
                Some(error) => {
                    message(error).child(Button::new("retry-artist").label("Try again").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.listed = Request::default();
                            this.load(cx);
                            cx.notify();
                        }),
                    ))
                }
                None if self.all.is_none() && loading => {
                    message("Loading albums…").text_color(muted)
                }
                None if !self.filter.is_empty() => self.filter.no_match(cx),
                None => message("No albums by this artist.").text_color(muted),
            });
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
        let Some(row) = self.rows.get(index).copied() else {
            return div().into_any_element();
        };
        let title = |title| section(title).pb_3().when(index > 0, |title| title.pt_6());
        match row {
            Row::SongsTitle => {
                let name = match self.ranked {
                    true => "Top songs",
                    false => "Your most played",
                };
                let toggle = self.more_songs.then(|| {
                    let label = match self.expanded {
                        true => "Show less",
                        false => "Show more",
                    };
                    Button::new("more-songs")
                        .label(label)
                        .ghost()
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.expanded = !this.expanded;
                            this.choose(cx);
                        }))
                });
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pb_2()
                    .child(section(name))
                    .child(div().pr(MARGIN).children(toggle))
                    .into_any_element()
            }
            Row::Song(index) => self.song(index, cx),
            Row::AlbumsTitle(Group::Own) => title("Albums").into_any_element(),
            Row::AlbumsTitle(Group::AppearsOn) => title("Appears on").into_any_element(),
            Row::Albums(group, start) => self.album_cards(group, start, cx),
            Row::SimilarTitle => title("Similar artists").into_any_element(),
            Row::Similar(start) => self.similar_artists(start, cx),
            Row::Biography => title("About")
                .children(self.biography().map(|text| {
                    div()
                        .px(MARGIN)
                        .max_w(BIOGRAPHY_WIDTH + MARGIN * 2.)
                        .text_color(cx.theme().muted_foreground)
                        .child(label("biography", text.clone()))
                }))
                .into_any_element(),
        }
    }

    fn song(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(song) = self.songs.get(index) else {
            return div().into_any_element();
        };
        let open_artist = artist_handler(cx);
        let cover = cover(&self.covers, song.cover.as_deref(), SMALL_COVER, cx);
        let play = cx.listener(move |this, _, _, cx| this.play_row(index, cx));
        let cover = play_cover(cover, &song.title, play);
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
        let row = draggable(row, Music::Songs(Self::picked(index, cx)), &self.playback);
        Self::clickable(row, index, cx)
            .context_menu(song_menu(index, cx.entity(), self.playback.clone(), None))
            .into_any_element()
    }

    fn album_cards(&self, group: Group, start: usize, cx: &mut Context<Self>) -> AnyElement {
        let open_artist = artist_handler(cx);
        let before = match group {
            Group::Own => 0,
            Group::AppearsOn => self.albums.own.len(),
        };
        let albums = self.group(group).iter().enumerate();
        let albums = albums.skip(start).take(self.columns).map(|(index, album)| {
            let menu = album_menu(album.clone(), self.playback.clone());
            let opened = album.clone();
            album_card(
                before + index,
                album,
                self.cell,
                &self.covers,
                &self.playback,
                &open_artist,
                cx,
            )
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(OpenAlbum(opened.clone()))))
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

    fn similar_artists(&self, start: usize, cx: &mut Context<Self>) -> AnyElement {
        let artists = self.similar.iter().enumerate();
        let artists = artists
            .skip(start)
            .take(self.columns)
            .map(|(index, summary)| {
                let artist = &summary.artist;
                let picture = self.covers.update(cx, |covers, cx| {
                    let picture = summary.picture.as_ref();
                    let id = covers.portrait(picture, summary.cover.as_ref(), cx)?;
                    covers.get(&id, cx)
                });
                let picture = tile(picture, self.cell, Corners::all(self.cell / 2.), cx);
                let opened = artist.clone();
                draggable(
                    div().id(("similar", index)),
                    Music::Artist(artist.clone()),
                    &self.playback,
                )
                .role(Role::ListItem)
                .aria_label(artist.name.clone())
                .flex()
                .flex_col()
                .flex_none()
                .w(self.cell)
                .gap_2()
                .cursor_pointer()
                .hover(|card| card.opacity(0.85))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(OpenArtist(opened.clone()))))
                .child(picture)
                .child(
                    div()
                        .truncate()
                        .text_center()
                        .font_weight(FontWeight::MEDIUM)
                        .child(artist.name.clone()),
                )
            });
        div()
            .flex()
            .gap(GAP)
            .px(MARGIN)
            .pb_6()
            .children(artists)
            .into_any_element()
    }
}

impl SongList for ArtistPage {
    fn selection(&self) -> &Selection {
        &self.selection
    }

    fn selection_mut(&mut self) -> &mut Selection {
        &mut self.selection
    }

    fn row_count(&self, _: &App) -> usize {
        self.songs.len()
    }

    fn row_song<'a>(&'a self, row: usize, _: &'a App) -> Option<(&'a Arc<Song>, usize)> {
        Some((self.songs.get(row)?, 0))
    }

    fn reveal(&self, row: usize) {
        self.list.scroll_to_reveal_item(row + 1);
    }

    fn play_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.playback.update(cx, |playback, cx| {
            playback.play_all(&self.songs, Some(row), cx);
        });
    }
}
