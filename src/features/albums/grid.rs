use std::{
    hash::{DefaultHasher, Hash as _, Hasher as _},
    ops::Range,
};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _, button::Button,
        menu::ContextMenuExt as _, scroll::ScrollableElement as _,
    },
    prelude::FluentBuilder as _,
    *,
};

use super::{GAP, album_card, columns};
use crate::{
    features::{
        artists::{OpenArtist, artist_handler},
        catalog::{Catalog, Filter, PlaysChanged, StartsChanged},
        covers::Covers,
        dragging::Music,
        menus::album_menu,
        playback::Playback,
        sorting::{Order, OrderChanged, SortBy, SortOption, sort_button},
    },
    server::{ALBUM_PAGE, Album, AlbumOrder, AlbumSource, Backend},
    ui::{MARGIN, count_so_far, message},
};

const CAPTION: Pixels = px(64.);
pub const SORTS: &[SortOption] = &[
    (SortBy::Title, "Name"),
    (SortBy::Artist, "Artist"),
    (SortBy::Year, "Year"),
    (SortBy::Added, "Date added"),
    (SortBy::Plays, "Play count"),
    (SortBy::Rating, "Rating"),
];

pub struct OpenAlbum(pub Album);

#[derive(PartialEq)]
enum State {
    Empty,
    Outdated,
    Loaded,
    Cached,
}

pub struct AlbumGrid {
    backend: Backend,
    catalog: Entity<Catalog>,
    covers: Entity<Covers>,
    playback: Entity<Playback>,
    source: AlbumSource,
    order: Order,
    seed: u64,
    albums: Vec<Album>,
    filter: Filter,
    shown: Vec<Album>,
    state: State,
    complete: bool,
    loading: bool,
    request: usize,
    error: Option<SharedString>,
    columns: usize,
    cell: Pixels,
    scroll: UniformListScrollHandle,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<OpenAlbum> for AlbumGrid {}
impl EventEmitter<OpenArtist> for AlbumGrid {}
impl EventEmitter<OrderChanged> for AlbumGrid {}

impl AlbumGrid {
    pub fn new(
        source: AlbumSource,
        backend: Backend,
        catalog: Entity<Catalog>,
        covers: Entity<Covers>,
        playback: Entity<Playback>,
        order: Order,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = [
            cx.observe(&catalog, |this, _, cx| {
                this.recall(cx);
                if this.error.is_some() && !this.catalog.read(cx).is_offline() {
                    this.load(cx);
                }
                cx.notify();
            }),
            cx.subscribe(&catalog, |this, _, _: &PlaysChanged, cx| this.refresh(cx)),
            cx.subscribe(&catalog, |this, _, _: &StartsChanged, cx| {
                this.arrange(cx);
                cx.notify();
            }),
        ];
        let mut this = Self {
            backend,
            catalog,
            covers,
            playback,
            source,
            order,
            seed: fastrand::u64(..),
            albums: Vec::new(),
            filter: Filter::default(),
            shown: Vec::new(),
            state: State::Empty,
            complete: false,
            loading: false,
            request: 0,
            error: None,
            columns: 1,
            cell: Pixels::ZERO,
            scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        this.recall(cx);
        this.load(cx);
        this
    }

    pub fn title(&self) -> String {
        self.source.title()
    }

    fn recall(&mut self, cx: &mut Context<Self>) {
        let catalog = self.catalog.read(cx);
        if let Some(albums) = catalog.albums(&self.source) {
            self.albums = albums;
            self.state = State::Cached;
            self.complete = true;
            self.loading = false;
            self.error = None;
        } else if self.state == State::Empty
            && let Some(albums) = catalog.last_plays(&self.source)
        {
            self.albums = albums;
            self.state = State::Outdated;
        }
        self.arrange(cx);
    }

    pub fn filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.arrange(cx);
        self.load_rest(cx);
        cx.notify();
    }

    fn arrange(&mut self, cx: &App) {
        let mut shown = match self.source {
            AlbumSource::Library(AlbumOrder::Played) => {
                self.catalog.read(cx).with_started(&self.albums)
            }
            _ => self.albums.clone(),
        };
        shown.retain(|album| self.filter.album(album));
        if self.is_random() {
            shown.sort_by_cached_key(|album| {
                let mut hasher = DefaultHasher::new();
                (self.seed, &album.id).hash(&mut hasher);
                hasher.finish()
            });
        }
        if !self.is_ranked() {
            if self.order.by != SortBy::Title {
                shown = self.order.sort_albums(shown);
            } else if self.order.descending {
                shown.reverse();
            }
        }
        self.shown = shown;
    }

    fn is_random(&self) -> bool {
        matches!(self.source, AlbumSource::Library(AlbumOrder::Random))
    }

    fn reshuffle(&mut self, cx: &mut Context<Self>) {
        self.seed = fastrand::u64(..);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.arrange(cx);
        cx.notify();
    }

    fn is_ranked(&self) -> bool {
        matches!(
            self.source,
            AlbumSource::Library(
                AlbumOrder::Added
                    | AlbumOrder::Played
                    | AlbumOrder::MostPlayed
                    | AlbumOrder::Random
            )
        )
    }

    fn set_order(&mut self, order: Order, cx: &mut Context<Self>) {
        self.order = order;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.arrange(cx);
        cx.emit(OrderChanged(order));
        cx.notify();
    }

    fn load_rest(&mut self, cx: &mut Context<Self>) {
        if !self.filter.is_empty() && self.error.is_none() {
            self.load(cx);
        }
    }

    pub fn artwork(&self) -> Option<&String> {
        self.shown.iter().find_map(|album| album.cover.as_ref())
    }

