use std::ops::Range;

use gpui_kit::{
    component::{ActiveTheme as _, Sizable as _, button::Button, scroll::ScrollableElement as _},
    prelude::FluentBuilder as _,
    *,
};

use super::{GAP, album_card, columns};
use crate::{
    features::covers::Covers,
    subsonic::{ALBUM_PAGE, Album, AlbumOrder, AlbumSource, Subsonic},
    ui::{MARGIN, heading, message},
};

const CAPTION: Pixels = px(64.);

pub struct OpenAlbum(pub Album);

pub struct AlbumGrid {
    subsonic: Subsonic,
    covers: Entity<Covers>,
    source: AlbumSource,
    albums: Vec<Album>,
    complete: bool,
    loading: bool,
    error: Option<SharedString>,
    columns: usize,
    cell: Pixels,
    scroll: UniformListScrollHandle,
}

impl EventEmitter<OpenAlbum> for AlbumGrid {}

impl AlbumGrid {
    pub fn new(
        source: AlbumSource,
        subsonic: Subsonic,
        covers: Entity<Covers>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            subsonic,
            covers,
            source,
            albums: Vec::new(),
            complete: false,
            loading: false,
            error: None,
            columns: 1,
            cell: Pixels::ZERO,
            scroll: UniformListScrollHandle::new(),
        };
        this.load(cx);
        this
    }

    pub fn title(&self) -> &str {
        self.source.title()
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading || self.complete {
            return;
        }
        self.loading = true;
        self.error = None;
        let albums = self.subsonic.albums(&self.source, self.albums.len());
        cx.spawn(async move |this, cx| {
            let albums = albums.await;
            this.update(cx, |this, cx| {
                this.loading = false;
                match albums {
                    Ok(albums) => {
                        this.complete = albums.len() < ALBUM_PAGE
                            || matches!(this.source, AlbumSource::Artist(_));
                        this.albums.extend(albums);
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
        let rows = self.albums.len().div_ceil(self.columns);
        let error = self.error.clone();
        let scroll = self.scroll.clone();
        let empty = match self.source {
            _ if !self.complete => "Loading albums…",
            AlbumSource::Artist(_) => "No albums by this artist.",
            AlbumSource::Library(AlbumOrder::Name | AlbumOrder::Added) => {
                "No albums on this server yet."
            }
            AlbumSource::Library(AlbumOrder::Played | AlbumOrder::MostPlayed) => {
                "Your server hasn't recorded any plays yet."
            }
        };
        let title = self.source.title().to_owned();
        let muted = cx.theme().muted_foreground;

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(heading(title))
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
        let end = (rows.end * columns).min(self.albums.len());
        let more = (rows.end + 4) * columns >= self.albums.len() && self.error.is_none();
        let albums = self.albums[start..end].to_vec();
        if more {
            self.load(cx);
        }
        albums
            .chunks(columns)
            .enumerate()
            .map(|(row, albums)| {
                div().flex().gap(GAP).px(MARGIN).h(cell + CAPTION).children(
                    albums.iter().enumerate().map(|(column, album)| {
                        let index = start + row * columns + column;
                        let album = album.clone();
                        album_card(index, &album, cell, &self.covers, cx).on_click(
                            cx.listener(move |_, _, _, cx| cx.emit(OpenAlbum(album.clone()))),
                        )
                    }),
                )
            })
            .collect()
    }
}
