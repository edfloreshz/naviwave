use std::sync::Arc;

use gpui_kit::{
    assets::IconName,
    component::{
        WindowExt as _,
        button::Button,
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    prelude::FluentBuilder as _,
    *,
};

use super::{Playlists, name_new};
use crate::subsonic::{PlaylistChange, Song};

pub fn add_button(
    button: Button,
    songs: Vec<Arc<Song>>,
    playlists: &Entity<Playlists>,
) -> impl IntoElement + use<> {
    let playlists = playlists.clone();
    button
        .icon(IconName::ListMusic)
        .tooltip("Add to playlist")
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, cx| {
            let new = {
                let (playlists, songs) = (playlists.clone(), songs.clone());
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
                let missing = playlist.missing(&songs);
                let playlists = playlists.clone();
                menu = menu.item(
                    PopupMenuItem::new(playlist.name.clone())
                        .when(missing.is_empty(), |item| {
                            item.icon(IconName::Check).disabled(true)
                        })
                        .on_click(move |_, window, cx| {
                            let added = PlaylistChange::Add(missing.clone());
                            playlists.update(cx, |playlists, cx| {
                                playlists.change(&playlist.id, added, cx);
                            });
                            let text = format!("Added to {}", playlist.name);
                            window.push_notification(text, cx);
                        }),
                );
            }
            menu
        })
}
