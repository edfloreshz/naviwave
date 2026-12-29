use std::{ops::Range, sync::Arc, time::Duration};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        menu::ContextMenuExt as _,
        scroll::ScrollableElement as _,
    },
    prelude::FluentBuilder as _,
    *,
};

use crate::{
    features::{
        artists::{OpenArtist, artist_handler, artist_links},
        catalog::{Catalog, Filter},
        covers::{Covers, cover},
        dragging::{Music, draggable},
        favourites::star_button,
        menus::song_menu,
        playback::{Playback, song_row},
        playlists::add_button,
        selection::{Selection, SongList},
    },
    subsonic::{Album, Favourite, Song, Subsonic},
    ui::{MARGIN, clock, message},
};

pub struct AlbumPage {
    subsonic: Subsonic,
    catalog: Entity<Catalog>,
    covers: Entity<Covers>,
    playback: Entity<Playback>,
    album: Album,
    songs: Option<Vec<Arc<Song>>>,
    filter: Filter,
    shown: Vec<Arc<Song>>,
    error: Option<SharedString>,
    scroll: UniformListScrollHandle,
    selection: Selection,
}

impl EventEmitter<OpenArtist> for AlbumPage {}

impl AlbumPage {
    pub fn new(
        album: Album,
        subsonic: Subsonic,
        catalog: Entity<Catalog>,
        covers: Entity<Covers>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            subsonic,
            catalog,
            covers,
            playback,
            album,
            songs: None,
            filter: Filter::default(),
            shown: Vec::new(),
            error: None,
            scroll: UniformListScrollHandle::new(),
            selection: Selection::default(),
        };
        this.load(cx);
        this
    }

    pub fn title(&self) -> &str {
        &self.album.name
    }

    pub fn shows(&self, album: &Album) -> bool {
        self.album.id == album.id
    }

    pub fn filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.arrange();
        cx.notify();
    }

    fn arrange(&mut self) {
        let songs = self.songs.iter().flatten();
        self.shown = songs
            .filter(|song| self.filter.song(song))
            .cloned()
            .collect();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        cx.notify();
        self.songs = self.catalog.read(cx).album_songs(&self.album.id);
        self.arrange();
        if self.songs.is_some() {
            return;
        }
        let songs = self.subsonic.songs(&self.album.id);
        cx.spawn(async move |this, cx| {
            let songs = songs.await;
            this.update(cx, |this, cx| {
                match songs {
                    Ok(songs) => this.songs = Some(songs),
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                this.arrange();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn play(&self, start: Option<usize>, cx: &mut Context<Self>) {
        self.playback.update(cx, |playback, cx| {
            playback.play_all(&self.shown, start, cx);
        });
    }

    pub fn actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let empty = self.shown.is_empty();
        let playback = self.playback.read(cx);
        let (favourites, playlists) = (playback.favourites().clone(), playback.playlists().clone());
        let add = add_button(
            Button::new("add-album-to-playlist").ghost().disabled(empty),
            Anchor::TopRight,
            self.shown.clone(),
            &playlists,
        );
        vec![
            Button::new("play-album")
                .icon(IconName::Play)
                .label("Play")
                .primary()
                .disabled(empty)
                .on_click(cx.listener(|this, _, _, cx| this.play(None, cx)))
                .into_any_element(),
            Button::new("shuffle-album")
                .icon(IconName::Shuffle)
                .ghost()
                .tooltip("Shuffle")
                .disabled(empty)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.playback
                        .update(cx, |playback, cx| playback.shuffle_all(&this.shown, cx));
                }))
                .into_any_element(),
            Button::new("queue-album")
                .icon(IconName::ListPlus)
                .ghost()
                .tooltip("Add to queue")
                .disabled(empty)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.playback
                        .update(cx, |playback, cx| playback.enqueue(&this.shown, cx));
                }))
                .into_any_element(),
            add.into_any_element(),
            star_button(Favourite::Album(self.album.clone()), &favourites, cx).into_any_element(),
        ]
    }

    pub fn view(&mut self, cx: &mut Context<Self>) -> Div {
        let album = self.album.clone();
        let scroll = self.scroll.clone();
        let error = self.error.clone();
        let songs = self.songs.as_deref().unwrap_or_default();
        let count = songs.len();
        let shown = self.shown.len();
        let length: Duration = songs.iter().map(|song| song.duration).sum();
        let loading = self.songs.is_none();
        let mut details: Vec<String> = album.year.iter().map(i32::to_string).collect();
        if !loading {
            let unit = if count == 1 { "song" } else { "songs" };
            details.push(format!("{count} {unit}"));
            details.push(clock(length));
        }
        let muted = cx.theme().muted_foreground;
        let open_artist = artist_handler(cx);
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_6()
                    .px(MARGIN)
                    .py_4()
                    .child(cover(&self.covers, album.cover.as_deref(), px(180.), cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(artist_links(&album.artist, &album.artists, &open_artist))
                            .child(div().text_color(muted).child(details.join(" · "))),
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
                            .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
                    ),
                )
            })
            .when(!loading && shown == 0 && !self.filter.is_empty(), |page| {
                page.child(self.filter.no_match(cx))
            })
            .when(shown > 0, |page| {
                page.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(
                            uniform_list(
                                "songs",
                                shown,
                                cx.processor(move |this, range, _, cx| this.rows(range, cx)),
                            )
                            .size_full()
                            .track_scroll(&scroll),
                        )
                        .vertical_scrollbar(&scroll),
                )
            })
    }

    fn rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut songs = self.songs.iter().flatten();
        let discs = songs.any(|song| song.disc > 1);
        let muted = cx.theme().muted_foreground;
        let open_artist = artist_handler(cx);
        range
            .filter_map(|index| Some((index, self.shown.get(index)?)))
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
                let detail = (song.artist != self.album.artist)
                    .then(|| artist_links(&song.artist, &song.artists, &open_artist));
                let selected = self.is_selected(index, cx);
                let row = song_row(index, song, number, detail, selected, &self.playback, cx);
                draggable(row, Music::Songs(Self::picked(index, cx)), &self.playback)
                    .on_click(cx.listener(move |this, event, _, cx| this.click(index, event, cx)))
                    .context_menu(song_menu(index, cx.entity(), self.playback.clone(), None))
                    .into_any_element()
            })
            .collect()
    }
}

impl SongList for AlbumPage {
    fn selection(&self) -> &Selection {
        &self.selection
    }

    fn selection_mut(&mut self) -> &mut Selection {
        &mut self.selection
    }

    fn row_count(&self, _: &App) -> usize {
        self.shown.len()
    }

    fn row_song<'a>(&'a self, row: usize, _: &'a App) -> Option<(&'a Arc<Song>, usize)> {
        Some((self.shown.get(row)?, 0))
    }

    fn reveal(&self, row: usize) {
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
    }

    fn play_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.play(Some(row), cx);
    }
}
