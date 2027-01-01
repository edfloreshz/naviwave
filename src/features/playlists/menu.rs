use std::sync::Arc;

use gpui_kit::{
    assets::IconName,
    component::{
        WindowExt as _,
        button::Button,
        menu::{DropdownMenu as _, PopupMenu, PopupMenuItem},
    },
    prelude::FluentBuilder as _,
    *,
};

use super::{Playlists, name_new};
use crate::{
    server::{PlaylistChange, Song},
    ui::MenuButton as _,
};

pub fn add_button(
    button: Button,
    anchor: Anchor,
    songs: Vec<Arc<Song>>,
    playlists: &Entity<Playlists>,
) -> impl IntoElement + use<> {
    let playlists = playlists.clone();
    button
        .icon(IconName::ListMusic)
        .tooltip("Add to playlist")
        .opens_menu()
        .dropdown_menu_with_anchor(anchor, move |menu, _, cx| {
            add_items(menu, &songs, &playlists, cx)
        })
}

pub fn add_items(
    menu: PopupMenu,
    songs: &[Arc<Song>],
    playlists: &Entity<Playlists>,
    cx: &App,
) -> PopupMenu {
    let new = {
        let (playlists, songs) = (playlists.clone(), songs.to_vec());
        PopupMenuItem::new("New playlist…")
            .icon(IconName::Plus)
            .on_click(move |_, window, cx| {
                name_new(&playlists, songs.clone(), window, cx);
            })
    };
    let mut menu = menu.max_w(px(280.)).item(new);
    let editable: Vec<_> = playlists
        .read(cx)
        .all()
        .iter()
        .filter(|playlist| playlist.editable)
        .cloned()
        .collect();
    if !editable.is_empty() {
        menu = menu.separator();
    }
    for playlist in editable {
        let missing = playlist.missing(songs);
        let playlists = playlists.clone();
        menu = menu.item(
            PopupMenuItem::new(playlist.name.clone())
                .when(missing.is_empty(), |item| {
                    item.icon(IconName::Check).disabled(true)
                })
                .on_click(move |_, window, cx| {
                    add_missing(&playlists, &playlist.id, &missing, window, cx);
                }),
        );
    }
    menu
}

pub fn add_missing(
    playlists: &Entity<Playlists>,
    id: &str,
    songs: &[Arc<Song>],
    window: &mut Window,
    cx: &mut App,
) {
    let Some(playlist) = playlists.read(cx).get(id) else {
        return;
    };
    let missing = playlist.missing(songs);
    let text = match missing.len() {
        0 => format!("Already in {}", playlist.name),
        1 => format!("Added to {}", playlist.name),
        count => format!("Added {count} songs to {}", playlist.name),
    };
    if !missing.is_empty() {
        playlists.update(cx, |playlists, cx| {
            playlists.change(id, PlaylistChange::Add(missing), cx);
        });
    }
    window.push_notification(text, cx);
}
