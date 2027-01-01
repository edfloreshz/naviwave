use gpui_kit::{
    assets::IconName,
    component::{Icon, tooltip::Tooltip},
    prelude::FluentBuilder as _,
    *,
};

use crate::{features::playback::Playback, server::Playlist};

const ICON_SIZE: Pixels = px(16.);
const REACH: Pixels = px(-4.);

pub fn playlist_icon(id: &str, group: SharedString, playback: &Entity<Playback>, cx: &App) -> Div {
    let playlists = playback.read(cx).playlists().read(cx);
    let playlist = playlists.get(id);
    let symbol = match playlist.is_some_and(Playlist::is_smart) {
        true => IconName::ListFilter,
        false => IconName::ListMusic,
    };
    let songs = playlist.and_then(|playlist| playlist.songs.as_ref());
    let label = format!("Play {}", playlist.map_or("", |playlist| &playlist.name));
    let playable = songs.is_some_and(|songs| !songs.is_empty());
    let icon = div()
        .size(ICON_SIZE)
        .child(Icon::new(symbol).size(ICON_SIZE));
    let (id, playback) = (id.to_owned(), playback.clone());
    div()
        .relative()
        .flex_none()
        .size(ICON_SIZE)
        .map(|area| match playable {
            true => area
                .child(icon.group_hover(group.clone(), |icon| icon.opacity(0.)))
                .child(
                    div()
                        .id("play-playlist")
                        .role(Role::Button)
                        .aria_label(label)
                        .absolute()
                        .inset(REACH)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .opacity(0.)
                        .group_hover(group, |button| button.opacity(1.))
                        .tooltip(|window, cx| Tooltip::new("Play").build(window, cx))
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            playback.update(cx, |playback, cx| playback.play_playlist(&id, cx));
                        })
                        .child(Icon::new(IconName::Play).size(ICON_SIZE)),
                ),
            false => area.child(icon),
        })
}
