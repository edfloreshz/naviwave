use std::sync::Arc;

use gpui_kit::{
    component::{ActiveTheme as _, WindowExt as _},
    *,
};

use super::{
    catalog::ArtistSummary,
    covers::{Covers, cover},
    playback::Playback,
    playlists::{add_missing, name_new},
    selection::Picked,
};
use crate::{
    subsonic::{Album, Artist, Song},
    ui::SMALL_COVER,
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
                    let cover = songs.iter().find_map(|song| song.cover.clone());
                    let titles = songs.iter().take(NAMED).map(|song| song.title.as_str());
                    let titles = titles.collect::<Vec<_>>().join(", ");
                    (cover, format!("{} songs", songs.len()), titles)
                }
            },
            Music::Album(album) => (album.cover, album.name, album.artist),
            Music::Artist(artist) => {
                let summary = playback.catalog().read(cx).artist(&artist.id);
                let detail = summary.as_ref().map(ArtistSummary::detail);
                let cover = summary.and_then(|summary| summary.cover);
                (cover, artist.name, detail.unwrap_or_default())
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
    fn songs(&self, playback: &Entity<Playback>, cx: &App) -> Vec<Arc<Song>> {
        let catalog = playback.read(cx).catalog().read(cx);
        match self {
            Self::Songs(picked) => picked.songs(cx).to_vec(),
            Self::Album(album) => catalog.album_songs(&album.id).unwrap_or_default(),
            Self::Artist(artist) => catalog.artist_songs(artist),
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
        let songs = music.songs(playback, cx);
        if songs.is_empty() {
            window.push_notification("Those songs haven't loaded yet", cx);
            return;
        }
        let playlists = playback.read(cx).playlists().clone();
        match self {
            Self::Playlist(id) => add_missing(&playlists, id, &songs, window, cx),
            Self::NewPlaylist => name_new(&playlists, songs, window, cx),
        }
    }
}

pub fn draggable<T: Dragged>(
    element: Stateful<Div>,
    dragged: T,
    playback: &Entity<Playback>,
) -> Stateful<Div> {
    let playback = playback.clone();
    element.on_drag(dragged, move |dragged, grabbed, _, cx| {
        cx.new(|cx| Preview::new(dragged.music(), grabbed, &playback, cx))
    })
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
