use std::time::{Duration, Instant};

use gpui_kit::{
    assets::IconName,
    component::{
        Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    *,
};

use super::Playback;
use crate::ui::count;

const FADE: Duration = Duration::from_secs(10);
const MINUTE: u64 = 60;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sleep {
    After { minutes: u64 },
    EndOfSong,
}

pub struct SleepTimer {
    sleep: Sleep,
    since: Instant,
}

impl Sleep {
    pub const ALL: [Self; 6] = [
        Self::After { minutes: 15 },
        Self::After { minutes: 30 },
        Self::After { minutes: 45 },
        Self::After { minutes: 60 },
        Self::After { minutes: 120 },
        Self::EndOfSong,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::After { minutes: 15 } => "15 Minutes",
            Self::After { minutes: 30 } => "30 Minutes",
            Self::After { minutes: 45 } => "45 Minutes",
            Self::After { minutes: 60 } => "1 Hour",
            Self::After { .. } => "2 Hours",
            Self::EndOfSong => "End of Song",
        }
    }
}

impl SleepTimer {
    fn left(&self) -> Option<Duration> {
        match self.sleep {
            Sleep::After { minutes } => {
                let length = Duration::from_secs(minutes * MINUTE);
                Some(length.saturating_sub(self.since.elapsed()))
            }
            Sleep::EndOfSong => None,
        }
    }

    fn describe(&self) -> String {
        match self.left().map(|left| left.as_secs()) {
            Some(left) if left < MINUTE => "Stops in less than a minute".to_owned(),
            Some(left) => {
                let minutes = left.div_ceil(MINUTE) as usize;
                format!("Stops in {}", count(minutes, "minute"))
            }
            None => "Stops after this song".to_owned(),
        }
    }
}

impl Playback {
    pub fn sleep(&self) -> Option<Sleep> {
        self.sleep.as_ref().map(|timer| timer.sleep)
    }

    pub fn set_sleep(&mut self, sleep: Option<Sleep>, cx: &mut Context<Self>) {
        self.sleep = sleep.map(|sleep| SleepTimer {
            sleep,
            since: Instant::now(),
        });
        self.fade_volume(1., cx);
        self.check_next(cx);
        cx.notify();
    }

    pub(super) fn stops_after_song(&self) -> bool {
        self.sleep() == Some(Sleep::EndOfSong)
    }

    pub(super) fn check_sleep(&mut self, cx: &mut Context<Self>) {
        let Some(left) = self.sleep.as_ref().and_then(SleepTimer::left) else {
            return;
        };
        if left.is_zero() {
            if self.is_opening() {
                self.hold(true);
            } else {
                self.player.set_paused(true);
            }
            self.set_sleep(None, cx);
        } else if left < FADE {
            self.fade_volume(left.as_secs_f32() / FADE.as_secs_f32(), cx);
        }
    }

    pub(super) fn sleep_after_song(&mut self, cx: &mut Context<Self>) {
        self.sleep = None;
        match self.upcoming(cx).map(|entry| entry.id) {
            Some(id) => {
                self.stop();
                self.edit_queue(cx, |queue| queue.select(id));
            }
            None => self.finish_queue(cx),
        }
    }

    fn fade_volume(&self, by: f32, cx: &App) {
        let volume = self.volume.read(cx).value().end();
        self.player.set_volume(volume * by);
    }

    pub(super) fn sleep_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tooltip = match &self.sleep {
            Some(timer) => timer.describe(),
            None => "Sleep timer".to_owned(),
        };
        let playback = cx.entity();
        Button::new("sleep")
            .icon(IconName::Moon)
            .ghost()
            .small()
            .selected(self.sleep.is_some())
            .accessibility_label("Sleep timer")
            .tooltip(tooltip)
            .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _, cx| {
                let timer = &playback.read(cx).sleep;
                let current = timer.as_ref().map(|timer| timer.sleep);
                let title = match timer {
                    Some(timer) => timer.describe(),
                    None => "Stop playing after".to_owned(),
                };
                let item = |title: &'static str, sleep| {
                    let playback = playback.clone();
                    PopupMenuItem::new(title)
                        .checked(current == sleep)
                        .on_click(move |_, _, cx| {
                            playback.update(cx, |playback, cx| playback.set_sleep(sleep, cx));
                        })
                };
                let menu = menu.label(title).item(item("Off", None)).separator();
                Sleep::ALL.into_iter().fold(menu, |menu, sleep| {
                    menu.item(item(sleep.title(), Some(sleep)))
                })
            })
    }
}
