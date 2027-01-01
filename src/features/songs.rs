use std::{ops::Range, sync::Arc};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Icon, Sizable as _, button::Button,
        menu::ContextMenuExt as _, scroll::ScrollableElement as _,
    },
    prelude::FluentBuilder as _,
    *,
};

use super::{
    albums::OpenAlbum,
    artists::{OpenArtist, artist_handler, artist_links},
    artwork::play_cover,
    catalog::{Catalog, Filter},
    covers::{Covers, cover},
    dragging::{Music, draggable},
    menus::song_menu,
    playback::{Playback, song_heading, song_row},
    selection::{Selection, SongList},
    sorting::{Order, OrderChanged, SortBy, SortOption, sort_button},
};
use crate::{
    server::Song,
    ui::{SMALL_COVER, count, day, grouped, message},
};

const SORTS: &[SortOption] = &[
    (SortBy::Title, "Title"),
    (SortBy::Artist, "Artist"),
    (SortBy::Album, "Album"),
    (SortBy::Year, "Year"),
    (SortBy::Added, "Date added"),
    (SortBy::Plays, "Play count"),
    (SortBy::Rating, "Rating"),
    (SortBy::Time, "Length"),
];
const EXTRA_WIDTH: Pixels = px(92.);

pub struct SongsPage {
    catalog: Entity<Catalog>,
    covers: Entity<Covers>,
    playback: Entity<Playback>,
    songs: Option<Vec<Arc<Song>>>,
    filter: Filter,
    order: Order,
    sorting: Option<Task<()>>,
    scroll: UniformListScrollHandle,
    selection: Selection,
    downloaded: bool,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<OpenAlbum> for SongsPage {}
impl EventEmitter<OpenArtist> for SongsPage {}
impl EventEmitter<OrderChanged> for SongsPage {}

impl SongsPage {
    pub fn new(
        catalog: Entity<Catalog>,
        covers: Entity<Covers>,
        playback: Entity<Playback>,
        order: Order,
        downloaded: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let downloads = playback.read(cx).downloads().clone();
        let subscriptions = [
            cx.observe(&catalog, |this, _, cx| this.arrange(cx)),
            cx.observe(&downloads, |this, _, cx| {
                if this.downloaded {
                    this.arrange(cx);
                }
            }),
        ];
        let mut this = Self {
            songs: None,
            filter: Filter::default(),
            order,
            sorting: None,
            catalog,
            covers,
            playback,
            scroll: UniformListScrollHandle::new(),
            selection: Selection::default(),
            downloaded,
            _subscriptions: subscriptions,
        };
        this.arrange(cx);
        this
    }

    pub fn filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.arrange(cx);
    }

    pub fn artwork(&self) -> Option<&String> {
        let mut songs = self.songs.iter().flatten();
        songs.find_map(|song| song.cover.as_ref())
    }

    pub fn details(&self) -> Option<SharedString> {
        Some(count(self.songs.as_ref()?.len(), "song").into())
    }

