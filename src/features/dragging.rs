use std::sync::Arc;

use gpui_kit::{component::WindowExt as _, *};

use super::{
    playback::Playback,
    playlists::{add_missing, name_new},
};
use crate::{
    subsonic::{Album, Song},
    ui::drag_label,
};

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

impl Render for Music {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = match self {
            Self::Song(song) => &song.title,
            Self::Album(album) => &album.name,
        };
        drag_label(label.clone(), cx)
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

pub fn draggable(element: Stateful<Div>, music: Music) -> Stateful<Div> {
    element.on_drag(music, |music, _, _, cx| cx.new(|_| music.clone()))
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
