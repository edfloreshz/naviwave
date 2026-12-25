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
    pages::Page,
    subsonic::{ALBUM_PAGE, Album, AlbumOrder, AlbumSource, Song},
};

pub const MARGIN: Pixels = px(24.);
pub const GAP: Pixels = px(20.);
const MIN_CELL: Pixels = px(150.);
const CAPTION: Pixels = px(64.);

pub struct Grid {
    pub source: AlbumSource,
    albums: Vec<Album>,
    complete: bool,
    loading: bool,
    error: Option<SharedString>,
    columns: usize,
    cell: Pixels,
    scroll: UniformListScrollHandle,
}

pub struct AlbumPage {
    pub album: Album,
    songs: Option<Vec<Arc<Song>>>,
    error: Option<SharedString>,
    scroll: UniformListScrollHandle,
}

impl Grid {
    pub fn new(source: AlbumSource) -> Self {
        Self {
            source,
            albums: Vec::new(),
            complete: false,
            loading: false,
            error: None,
            columns: 1,
            cell: MIN_CELL,
            scroll: UniformListScrollHandle::new(),
        }
    }
}

impl Library {
    pub fn show_albums(&mut self, order: AlbumOrder, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        let same = matches!(
            self.pages.root(),
            Page::Albums(Grid { source: AlbumSource::Library(current), .. }) if *current == order
        );
        if same && !self.pages.is_root() {
            self.pages.keep(0);
        } else {
            let grid = Grid::new(AlbumSource::Library(order));
            let id = self.pages.reset(Page::Albums(grid));
            self.load_albums(id, cx);
        }
        cx.notify();
    }

    pub fn open_albums(&mut self, source: AlbumSource, cx: &mut Context<Self>) {
        let id = self.pages.push(Page::Albums(Grid::new(source)));
        self.load_albums(id, cx);
        cx.notify();
    }

