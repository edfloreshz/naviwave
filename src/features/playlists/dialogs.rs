use std::{cell::Cell, sync::Arc};

use gpui_kit::{
    component::{
        WindowExt as _,
        button::{Button, ButtonVariant, ButtonVariants as _},
        dialog::{Confirm, DialogButtonProps, DialogFooter},
        input::{Input, InputState},
    },
    *,
};

use super::Playlists;
use crate::server::{Playlist, PlaylistChange, Song};

pub fn name_new(
    playlists: &Entity<Playlists>,
    songs: Vec<Arc<Song>>,
    window: &mut Window,
    cx: &mut App,
) {
    let playlists = playlists.clone();
    let open = songs.is_empty();
    ask_name("New playlist", "Create", "", window, cx, move |name, cx| {
        playlists.update(cx, |playlists, cx| {
            playlists.create(name, songs.clone(), open, cx);
        });
    });
}

pub fn rename(
    playlists: &Entity<Playlists>,
    playlist: &Playlist,
    window: &mut Window,
    cx: &mut App,
) {
    let playlists = playlists.clone();
    let id = playlist.id.clone();
    let old = playlist.name.clone();
    ask_name(
        "Rename playlist",
        "Rename",
        &playlist.name,
        window,
        cx,
        move |name, cx| {
            if name != old {
                playlists.update(cx, |playlists, cx| {
                    playlists.change(&id, PlaylistChange::Rename(name), cx);
                });
            }
        },
    );
}

pub fn confirm_delete(
    playlists: &Entity<Playlists>,
    playlist: &Playlist,
    window: &mut Window,
    cx: &mut App,
) {
    let playlists = playlists.clone();
    let id = playlist.id.clone();
    let title = SharedString::from(format!("Delete “{}”?", playlist.name));
    let detail = match playlist.is_smart() {
        true => "The songs stay in your library.",
        false => "It will be deleted from your server. The songs stay in your library.",
    };
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let playlists = playlists.clone();
        let id = id.clone();
        dialog
            .title(title.clone())
            .description(detail)
            .button_props(
                DialogButtonProps::default()
                    .ok_text("Delete")
                    .ok_variant(ButtonVariant::Danger)
                    .show_cancel(true),
            )
            .on_ok(move |_, _, cx| {
                playlists.update(cx, |playlists, cx| {
                    playlists.change(&id, PlaylistChange::Delete, cx);
                });
                true
            })
    });
}

fn ask_name(
    title: &'static str,
    action: &'static str,
    name: &str,
    window: &mut Window,
    cx: &mut App,
    save: impl Fn(String, &mut App) + Clone + 'static,
) {
    let input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("Name")
            .default_value(name.to_owned())
    });
    let opening = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if opening.replace(false) {
            input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        }
        let save = save.clone();
        let typed = input.clone();
        dialog
            .title(title)
            .w(px(380.))
            .child(Input::new(&input).aria_label("Name"))
            .footer(
                DialogFooter::new()
                    .child(
                        Button::new("cancel")
                            .label("Cancel")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(Button::new("save").label(action).primary().on_click(
                        |_, window, cx| {
                            window.dispatch_action(Box::new(Confirm { secondary: false }), cx);
                        },
                    )),
            )
            .on_ok(move |_, _, cx| {
                let name = typed.read(cx).value().trim().to_owned();
                if name.is_empty() {
                    return false;
                }
                save(name, cx);
                true
            })
    });
}
