use std::{rc::Rc, sync::Arc};

use gpui_kit::{
    assets::IconName,
    component::{
        Icon,
        menu::{PopupMenu, PopupMenuItem},
    },
    *,
};

use super::{
    artists::OpenArtist,
    downloads::{Target, download_item},
    dragging::Music,
    playback::{GoToAlbum, Playback},
    playlists::{add_items, confirm_delete, edit_smart, rename},
    rating::rate_submenu,
    selection::SongList,
    song_info,
};
use crate::server::{Album, Artist, Favorite, Rated, Song};

pub type Removal = (&'static str, Rc<dyn Fn(&mut App)>);

pub fn song_menu<L: SongList>(
    row: usize,
    list: Entity<L>,
    playback: Entity<Playback>,
    removal: Option<Removal>,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu {
    move |menu, window, cx| {
        let songs = list.update(cx, |list, cx| {
            list.select_for_menu(row, cx);
            list.target_songs(row, cx)
        });
        let rated = songs.iter().cloned().map(Rated::Song).collect();
        let stars = songs.iter().cloned().map(Favorite::Song).collect();
        let single = match songs.as_slice() {
            [song] => Some(song.clone()),
            _ => None,
        };
        let menu = queue_items(menu, &songs, &playback);
        let menu = download_songs(menu, &songs, &playback, cx);
        let menu = add_submenu(menu, songs, &playback, window, cx).separator();
        let menu = match single.as_ref().and_then(|song| song.album_id.clone()) {
            Some(album) => {
                let playback = playback.clone();
                menu.item(
                    PopupMenuItem::new("Go to album")
                        .icon(IconName::DiscAlbum)
                        .on_click(move |_, _, cx| {
                            playback.update(cx, |_, cx| cx.emit(GoToAlbum(album.clone())));
                        }),
                )
            }
            None => menu,
        };
        let menu = match &single {
            Some(song) => artist_items(menu, &song.artists, &playback).separator(),
            None => menu,
        };
        let menu = star_item(menu, stars, &playback, cx);
        let catalog = playback.read(cx).catalog().clone();
        let menu = rate_submenu(menu, rated, &catalog, window, cx);
        let menu = match single {
            Some(song) => {
                let playback = playback.clone();
                menu.item(
                    PopupMenuItem::new("Get info")
                        .icon(IconName::Info)
                        .on_click(move |_, window, cx| {
                            song_info::show(song.clone(), &playback, window, cx);
                        }),
                )
            }
            None => menu,
        };
        match removal.clone() {
            Some((label, remove)) => menu.separator().item(
                PopupMenuItem::new(label)
                    .icon(IconName::X)
                    .on_click(move |_, _, cx| remove(cx)),
            ),
            None => menu,
        }
    }
}

pub fn album_menu(
    album: Album,
    playback: Entity<Playback>,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu {
    move |menu, window, cx| {
        let catalog = playback.read(cx).catalog().read(cx);
        let songs = catalog.album_songs(&album.id).unwrap_or_default();
        let menu = play_items(menu, &songs, &playback);
        let menu = queue_items(menu, &songs, &playback);
        let menu = download_songs(menu, &songs, &playback, cx);
        let menu = add_submenu(menu, songs, &playback, window, cx).separator();
        let menu = artist_items(menu, &album.artists, &playback).separator();
        let menu = star_item(menu, vec![Favorite::Album(album.clone())], &playback, cx);
        let catalog = playback.read(cx).catalog().clone();
        rate_submenu(
            menu,
            vec![Rated::Album(album.clone())],
            &catalog,
            window,
            cx,
        )
    }
}

pub fn music_menu(
    music: Music,
    playback: Entity<Playback>,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu {
    move |menu, window, cx| {
        let state = playback.read(cx);
        let songs = music.songs(state.catalog(), state.playlists(), cx);
        let menu = play_items(menu, &songs, &playback);
        let menu = queue_items(menu, &songs, &playback);
        let menu = download_songs(menu, &songs, &playback, cx);
        add_submenu(menu, songs, &playback, window, cx)
    }
}

pub fn playlist_menu(
    id: String,
    playback: Entity<Playback>,
) -> impl Fn(PopupMenu, &mut Window, &mut App) -> PopupMenu {
    move |menu, _, cx| {
        let playlists = playback.read(cx).playlists().clone();
        let Some(playlist) = playlists.read(cx).get(&id).cloned() else {
            return menu;
        };
        let songs = playlist.songs.clone().unwrap_or_default();
        let menu = play_items(menu, &songs, &playback);
        let menu = queue_items(menu, &songs, &playback);
        let downloads = playback.read(cx).downloads();
        let menu = download_item(menu, Target::Playlist(id.clone()), downloads, cx);
        if !playlist.editable && !playlist.is_smart() {
            return menu;
        }
        let (renamed, deleted) = (playlist.clone(), playlist);
        let deletes = playlists.clone();
        let edit = match renamed.is_smart() {
            true => PopupMenuItem::new("Edit…").on_click(move |_, window, cx| {
                edit_smart(&playlists, &renamed.id, window, cx);
            }),
            false => PopupMenuItem::new("Rename…")
                .on_click(move |_, window, cx| rename(&playlists, &renamed, window, cx)),
        };
        let edit = edit.icon(IconName::Pencil);
        menu.separator().item(edit).item(
            PopupMenuItem::new("Delete…")
                .icon(IconName::Trash)
                .danger()
                .on_click(move |_, window, cx| confirm_delete(&deletes, &deleted, window, cx)),
        )
    }
}

fn play_items(menu: PopupMenu, songs: &[Arc<Song>], playback: &Entity<Playback>) -> PopupMenu {
    menu.item(songs_item(
        "Play",
        IconName::Play,
        songs,
        playback,
        |it, songs, cx| it.play_all(songs, None, cx),
    ))
    .item(songs_item(
        "Shuffle",
        IconName::Shuffle,
        songs,
        playback,
        |it, songs, cx| it.shuffle_all(songs, cx),
    ))
}

fn queue_items(menu: PopupMenu, songs: &[Arc<Song>], playback: &Entity<Playback>) -> PopupMenu {
    menu.item(songs_item(
        "Play next",
        IconName::ListStart,
        songs,
        playback,
        |it, songs, cx| it.play_next(songs, cx),
    ))
    .item(songs_item(
        "Add to queue",
        IconName::ListPlus,
        songs,
        playback,
        |it, songs, cx| it.enqueue(songs, cx),
    ))
}

fn download_songs(
    menu: PopupMenu,
    songs: &[Arc<Song>],
    playback: &Entity<Playback>,
    cx: &App,
) -> PopupMenu {
    let downloads = playback.read(cx).downloads();
    download_item(menu, Target::Songs(songs.to_vec()), downloads, cx)
}

fn songs_item(
    label: &'static str,
    icon: IconName,
    songs: &[Arc<Song>],
    playback: &Entity<Playback>,
    act: impl Fn(&mut Playback, &[Arc<Song>], &mut Context<Playback>) + 'static,
) -> PopupMenuItem {
    let (songs, playback) = (songs.to_vec(), playback.clone());
    PopupMenuItem::new(label)
        .icon(icon)
        .disabled(songs.is_empty())
        .on_click(move |_, _, cx| playback.update(cx, |playback, cx| act(playback, &songs, cx)))
}

fn add_submenu(
    menu: PopupMenu,
    songs: Vec<Arc<Song>>,
    playback: &Entity<Playback>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    if songs.is_empty() {
        return menu;
    }
    let playlists = playback.read(cx).playlists().clone();
    let icon = Some(Icon::new(IconName::ListMusic));
    menu.submenu_with_icon(icon, "Add to playlist", window, cx, move |menu, _, cx| {
        add_items(menu, &songs, &playlists, cx)
    })
}

fn artist_items(menu: PopupMenu, artists: &[Artist], playback: &Entity<Playback>) -> PopupMenu {
    artists.iter().fold(menu, |menu, artist| {
        let label = match artists {
            [_] => "Go to artist".to_owned(),
            _ => format!("Go to {}", artist.name),
        };
        let (artist, playback) = (artist.clone(), playback.clone());
        menu.item(
            PopupMenuItem::new(label)
                .icon(IconName::MicVocal)
                .on_click(move |_, _, cx| {
                    playback.update(cx, |_, cx| cx.emit(OpenArtist(artist.clone())));
                }),
        )
    })
}

fn star_item(
    menu: PopupMenu,
    items: Vec<Favorite>,
    playback: &Entity<Playback>,
    cx: &App,
) -> PopupMenu {
    let favorites = playback.read(cx).favorites().clone();
    let starred = items.iter().all(|item| favorites.read(cx).contains(item));
    let (icon, label) = if starred {
        (IconName::HeartOff, "Remove from favorites")
    } else {
        (IconName::Heart, "Add to favorites")
    };
    menu.item(
        PopupMenuItem::new(label)
            .icon(icon)
            .on_click(move |_, _, cx| {
                favorites.update(cx, |favorites, cx| favorites.set(&items, !starred, cx));
            }),
    )
}