    pub fn load_albums(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(grid) = self.pages.grid(id) else {
            return;
        };
        if grid.loading || grid.complete {
            return;
        }
        grid.loading = true;
        grid.error = None;
        let albums = self.subsonic.albums(&grid.source, grid.albums.len());
        cx.spawn(async move |this, cx| {
            let albums = albums.await;
            this.update(cx, |this, cx| {
                let Some(grid) = this.pages.grid(id) else {
                    return;
                };
                grid.loading = false;
                match albums {
                    Ok(albums) => {
                        grid.complete = albums.len() < ALBUM_PAGE
                            || matches!(grid.source, AlbumSource::Artist(_));
                        grid.albums.extend(albums);
                    }
                    Err(error) => grid.error = Some(error.to_string().into()),
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
    }

    fn open_album(&mut self, album: Album, cx: &mut Context<Self>) {
        let id = self.pages.push(Page::Album(AlbumPage {
            album,
            songs: None,
            error: None,
            scroll: UniformListScrollHandle::new(),
        }));
        self.load_songs(id, cx);
    }

    fn load_songs(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(page) = self.pages.album(id) else {
            return;
        };
        page.error = None;
        let songs = self.subsonic.songs(&page.album.id);
        cx.spawn(async move |this, cx| {
            let songs = songs.await;
            this.update(cx, |this, cx| {
                let Some(page) = this.pages.album(id) else {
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

    fn back_button(&self, cx: &mut Context<Self>) -> Option<Div> {
        let title = self.pages.previous()?.title();
        Some(
            div().flex().px(MARGIN).pt_4().child(
                Button::new("back")
                    .icon(IconName::ArrowLeft)
                    .label(title)
                    .ghost()
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.pages.pop();
                        cx.notify();
                    })),
            ),
        )
    }

    pub fn album_grid(&mut self, id: u64, width: Pixels, cx: &mut Context<Self>) -> Div {
        let back = self.back_button(cx);
        let Some(grid) = self.pages.grid(id) else {
            return div();
        };
        (grid.columns, grid.cell) = columns(width);
        let rows = grid.albums.len().div_ceil(grid.columns);
        let error = grid.error.clone();
        let scroll = grid.scroll.clone();
        let empty = match grid.source {
            _ if !grid.complete => "Loading albums…",
            AlbumSource::Artist(_) => "No albums by this artist.",
            AlbumSource::Library(AlbumOrder::Name | AlbumOrder::Added) => {
                "No albums on this server yet."
            }
            AlbumSource::Library(AlbumOrder::Played | AlbumOrder::MostPlayed) => {
                "Your server hasn't recorded any plays yet."
            }
        };
        let title = grid.source.title().to_owned();
        let muted = cx.theme().muted_foreground;

        div()
            .flex()
            .flex_col()
            .size_full()
            .children(back)
            .child(heading(title))
            .when(rows > 0, |page| {
                page.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(
                            uniform_list(
                                ("albums", id),
                                rows,
                                cx.processor(move |this, rows, _, cx| {
                                    this.album_rows(id, rows, cx)
                                }),
                            )
                            .size_full()
                            .track_scroll(&scroll),
                        )
                        .vertical_scrollbar(&scroll),
                )
            })
            .when(rows == 0 && error.is_none(), |page| {
                page.child(message(empty).text_color(muted))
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
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.load_albums(id, cx);
                                    cx.notify();
                                })),
                        ),
                )
            })
    }

    fn album_rows(&mut self, id: u64, rows: Range<usize>, cx: &mut Context<Self>) -> Vec<Div> {
        let Some(grid) = self.pages.grid(id) else {
            return Vec::new();
        };
        let (columns, cell) = (grid.columns, grid.cell);
        let start = rows.start * columns;
        let end = (rows.end * columns).min(grid.albums.len());
        let more = (rows.end + 4) * columns >= grid.albums.len() && grid.error.is_none();
        let albums = grid.albums[start..end].to_vec();
        if more {
            self.load_albums(id, cx);
        }
        albums
            .chunks(columns)
            .enumerate()
            .map(|(row, albums)| {
                div().flex().gap(GAP).px(MARGIN).h(cell + CAPTION).children(
                    albums.iter().enumerate().map(|(column, album)| {
                        let index = start + row * columns + column;
                        self.album_card(index, album.clone(), cell, cx)
                    }),
                )
            })
            .collect()
    }

    pub fn album_card(
        &mut self,
        index: usize,
        album: Album,
        cell: Pixels,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(("album", index))
            .flex()
            .flex_col()
            .flex_none()
            .w(cell)
            .cursor_pointer()
            .hover(|card| card.opacity(0.85))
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
            .on_click(cx.listener(move |this, _, _, cx| this.open_album(album.clone(), cx)))
    }

    pub fn album_page(&mut self, id: u64, cx: &mut Context<Self>) -> Div {
        let back = self.back_button(cx);
        let Some(page) = self.pages.album(id) else {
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
            .children(back)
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
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let songs = this.album_songs(id);
                                                this.play_all(&songs, 0, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("queue-album")
                                            .icon(IconName::ListPlus)
                                            .label("Add to queue")
                                            .disabled(count == 0)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let songs = this.album_songs(id);
                                                this.enqueue(&songs, cx);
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
                            .on_click(cx.listener(move |this, _, _, cx| this.load_songs(id, cx))),
                    ),
                )
            })
            .when(!loading, |page| {
                page.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(
                            uniform_list(
                                ("songs", id),
                                count,
                                cx.processor(move |this, range, _, cx| {
                                    this.album_song_rows(id, range, cx)
                                }),
                            )
                            .size_full()
                            .track_scroll(&scroll),
                        )
                        .vertical_scrollbar(&scroll),
                )
            })
    }

    fn album_songs(&mut self, id: u64) -> Vec<Arc<Song>> {
        self.pages
            .album(id)
            .and_then(|page| page.songs.clone())
            .unwrap_or_default()
    }

    fn album_song_rows(
        &mut self,
        id: u64,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let songs = self.album_songs(id);
        let discs = songs.last().is_some_and(|song| song.disc > 1);
        let artist = self
            .pages
            .album(id)
            .map(|page| page.album.artist.clone())
            .unwrap_or_default();
        let muted = cx.theme().muted_foreground;
        range
            .filter_map(|index| Some((index, songs.get(index)?)))
            .map(|(index, song)| {
                let number = match song.track {
                    Some(track) if discs => format!("{}-{track}", song.disc),
                    Some(track) => track.to_string(),
                    None => String::new(),
                };
                let number = div()
                    .w(px(36.))
                    .flex_none()
                    .text_right()
                    .text_color(muted)
                    .child(number);
                let detail = (song.artist != artist).then(|| song.artist.clone());
                self.song_row(index, song, number, detail, cx)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let songs = this.album_songs(id);
                        this.play_all(&songs, index, cx);
                    }))
            })
            .collect()
    }

    pub fn song_row(
        &self,
        index: usize,
        song: &Arc<Song>,
        lead: Div,
        detail: Option<String>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = self
            .queue
            .current()
            .is_some_and(|entry| entry.song.id == song.id);
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().list_hover;
        let group = SharedString::from(format!("song-{index}"));
        let added = song.clone();
        div()
            .id(("song", index))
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
            .child(lead)
            .child(div().flex_1().truncate().child(song.title.clone()))
            .when_some(detail, |row, detail| {
                row.child(div().flex_1().truncate().text_color(muted).child(detail))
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
    }
}

pub fn columns(width: Pixels) -> (usize, Pixels) {
    let inner = width - MARGIN * 2.;
    let columns = (((inner + GAP) / (MIN_CELL + GAP)) as usize).max(1);
    let gaps = GAP * (columns - 1) as f32;
    (columns, ((inner - gaps) / columns as f32).floor())
}

pub fn heading(title: impl Into<SharedString>) -> Div {
    div()
        .px(MARGIN)
        .py_4()
        .text_2xl()
        .font_weight(FontWeight::SEMIBOLD)
        .truncate()
        .child(title.into())
}

pub fn message(text: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_3()
        .child(text)
}
