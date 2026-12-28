use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, button::Button, scroll::ScrollableElement as _,
    },
    *,
};

use super::Favourites;
use crate::{
    features::{
        albums::{GAP, OpenAlbum, album_card, columns},
        artists::{OpenArtist, artist_handler, song_credits},
        catalog::Filter,
        covers::{Covers, cover},
        playback::{Playback, song_row},
    },
    subsonic::Starred,
    ui::{MARGIN, SMALL_COVER, message, section},
};

const OVERDRAW: Pixels = px(200.);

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
    filter: Filter,
    all: Option<Starred>,
    starred: Option<Starred>,
    rows: Vec<Row>,
    list: ListState,
    columns: usize,
    cell: Pixels,
    _subscription: Subscription,
}

impl EventEmitter<OpenAlbum> for FavouritesPage {}
impl EventEmitter<OpenArtist> for FavouritesPage {}

impl FavouritesPage {
    pub fn new(
        favourites: Entity<Favourites>,
        covers: Entity<Covers>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.observe(&favourites, |this, favourites, cx| {
            let starred = favourites.read(cx).starred();
            if this.all.as_ref() != starred {
                this.all = starred.cloned();
                this.choose();
            }
            cx.notify();
        });
        let mut this = Self {
            filter: Filter::default(),
            all: favourites.read(cx).starred().cloned(),
            starred: None,
            favourites,
            covers,
            playback,
            rows: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, OVERDRAW),
            columns: 1,
            cell: Pixels::ZERO,
            _subscription: subscription,
        };
        this.choose();
        this
    }

    pub fn filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.choose();
        self.list.scroll_to(ListOffset::default());
        cx.notify();
    }

    pub fn actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let starred = self.starred.as_ref();
        let shuffle = Button::new("shuffle-favourites")
            .icon(IconName::Shuffle)
            .label("Shuffle songs")
            .disabled(starred.is_none_or(|starred| starred.songs.is_empty()))
            .on_click(cx.listener(|this, _, _, cx| this.shuffle(cx)));
        vec![shuffle.into_any_element()]
    }

    fn choose(&mut self) {
        self.starred = self.all.clone();
        if let Some(starred) = &mut self.starred {
            starred.artists.retain(|artist| self.filter.artist(artist));
            starred.albums.retain(|album| self.filter.album(album));
            starred.songs.retain(|song| self.filter.song(song));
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
                    Button::new(("artist", index))
                        .icon(IconName::User)
                        .label(artist.name.clone())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(OpenArtist(artist.clone()));
                        }))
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
                    let album = album.clone();
                    album_card(index, &album, self.cell, &self.covers, &open_artist, cx).on_click(
                        cx.listener(move |_, _, _, cx| {
                            cx.emit(OpenAlbum(album.clone()));
                        }),
                    )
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
                let detail = song_credits(song, &open_artist);
                song_row(index, song, cover, Some(detail), &self.playback, cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.play(index, cx)))
                    .into_any_element()
            }
        }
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
