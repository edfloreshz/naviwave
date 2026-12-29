use std::time::Duration;

use gpui_kit::{component::slider::SliderValue, *};

use super::{Panel, Playback, VolumeChanged, queue::Repeat};
use crate::subsonic::Favourite;

const SKIP: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Status {
    pub playing: bool,
    pub shuffled: bool,
    pub repeat: Repeat,
    pub panel: Option<Panel>,
    pub starred: bool,
}

impl Playback {
    pub fn status(&self, cx: &App) -> Status {
        let starred = self
            .current_favourite()
            .is_some_and(|song| self.favourites.read(cx).contains(&song));
        Status {
            playing: self.is_playing(),
            shuffled: self.queue.is_shuffled(),
            repeat: self.repeat,
            panel: self.panel,
            starred,
        }
    }

    pub fn toggle_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        self.panel = (self.panel != Some(panel)).then_some(panel);
        match self.panel {
            Some(Panel::Queue) => {
                if let Some(index) = self.queue.position() {
                    self.queue_scroll.scroll_to_item(index, ScrollStrategy::Top);
                }
            }
            Some(Panel::Lyrics) => self.follow_lyrics(cx),
            None => {}
        }
        cx.notify();
    }

    pub fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        self.set_shuffled(!self.queue.is_shuffled(), cx);
    }

    pub fn toggle_favourite(&mut self, cx: &mut Context<Self>) {
        if let Some(song) = self.current_favourite() {
            self.favourites
                .update(cx, |favourites, cx| favourites.toggle(&song, cx));
        }
    }

    pub fn skip_forward(&mut self, cx: &mut Context<Self>) {
        self.seek(self.position() + SKIP, cx);
    }

    pub fn skip_backward(&mut self, cx: &mut Context<Self>) {
        self.seek(self.position().saturating_sub(SKIP), cx);
    }

    pub fn change_volume(&mut self, by: f32, window: &mut Window, cx: &mut Context<Self>) {
        let volume = (self.volume.read(cx).value().end() + by).clamp(0., 1.);
        self.volume.update(cx, |slider, cx| {
            slider.set_value(SliderValue::Single(volume), window, cx);
        });
        self.player.set_volume(volume);
        cx.emit(VolumeChanged(volume));
    }

    fn current_favourite(&self) -> Option<Favourite> {
        let entry = self.queue.current()?;
        Some(Favourite::Song(entry.song.clone()))
    }
}
