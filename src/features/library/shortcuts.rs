use gpui_kit::{component::input::SelectAll, *};

use super::Library;
use crate::{
    features::{
        playback::{Panel, on, playback_shortcuts},
        playlists::{name_new, new_smart},
        selection::{Command, SongList as _},
    },
    menu::{
        self, Back, CollapseLyrics, ExpandLyrics, FilterPage, NewPlaylist, NewSmartPlaylist,
        OpenSettings, PlaySelected, Search, SelectSong, Show, ToggleLyrics, ToggleMiniPlayer,
        ToggleQueue,
    },
};

impl Library {
    pub fn with_shortcuts(&self, view: Div, cx: &mut Context<Self>) -> Div {
        playback_shortcuts(view, &self.playback)
            .key_context(menu::LIBRARY)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, Show(section), window, cx| {
                this.show(*section, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| this.open_settings(cx)))
            .on_action(cx.listener(|this, _: &Back, _, cx| this.back(cx)))
            .on_action(cx.listener(|this, _: &NewPlaylist, window, cx| {
                name_new(&this.playlists, Vec::new(), window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewSmartPlaylist, window, cx| {
                new_smart(&this.playlists, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CollapseLyrics, _, cx| {
                if this.playback.read(cx).is_expanded() {
                    this.collapse_lyrics(cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &Search, window, cx| {
                this.collapse_lyrics(cx);
                this.search.update(cx, |search, cx| {
                    search.focus(window, cx);
                    search.select_all(window, cx);
                });
            }))
            .on_action(cx.listener(|this, _: &FilterPage, window, cx| {
                this.collapse_lyrics(cx);
                this.current().filter.clone().update(cx, |filter, cx| {
                    filter.focus(window, cx);
                    filter.select_all(window, cx);
                });
            }))
            .on_action(
                cx.listener(|this, SelectSong { down, extend }, window, cx| {
                    let (down, extend) = (*down, *extend);
                    this.command(Command::Step { down, extend }, window, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &SelectAll, window, cx| {
                this.command(Command::All, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PlaySelected, window, cx| {
                this.command(Command::Play, window, cx);
            }))
            .on_action(on(&self.playback, |playback, _: &ToggleQueue, _, cx| {
                playback.toggle_panel(Panel::Queue, cx);
            }))
            .on_action(on(&self.playback, |playback, _: &ToggleLyrics, _, cx| {
                playback.toggle_panel(Panel::Lyrics, cx);
            }))
            .on_action(on(
                &self.playback,
                |playback, _: &ToggleMiniPlayer, _, cx| {
                    playback.toggle_mini_player(cx);
                },
            ))
            .on_action(on(&self.playback, |playback, _: &ExpandLyrics, _, cx| {
                if playback.is_expanded() {
                    playback.collapse_lyrics(cx);
                } else {
                    playback.expand_lyrics(cx);
                }
            }))
    }

    fn command(&self, command: Command, window: &Window, cx: &mut Context<Self>) {
        if self.playback.read(cx).is_expanded() {
            return cx.propagate();
        }
        let done = if self.playback.read(cx).is_queue_focused(window) {
            self.playback
                .update(cx, |playback, cx| playback.command(command, cx))
        } else {
            self.focus.is_focused(window) && self.current().page.command(command, cx)
        };
        if !done {
            cx.propagate();
        }
    }

    pub fn update_menu(&mut self, cx: &mut Context<Self>) {
        if self.hidden {
            return;
        }
        let status = self.playback.read(cx).status(cx);
        if self.menu != Some(status) {
            self.menu = Some(status);
            cx.defer(move |cx| menu::show(status, cx));
        }
    }
}
