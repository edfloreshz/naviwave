use gpui_kit::{component::input::SelectAll, *};

use super::Library;
use crate::{
    features::{
        playback::{Panel, Playback},
        playlists::name_new,
        selection::{Command, SongList as _},
    },
    menu::{
        self, Back, FilterPage, NewPlaylist, NextSong, OpenSettings, PlaySelected, PreviousSong,
        Search, SelectSong, SetRepeat, Show, SkipBackward, SkipForward, ToggleFavourite,
        ToggleLyrics, ToggleMute, TogglePlayback, ToggleQueue, ToggleShuffle, VolumeDown, VolumeUp,
    },
};

const VOLUME_STEP: f32 = 0.1;

impl Library {
    pub fn with_shortcuts(&self, view: Div, cx: &mut Context<Self>) -> Div {
        view.key_context(menu::LIBRARY)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, Show(section), window, cx| {
                this.show(*section, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| this.open_settings(cx)))
            .on_action(cx.listener(|this, _: &Back, _, cx| this.back(cx)))
            .on_action(cx.listener(|this, _: &NewPlaylist, window, cx| {
                name_new(&this.playlists, Vec::new(), window, cx);
            }))
            .on_action(cx.listener(|this, _: &Search, window, cx| {
                this.search.update(cx, |search, cx| {
                    search.focus(window, cx);
                    search.select_all(window, cx);
                });
            }))
            .on_action(cx.listener(|this, _: &FilterPage, window, cx| {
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
            .on_action(self.playback(|playback, SetRepeat(repeat), _, cx| {
                playback.set_repeat(*repeat, cx);
            }))
            .on_action(self.playback(|playback, _: &ToggleQueue, _, cx| {
                playback.toggle_panel(Panel::Queue, cx);
            }))
            .on_action(self.playback(|playback, _: &ToggleLyrics, _, cx| {
                playback.toggle_panel(Panel::Lyrics, cx);
            }))
            .on_action(self.playback(|playback, _: &TogglePlayback, _, cx| playback.toggle(cx)))
            .on_action(self.playback(|playback, _: &NextSong, _, cx| playback.skip(cx)))
            .on_action(self.playback(|playback, _: &PreviousSong, _, cx| playback.previous(cx)))
            .on_action(self.playback(|playback, _: &SkipForward, _, cx| playback.skip_forward(cx)))
            .on_action(self.playback(|playback, _: &SkipBackward, _, cx| {
                playback.skip_backward(cx);
            }))
            .on_action(self.playback(|playback, _: &VolumeUp, window, cx| {
                playback.change_volume(VOLUME_STEP, window, cx);
            }))
            .on_action(self.playback(|playback, _: &VolumeDown, window, cx| {
                playback.change_volume(-VOLUME_STEP, window, cx);
            }))
            .on_action(self.playback(|playback, _: &ToggleMute, window, cx| {
                playback.toggle_mute(window, cx);
            }))
            .on_action(self.playback(|playback, _: &ToggleShuffle, _, cx| {
                playback.toggle_shuffle(cx);
            }))
            .on_action(self.playback(|playback, _: &ToggleFavourite, _, cx| {
                playback.toggle_favourite(cx);
            }))
    }

    fn command(&self, command: Command, window: &Window, cx: &mut Context<Self>) {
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
        let status = self.playback.read(cx).status(cx);
        if self.menu != Some(status) {
            self.menu = Some(status);
            cx.defer(move |cx| menu::show(status, cx));
        }
    }

    fn playback<A: Action>(
        &self,
        act: impl Fn(&mut Playback, &A, &mut Window, &mut Context<Playback>) + 'static,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        let playback = self.playback.clone();
        move |action, window, cx| {
            playback.update(cx, |playback, cx| act(playback, action, window, cx));
        }
    }
}
