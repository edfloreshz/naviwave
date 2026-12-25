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
    library::{Library, clock},
    subsonic::{ALBUM_PAGE, Album, AlbumOrder, Song},
};

const MARGIN: Pixels = px(24.);
const GAP: Pixels = px(20.);
const MIN_CELL: Pixels = px(150.);
const CAPTION: Pixels = px(64.);

#[derive(Default)]
pub struct Grid {
    order: AlbumOrder,
    version: usize,
    albums: Vec<Album>,
    complete: bool,
    loading: bool,
    error: Option<SharedString>,
    columns: usize,
    cell: Pixels,
    scroll: UniformListScrollHandle,
}

pub struct AlbumPage {
    album: Album,
    songs: Option<Vec<Arc<Song>>>,
    error: Option<SharedString>,
    scroll: UniformListScrollHandle,
}

impl Library {
    pub fn album_order(&self) -> AlbumOrder {
        self.grid.order
    }

    pub fn show_albums(&mut self, order: AlbumOrder, cx: &mut Context<Self>) {
        let returning = self.album.take().is_some() && self.grid.order == order;
        if !returning {
            self.grid = Grid {
                order,
                version: self.grid.version + 1,
                ..Default::default()
            };
            self.load_albums(cx);
        }
        cx.notify();
    }

    pub fn load_albums(&mut self, cx: &mut Context<Self>) {
        if self.grid.loading || self.grid.complete {
            return;
        }
        self.grid.loading = true;
        self.grid.error = None;
        let albums = self
            .subsonic
            .albums(self.grid.order, self.grid.albums.len());
        let version = self.grid.version;
        cx.spawn(async move |this, cx| {
            let albums = albums.await;
            this.update(cx, |this, cx| {
                if this.grid.version != version {
                    return;
                }
                this.grid.loading = false;
                match albums {
                    Ok(albums) => {
                        this.grid.complete = albums.len() < ALBUM_PAGE;
                        this.grid.albums.extend(albums);
                    }
                    Err(error) => this.grid.error = Some(error.to_string().into()),
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
    }

    fn open_album(&mut self, album: Album, cx: &mut Context<Self>) {
        self.album = Some(AlbumPage {
            album,
            songs: None,
            error: None,
            scroll: UniformListScrollHandle::new(),
        });
        self.load_songs(cx);
    }

    fn load_songs(&mut self, cx: &mut Context<Self>) {
        let Some(page) = &mut self.album else {
            return;
        };
        page.error = None;
        let id = page.album.id.clone();
        let songs = self.subsonic.songs(&id);
        cx.spawn(async move |this, cx| {
            let songs = songs.await;
            this.update(cx, |this, cx| {
                let Some(page) = this.album.as_mut().filter(|page| page.album.id == id) else {
                    return;
                };
                match songs {
                    Ok(songs) => page.songs = Some(songs),
                    Err(error) => page.error = Some(error.to_string().into()),
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
        cx.notify();
    }

    pub fn album_grid(&mut self, width: Pixels, cx: &mut Context<Self>) -> Div {
        let inner = width - MARGIN * 2.;
        self.grid.columns = (((inner + GAP) / (MIN_CELL + GAP)) as usize).max(1);
        let gaps = GAP * (self.grid.columns - 1) as f32;
        self.grid.cell = (inner - gaps) / self.grid.columns as f32;
        let rows = self.grid.albums.len().div_ceil(self.grid.columns);
        let muted = cx.theme().muted_foreground;

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(MARGIN)
                    .py_4()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.grid.order.title()),
                    ),
            )
            .when(rows > 0, |page| {
                page.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(
                            uniform_list("albums", rows, cx.processor(Self::album_rows))
                                .size_full()
                                .track_scroll(&self.grid.scroll),
                        )
                        .vertical_scrollbar(&self.grid.scroll),
                )
            })
            .when(rows == 0 && self.grid.error.is_none(), |page| {
                let text = match self.grid.order {
                    _ if !self.grid.complete => "Loading albums…",
                    AlbumOrder::Name | AlbumOrder::Added => "No albums on this server yet.",
                    AlbumOrder::Played | AlbumOrder::MostPlayed => {
                        "Your server hasn't recorded any plays yet."
                    }
                };
                page.child(message(text).text_color(muted))
            })
            .when_some(self.grid.error.clone(), |page, error| {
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
                                    this.load_albums(cx);
                                    cx.notify();
                                })),
                        ),
                )
            })
    }

    fn album_rows(
        &mut self,
        rows: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let columns = self.grid.columns;
        let cell = self.grid.cell;
        if (rows.end + 4) * columns >= self.grid.albums.len() && self.grid.error.is_none() {
            self.load_albums(cx);
        }
        rows.map(|row| {
            let start = row * columns;
            let end = (start + columns).min(self.grid.albums.len());
            let albums = self.grid.albums[start..end].to_vec();
            div().flex().gap(GAP).px(MARGIN).h(cell + CAPTION).children(
                albums.into_iter().enumerate().map(|(offset, album)| {
                    div()
                        .id(start + offset)
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(cell)
                        .cursor_pointer()
                        .hover(|cell| cell.opacity(0.85))
                        .child(self.cover(album.cover.as_deref(), cell, cx))
                        .child(
                            div()
                                .mt_2()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(album.name.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(album.artist.clone()),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_album(album.clone(), cx);
                        }))
                }),
            )
        })
        .collect()
    }