    pub fn actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let empty = self.songs.as_ref().is_none_or(Vec::is_empty);
        let shuffle = Button::new("shuffle-songs")
            .icon(IconName::Shuffle)
            .label("Shuffle")
            .disabled(empty)
            .on_click(cx.listener(|this, _, _, cx| this.shuffle(cx)));
        let page = cx.entity();
        let sort = sort_button(SORTS, self.order, move |order, cx| {
            page.update(cx, |page, cx| page.set_order(order, cx));
        });
        vec![sort, shuffle.into_any_element()]
    }

    fn arrange(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self.sorting = None;
        let songs = if self.downloaded {
            Some(self.downloaded_songs(cx))
        } else {
            self.catalog.read(cx).songs(&self.filter)
        };
        let order = self.order;
        let songs = match songs {
            Some(songs) if order != Order::default() => songs,
            songs => {
                self.songs = songs;
                return;
            }
        };
        let sorted = cx.background_spawn(async move { order.sort_songs(songs, |song| song) });
        self.sorting = Some(cx.spawn(async move |this, cx| {
            let sorted = sorted.await;
            this.update(cx, |this, cx| {
                this.songs = Some(sorted);
                this.sorting = None;
                cx.notify();
            })
            .ok();
        }));
    }

    fn downloaded_songs(&self, cx: &App) -> Vec<Arc<Song>> {
        let catalog = self.catalog.read(cx);
        let songs = self.playback.read(cx).downloads().read(cx).songs();
        songs
            .into_iter()
            .map(|song| catalog.song(&song.id).cloned().unwrap_or(song))
            .filter(|song| self.filter.song(song))
            .collect()
    }

    fn set_order(&mut self, order: Order, cx: &mut Context<Self>) {
        self.order = order;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.emit(OrderChanged(self.order));
        self.arrange(cx);
    }

    fn column(&self, by: SortBy, cx: &mut Context<Self>) -> Stateful<Div> {
        let active = self.order.by == by;
        let foreground = cx.theme().foreground;
        let arrow = if self.order.descending {
            IconName::ArrowDown
        } else {
            IconName::ArrowUp
        };
        div()
            .id(by.title())
            .role(Role::Button)
            .aria_label(format!("Sort by {}", by.title().to_lowercase()))
            .flex()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .hover(move |title| title.text_color(foreground))
            .when(active, |title| title.text_color(foreground))
            .child(by.title())
            .when(active, |title| title.child(Icon::new(arrow).xsmall()))
            .on_click(cx.listener(move |this, _, _, cx| this.set_order(this.order.choose(by), cx)))
    }

    fn has_extra(&self) -> bool {
        matches!(self.order.by, SortBy::Year | SortBy::Added | SortBy::Plays)
    }

    fn extra(&self, song: &Song) -> String {
        match self.order.by {
            SortBy::Year => song.year.map(|year| year.to_string()).unwrap_or_default(),
            SortBy::Added => day(&song.added),
            SortBy::Plays => grouped(song.plays.max(0) as usize),
            _ => String::new(),
        }
    }

    fn headings(&self, cx: &mut Context<Self>) -> Div {
        let detail = div()
            .flex()
            .min_w_0()
            .gap_4()
            .child(div().flex().flex_1().child(self.column(SortBy::Artist, cx)))
            .child(div().flex().flex_1().child(self.column(SortBy::Album, cx)))
            .when(self.has_extra(), |detail| {
                let extra = self.column(self.order.by, cx);
                detail.child(div().flex().flex_none().w(EXTRA_WIDTH).child(extra))
            });
        song_heading(
            self.column(SortBy::Title, cx),
            detail,
            self.catalog
                .read(cx)
                .rates()
                .then(|| self.column(SortBy::Rating, cx)),
            self.column(SortBy::Time, cx),
        )
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .border_b_1()
        .border_color(cx.theme().border)
    }

    pub fn view(&mut self, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let count = self.songs.as_ref().map_or(0, Vec::len);
        let view = div().flex().flex_col().size_full();
        if self.songs.is_none() && self.sorting.is_some() {
            return view;
        }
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
        if count == 0 && !self.filter.is_empty() {
            return view.child(self.filter.no_match(cx));
        }
        if count == 0 {
            let text = if self.downloaded {
                "Albums, playlists and songs you download will show up here."
            } else {
                "No songs on this server yet."
            };
            return view.child(message(text).text_color(muted));
        }
        view.child(self.headings(cx)).child(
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
    ) -> Vec<AnyElement> {
        let open_artist = artist_handler(cx);
        let songs = self.songs.as_deref().unwrap_or_default();
        range
            .filter_map(|index| Some((index, songs.get(index)?)))
            .map(|(index, song)| {
                let cover = cover(&self.covers, song.cover.as_deref(), SMALL_COVER, cx);
                let play = cx.listener(move |this, _, _, cx| this.play_row(index, cx));
                let cover = play_cover(cover, &song.title, play);
                let album = div()
                    .id("album-link")
                    .role(Role::Link)
                    .aria_label(song.album.clone())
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
                    .child(div().flex().flex_1().min_w_0().child(album))
                    .when(self.has_extra(), |detail| {
                        detail.child(
                            div()
                                .flex_none()
                                .w(EXTRA_WIDTH)
                                .whitespace_nowrap()
                                .child(self.extra(song)),
                        )
                    });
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

impl SongList for SongsPage {
    fn selection(&self) -> &Selection {
        &self.selection
    }

    fn selection_mut(&mut self) -> &mut Selection {
        &mut self.selection
    }

    fn row_count(&self, _: &App) -> usize {
        self.songs.as_deref().unwrap_or_default().len()
    }

    fn row_song<'a>(&'a self, row: usize, _: &'a App) -> Option<(&'a Arc<Song>, usize)> {
        Some((self.songs.as_deref().unwrap_or_default().get(row)?, 0))
    }

    fn reveal(&self, row: usize) {
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
    }

    fn play_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.play(row, cx);
    }
}