    pub fn details(&self) -> Option<SharedString> {
        if self.state == State::Empty {
            return None;
        }
        let more = !self.complete && self.albums.len() >= ALBUM_PAGE;
        Some(count_so_far(self.shown.len(), more, "album").into())
    }

    pub fn actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.is_random() {
            let shuffle = Button::new("reshuffle-albums")
                .icon(IconName::Dices)
                .label("Mix again")
                .disabled(self.albums.is_empty())
                .on_click(cx.listener(|this, _, _, cx| this.reshuffle(cx)));
            return vec![shuffle.into_any_element()];
        }
        if self.is_ranked() {
            return Vec::new();
        }
        let page = cx.entity();
        let mut actions = vec![sort_button(SORTS, self.order, move |order, cx| {
            page.update(cx, |page, cx| page.set_order(order, cx));
        })];
        let music = match &self.source {
            AlbumSource::Library(_) => None,
            AlbumSource::Genre(genre) => Some(Music::Genre(genre.clone())),
            AlbumSource::Period(period) => Some(Music::Period(*period)),
        };
        if let Some(music) = music {
            let shuffle = Button::new("shuffle-albums")
                .icon(IconName::Shuffle)
                .label("Shuffle")
                .disabled(self.albums.is_empty())
                .on_click(cx.listener(move |this, _, _, cx| {
                    let playlists = this.playback.read(cx).playlists().clone();
                    let songs = music.songs(&this.catalog, &playlists, cx);
                    this.playback
                        .update(cx, |playback, cx| playback.shuffle_all(&songs, cx));
                }));
            actions.push(shuffle.into_any_element());
        }
        actions
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let ranked = matches!(
            self.source,
            AlbumSource::Library(AlbumOrder::Played | AlbumOrder::MostPlayed)
        );
        if !ranked || self.albums.len() > ALBUM_PAGE {
            return;
        }
        if self.state == State::Loaded {
            self.state = State::Outdated;
        }
        self.request += 1;
        self.complete = false;
        self.loading = false;
        self.load(cx);
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading || self.complete {
            return;
        }
        self.loading = true;
        self.error = None;
        let offset = match self.state {
            State::Loaded => self.albums.len(),
            _ => 0,
        };
        let request = self.request;
        let albums = self.backend.albums(&self.source, offset);
        cx.spawn(async move |this, cx| {
            let albums = albums.await;
            this.update(cx, |this, cx| {
                if this.state == State::Cached || this.request != request {
                    return;
                }
                this.loading = false;
                match albums {
                    Ok(albums) => {
                        this.complete = albums.len() < ALBUM_PAGE || this.is_random();
                        if offset == 0 {
                            this.catalog.update(cx, |catalog, _| {
                                catalog.remember_plays(&this.source, &albums);
                            });
                        }
                        this.albums.truncate(offset);
                        this.albums.extend(albums);
                        this.state = State::Loaded;
                        this.arrange(cx);
                        this.load_rest(cx);
                    }
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn view(&mut self, width: Pixels, cx: &mut Context<Self>) -> Div {
        (self.columns, self.cell) = columns(width);
        let rows = self.shown.len().div_ceil(self.columns);
        let error = self.error.clone();
        let scroll = self.scroll.clone();
        let empty = match self.source {
            _ if self.state == State::Empty => "Loading albums…",
            AlbumSource::Genre(_) => "No albums in this genre.",
            AlbumSource::Period(_) => "No albums from this time.",
            AlbumSource::Library(AlbumOrder::Name | AlbumOrder::Added | AlbumOrder::Random) => {
                "No albums on this server yet."
            }
            AlbumSource::Library(AlbumOrder::Played | AlbumOrder::MostPlayed) => {
                "Your server hasn't recorded any plays yet."
            }
        };
        let muted = cx.theme().muted_foreground;

        div()
            .flex()
            .flex_col()
            .size_full()
            .when(rows > 0, |page| {
                page.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(
                            uniform_list(
                                "albums",
                                rows,
                                cx.processor(move |this, rows, _, cx| this.rows(rows, cx)),
                            )
                            .size_full()
                            .pt_4()
                            .track_scroll(&scroll),
                        )
                        .vertical_scrollbar(&scroll),
                )
            })
            .when(rows == 0 && error.is_none(), |page| {
                page.child(if self.albums.is_empty() {
                    message(empty).text_color(muted)
                } else if self.loading {
                    message("Looking through the rest of your albums…").text_color(muted)
                } else {
                    self.filter.no_match(cx)
                })
            })
            .when_some(error, |page, error| {
                page.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .p_4()
                        .child(error)
                        .child(
                            Button::new("retry-albums")
                                .label("Try again")
                                .small()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.load(cx);
                                    cx.notify();
                                })),
                        ),
                )
            })
    }

    fn rows(&mut self, rows: Range<usize>, cx: &mut Context<Self>) -> Vec<Div> {
        let (columns, cell) = (self.columns, self.cell);
        let start = rows.start * columns;
        let end = (rows.end * columns).min(self.shown.len());
        let more = (rows.end + 4) * columns >= self.shown.len()
            && self.error.is_none()
            && !self.loading
            && !self.complete;
        let albums = self.shown[start..end].to_vec();
        if more {
            let grid = cx.weak_entity();
            cx.defer(move |cx| {
                grid.update(cx, |grid, cx| grid.load(cx)).ok();
            });
        }
        let open_artist = artist_handler(cx);
        albums
            .chunks(columns)
            .enumerate()
            .map(|(row, albums)| {
                div().flex().gap(GAP).px(MARGIN).h(cell + CAPTION).children(
                    albums.iter().enumerate().map(|(column, album)| {
                        let index = start + row * columns + column;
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
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(OpenAlbum(album.clone()))))
                        .context_menu(menu)
                    }),
                )
            })
            .collect()
    }
}
