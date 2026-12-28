mod order;

use std::{ops::Range, sync::Arc};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Icon, Sizable as _, button::Button, scroll::ScrollableElement as _,
    },
    prelude::FluentBuilder as _,
    *,
};

use super::{
    albums::OpenAlbum,
    artists::{OpenArtist, artist_handler, artist_links},
    catalog::Catalog,
    covers::{Covers, cover},
    playback::{Playback, song_heading, song_row},
};
use crate::{
    subsonic::Song,
    ui::{MARGIN, SMALL_COVER, heading, message},
};
use order::SongColumn;

pub use order::SongOrder;

pub struct OrderChanged(pub SongOrder);

pub struct SongsPage {
    catalog: Entity<Catalog>,
    covers: Entity<Covers>,
    playback: Entity<Playback>,
    songs: Option<Vec<Arc<Song>>>,
    order: SongOrder,
    sorting: Option<Task<()>>,
    scroll: UniformListScrollHandle,
    _subscription: Subscription,
}

impl EventEmitter<OpenAlbum> for SongsPage {}
impl EventEmitter<OpenArtist> for SongsPage {}
impl EventEmitter<OrderChanged> for SongsPage {}

impl SongsPage {
    pub fn new(
        catalog: Entity<Catalog>,
        covers: Entity<Covers>,
        playback: Entity<Playback>,
        order: SongOrder,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.observe(&catalog, |this, _, cx| this.arrange(cx));
        let mut this = Self {
            songs: None,
            order,
            sorting: None,
            catalog,
            covers,
            playback,
            scroll: UniformListScrollHandle::new(),
            _subscription: subscription,
        };
        this.arrange(cx);
        this
    }

    fn arrange(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self.sorting = None;
        let songs = self.catalog.read(cx).songs();
        let order = self.order;
        let songs = match songs {
            Some(songs) if order != SongOrder::default() => songs,
            songs => {
                self.songs = songs;
                return;
            }
        };
        let sorted = cx.background_spawn(async move { order.sort(songs) });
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

    fn sort_by(&mut self, column: SongColumn, cx: &mut Context<Self>) {
        self.order = self.order.choose(column);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.emit(OrderChanged(self.order));
        self.arrange(cx);
    }

    fn column(&self, column: SongColumn, cx: &mut Context<Self>) -> Stateful<Div> {
        let active = self.order.column == column;
        let foreground = cx.theme().foreground;
        let arrow = if self.order.descending {
            IconName::ArrowDown
        } else {
            IconName::ArrowUp
        };
        div()
            .id(column.title())
            .role(Role::Button)
            .aria_label(format!("Sort by {}", column.title().to_lowercase()))
            .flex()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .hover(move |title| title.text_color(foreground))
            .when(active, |title| title.text_color(foreground))
            .child(column.title())
            .when(active, |title| title.child(Icon::new(arrow).xsmall()))
            .on_click(cx.listener(move |this, _, _, cx| this.sort_by(column, cx)))
    }

    fn headings(&self, cx: &mut Context<Self>) -> Div {
        let detail = div()
            .flex()
            .min_w_0()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .child(self.column(SongColumn::Artist, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .child(self.column(SongColumn::Album, cx)),
            );
        song_heading(
            self.column(SongColumn::Title, cx),
            detail,
            self.column(SongColumn::Time, cx),
        )
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .border_b_1()
        .border_color(cx.theme().border)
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
        if count == 0 {
            return view.child(message("No songs on this server yet.").text_color(muted));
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
    ) -> Vec<Stateful<Div>> {
        let open_artist = artist_handler(cx);
        let songs = self.songs.as_deref().unwrap_or_default();
        range
            .filter_map(|index| Some((index, songs.get(index)?)))
            .map(|(index, song)| {
                let cover = cover(&self.covers, song.cover.as_deref(), SMALL_COVER, cx);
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
