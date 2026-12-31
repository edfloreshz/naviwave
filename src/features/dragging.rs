use std::sync::Arc;

use gpui_kit::{
    component::{ActiveTheme as _, WindowExt as _, notification::Notification},
    *,
};

use super::{
    catalog::{ArtistSummary, Catalog, GenreSummary},
    covers::{Covers, cover},
    playback::Playback,
    playlists::{Playlists, add_missing, name_new},
    selection::Picked,
};
use crate::{
    server::{Album, Artist, Period, Song},
    ui::{SMALL_COVER, count},
};

const ALBUM_COVER: Pixels = px(88.);
const ROW_WIDTH: Pixels = px(230.);
const NAMED: usize = 3;
const POINTER_GAP: Pixels = px(12.);

#[derive(Clone)]
pub enum Music {
    Songs(Picked),
    Album(Album),
    Artist(Artist),
    Playlist(String),
    Genre(String),
    Period(Period),
}

pub trait Dragged: 'static {
    fn music(&self) -> Music;
}

impl Dragged for Music {
    fn music(&self) -> Music {
        self.clone()
    }
}

struct Preview {
    covers: Entity<Covers>,
    cover: Option<String>,
    title: String,
    detail: String,
    tall: bool,
    grabbed: Point<Pixels>,
}

impl Preview {
    fn new(music: Music, grabbed: Point<Pixels>, playback: &Entity<Playback>, cx: &App) -> Self {
        let playback = playback.read(cx);
        let tall = matches!(music, Music::Album(_));
        let (cover, title, detail) = match music {
            Music::Songs(picked) => match picked.songs(cx) {
                [song] => (song.cover.clone(), song.title.clone(), song.artist.clone()),
                songs => {
                    let cover = first_cover(songs);
                    let titles = songs.iter().take(NAMED).map(|song| song.title.as_str());
                    let titles = titles.collect::<Vec<_>>().join(", ");
                    (cover, format!("{} songs", songs.len()), titles)
                }
            },
            Music::Album(album) => (album.cover, album.name, album.artist),
            Music::Artist(artist) => {
                let summary = playback.catalog().read(cx).artist(&artist.id);
                let detail = summary.as_ref().map(ArtistSummary::detail);
                let cover = summary.and_then(|summary| {
                    let covers = playback.covers().read(cx);
                    covers.choose(summary.picture.as_ref(), summary.cover.as_ref())
                });
                (cover, artist.name, detail.unwrap_or_default())
            }
            Music::Playlist(id) => {
                let playlist = playback.playlists().read(cx).get(&id);
                let songs = playlist.and_then(|playlist| playlist.songs.as_deref());
                let cover = songs.and_then(first_cover);
                let detail = playlist.map(|playlist| count(playlist.count, "song"));
                let name = playlist.map(|playlist| playlist.name.clone());
                (cover, name.unwrap_or_default(), detail.unwrap_or_default())
            }
            Music::Genre(genre) => {
                let genres = playback.catalog().read(cx).genres();
                let mut genres = genres.into_iter().flatten();
                let summary = genres.find(|summary| summary.name == genre);
                let detail = summary.as_ref().map(GenreSummary::detail);
                let cover = summary.and_then(|summary| summary.cover);
                (cover, genre, detail.unwrap_or_default())
            }
            Music::Period(period) => {
                let songs = playback.catalog().read(cx).period_songs(period);
                (
                    first_cover(&songs),
                    period.title(),
                    count(songs.len(), "song"),
                )
            }
        };
        Self {
            covers: playback.covers().clone(),
            cover,
            title,
            detail,
            tall,
            grabbed,
        }
    }
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = if self.tall { ALBUM_COVER } else { SMALL_COVER };
        let cover = cover(&self.covers, self.cover.as_deref(), size, cx);
        let text = div()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.title.clone()),
            )
            .child(
                div()
                    .truncate()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.detail.clone()),
            );
        let card = div()
            .flex()
            .flex_none()
            .p_2()
            .rounded(px(8.))
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .text_sm()
            .shadow_lg();
        let card = if self.tall {
            card.flex_col().gap_2().child(cover).child(text.w(size))
        } else {
            card.w(ROW_WIDTH)
                .items_center()
                .gap_3()
                .child(cover)
                .child(text.flex_1())
        };
        div()
            .flex()
            .pl(self.grabbed.x + POINTER_GAP)
            .pt(self.grabbed.y + POINTER_GAP)
            .child(card)
    }
}

