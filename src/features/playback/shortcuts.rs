use gpui_kit::*;

use super::Playback;
use crate::menu::{
    NextSong, PreviousSong, SetRepeat, SetSleep, SkipBackward, SkipForward, ToggleFavorite,
    ToggleMute, TogglePlayback, ToggleShuffle, VolumeDown, VolumeUp,
};

const VOLUME_STEP: f32 = 0.1;

pub fn playback_shortcuts(view: Div, playback: &Entity<Playback>) -> Div {
    view.on_action(on(playback, |playback, SetRepeat(repeat), _, cx| {
        playback.set_repeat(*repeat, cx);
    }))
    .on_action(on(playback, |playback, SetSleep(sleep), _, cx| {
        playback.set_sleep(*sleep, cx);
    }))
    .on_action(on(playback, |playback, _: &TogglePlayback, _, cx| {
        playback.toggle(cx);
    }))
    .on_action(on(playback, |playback, _: &NextSong, _, cx| {
        playback.skip(cx);
    }))
    .on_action(on(playback, |playback, _: &PreviousSong, _, cx| {
        playback.previous(cx);
    }))
    .on_action(on(playback, |playback, _: &SkipForward, _, cx| {
        playback.skip_forward(cx);
    }))
    .on_action(on(playback, |playback, _: &SkipBackward, _, cx| {
        playback.skip_backward(cx);
    }))
    .on_action(on(playback, |playback, _: &VolumeUp, window, cx| {
        playback.change_volume(VOLUME_STEP, window, cx);
    }))
    .on_action(on(playback, |playback, _: &VolumeDown, window, cx| {
        playback.change_volume(-VOLUME_STEP, window, cx);
    }))
    .on_action(on(playback, |playback, _: &ToggleMute, window, cx| {
        playback.toggle_mute(window, cx);
    }))
    .on_action(on(playback, |playback, _: &ToggleShuffle, _, cx| {
        playback.toggle_shuffle(cx);
    }))
    .on_action(on(playback, |playback, _: &ToggleFavorite, _, cx| {
        playback.toggle_favorite(cx);
    }))
}

pub fn on<A: Action>(
    playback: &Entity<Playback>,
    act: impl Fn(&mut Playback, &A, &mut Window, &mut Context<Playback>) + 'static,
) -> impl Fn(&A, &mut Window, &mut App) + 'static {
    let playback = playback.clone();
    move |action, window, cx| {
        playback.update(cx, |playback, cx| act(playback, action, window, cx));
    }
}
