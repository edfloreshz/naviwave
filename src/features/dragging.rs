use std::sync::Arc;

use gpui_kit::{
    component::{ActiveTheme as _, WindowExt as _},
    *,
};

use super::{
    covers::{Covers, cover},
    playback::Playback,
    playlists::{add_missing, name_new},
};
use crate::{
    subsonic::{Album, Song},
    ui::SMALL_COVER,
};

const ALBUM_COVER: Pixels = px(88.);
const SONG_WIDTH: Pixels = px(230.);
const POINTER_GAP: Pixels = px(12.);

#[derive(Clone)]
pub enum Music {
    Song(Arc<Song>),
    Album(Album),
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
    music: Music,
    covers: Entity<Covers>,
    grabbed: Point<Pixels>,
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (id, title, artist, size) = match &self.music {
            Music::Song(song) => (&song.cover, &song.title, &song.artist, SMALL_COVER),
            Music::Album(album) => (&album.cover, &album.name, &album.artist, ALBUM_COVER),
        };
        let cover = cover(&self.covers, id.as_deref(), size, cx);
        let text = div()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(title.clone()),
            )
            .child(
                div()
                    .truncate()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(artist.clone()),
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
        let card = match &self.music {
            Music::Song(_) => card
                .w(SONG_WIDTH)
                .items_center()
                .gap_3()
                .child(cover)
                .child(text.flex_1()),
            Music::Album(_) => card.flex_col().gap_2().child(cover).child(text.w(size)),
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
        match self {
            Self::Song(song) => vec![song.clone()],
            Self::Album(album) => {
                let catalog = playback.read(cx).catalog().read(cx);
                catalog.album_songs(&album.id).unwrap_or_default()
            }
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
            window.push_notification("The songs on this album haven't loaded yet", cx);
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
    covers: &Entity<Covers>,
) -> Stateful<Div> {
    let covers = covers.clone();
    element.on_drag(dragged, move |dragged, grabbed, _, cx| {
        cx.new(|_| Preview {
            music: dragged.music(),
            covers: covers.clone(),
            grabbed,
        })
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