impl Music {
    pub fn unavailable(&self, playlists: &Entity<Playlists>, cx: &App) -> SharedString {
        if let Self::Playlist(id) = self
            && let Some(playlist) = playlists.read(cx).get(id)
            && playlist
                .songs
                .as_ref()
                .map_or(playlist.count, |songs| songs.len())
                == 0
        {
            return format!("“{}” is empty", playlist.name).into();
        }
        "Those songs haven't loaded yet".into()
    }

    pub fn songs(
        &self,
        catalog: &Entity<Catalog>,
        playlists: &Entity<Playlists>,
        cx: &App,
    ) -> Vec<Arc<Song>> {
        let catalog = catalog.read(cx);
        match self {
            Self::Songs(picked) => picked.songs(cx).to_vec(),
            Self::Album(album) => catalog.album_songs(&album.id).unwrap_or_default(),
            Self::Artist(artist) => catalog.artist_songs(artist),
            Self::Playlist(id) => {
                let playlist = playlists.read(cx).get(id);
                let songs = playlist.and_then(|playlist| playlist.songs.clone());
                songs.unwrap_or_default()
            }
            Self::Genre(genre) => catalog.genre_songs(genre),
            Self::Period(period) => catalog.period_songs(*period),
        }
    }
}

#[derive(Clone)]
pub enum DropTarget {
    Playlist(String),
    NewPlaylist,
}

impl DropTarget {
    fn receive(
        &self,
        music: Music,
        playback: &Entity<Playback>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let (Self::Playlist(target), Music::Playlist(dragged)) = (self, &music)
            && target == dragged
        {
            return;
        }
        let state = playback.read(cx);
        let songs = music.songs(state.catalog(), state.playlists(), cx);
        if songs.is_empty() {
            let reason = music.unavailable(state.playlists(), cx);
            window.push_notification(Notification::warning(reason), cx);
            return;
        }
        let playlists = playback.read(cx).playlists().clone();
        match self {
            Self::Playlist(id) => add_missing(&playlists, id, &songs, window, cx),
            Self::NewPlaylist => name_new(&playlists, songs, window, cx),
        }
    }
}

fn first_cover(songs: &[Arc<Song>]) -> Option<String> {
    songs.iter().find_map(|song| song.cover.clone())
}

pub fn draggable<T: Dragged>(
    element: Stateful<Div>,
    dragged: T,
    playback: &Entity<Playback>,
) -> Stateful<Div> {
    let playback = playback.clone();
    element.on_drag(dragged, move |dragged, grabbed, _, cx| {
        card(dragged.music(), grabbed, &playback, cx)
    })
}

pub fn card(
    music: Music,
    grabbed: Point<Pixels>,
    playback: &Entity<Playback>,
    cx: &mut App,
) -> Entity<impl Render + use<>> {
    cx.new(|cx| Preview::new(music, grabbed, playback, cx))
}

pub fn accepts<T: Dragged>(
    element: Div,
    target: &DropTarget,
    playback: &Entity<Playback>,
    color: Hsla,
) -> Div {
    let (target, playback) = (target.clone(), playback.clone());
    element
        .drag_over::<T>(move |style, _, _, _| style.bg(color.opacity(0.15)).border_color(color))
        .on_drop(move |dragged: &T, window, cx| {
            cx.stop_propagation();
            target.receive(dragged.music(), &playback, window, cx);
        })
}