    pub fn album_page(&mut self, cx: &mut Context<Self>) -> Div {
        let Some(page) = &self.album else {
            return div();
        };
        let album = page.album.clone();
        let scroll = page.scroll.clone();
        let error = page.error.clone();
        let songs = page.songs.as_deref().unwrap_or_default();
        let count = songs.len();
        let length: Duration = songs.iter().map(|song| song.duration).sum();
        let loading = page.songs.is_none();
        let mut details: Vec<String> = album.year.iter().map(i32::to_string).collect();
        if !loading {
            let unit = if count == 1 { "song" } else { "songs" };
            details.push(format!("{count} {unit}"));
            details.push(clock(length));
        }
        let muted = cx.theme().muted_foreground;

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div().flex().px(MARGIN).pt_4().child(
                    Button::new("back-to-albums")
                        .icon(IconName::ArrowLeft)
                        .label(self.grid.order.title())
                        .ghost()
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.album = None;
                            cx.notify();
                        })),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_6()
                    .px(MARGIN)
                    .py_4()
                    .child(self.cover(album.cover.as_deref(), px(180.), cx))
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
                            .child(div().truncate().child(album.artist))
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
                                                this.play_all(&this.album_songs(), 0, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("queue-album")
                                            .icon(IconName::ListPlus)
                                            .label("Add to queue")
                                            .disabled(count == 0)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.enqueue(&this.album_songs(), cx);
                                            })),
                                    ),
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
                            .on_click(cx.listener(|this, _, _, cx| this.load_songs(cx))),
                    ),
                )
            })
            .when(!loading, |page| {
                page.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(
                            uniform_list("songs", count, cx.processor(Self::song_rows))
                                .size_full()
                                .track_scroll(&scroll),
                        )
                        .vertical_scrollbar(&scroll),
                )
            })
    }

    fn album_songs(&self) -> Vec<Arc<Song>> {
        self.album
            .as_ref()
            .and_then(|page| page.songs.clone())
            .unwrap_or_default()
    }

    fn song_rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let Some(page) = &self.album else {
            return Vec::new();
        };
        let songs = page.songs.as_deref().unwrap_or_default();
        let discs = songs.last().is_some_and(|song| song.disc > 1);
        let playing = self.queue.current().map(|entry| entry.song.id.as_str());
        let muted = cx.theme().muted_foreground;
        range
            .filter_map(|index| Some((index, songs.get(index)?)))
            .map(|(index, song)| {
                let active = playing == Some(song.id.as_str());
                let hover = cx.theme().list_hover;
                let number = match song.track {
                    Some(track) if discs => format!("{}-{track}", song.disc),
                    Some(track) => track.to_string(),
                    None => String::new(),
                };
                let group = SharedString::from(format!("song-{index}"));
                let added = song.clone();
                div()
                    .id(index)
                    .group(group.clone())
                    .flex()
                    .items_center()
                    .w_full()
                    .h(px(44.))
                    .px(MARGIN)
                    .gap_4()
                    .cursor_pointer()
                    .hover(move |row| row.bg(hover))
                    .when(active, |row| {
                        row.bg(cx.theme().list_active)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.play_all(&this.album_songs(), index, cx);
                    }))
                    .child(
                        div()
                            .w(px(36.))
                            .flex_none()
                            .text_right()
                            .text_color(muted)
                            .child(number),
                    )
                    .child(div().flex_1().truncate().child(song.title.clone()))
                    .when(song.artist != page.album.artist, |row| {
                        row.child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_color(muted)
                                .child(song.artist.clone()),
                        )
                    })
                    .child(
                        div()
                            .flex_none()
                            .opacity(0.)
                            .group_hover(group, |button| button.opacity(1.))
                            .child(
                                Button::new("enqueue")
                                    .icon(IconName::ListPlus)
                                    .ghost()
                                    .small()
                                    .tooltip("Add to queue")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.enqueue(std::slice::from_ref(&added), cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(muted)
                            .child(clock(song.duration)),
                    )
            })
            .collect()
    }
}

fn message(text: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_3()
        .child(text)
}
