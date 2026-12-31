use std::time::{Duration, Instant};

use gpui_kit::{
    component::{
        Sizable as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        notification::Notification,
    },
    *,
};
use serde::{Deserialize, Serialize};

use super::Playback;
use crate::{server::PlayQueue, store};

const SONGS: usize = 200;
const CHECK_EVERY: Duration = Duration::from_secs(30);
const SEND_CHANGES_EVERY: Duration = Duration::from_secs(2);
const SEND_POSITION_EVERY: Duration = Duration::from_secs(30);
const NEAR: Duration = Duration::from_secs(5);

struct Offer;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Point {
    song: Option<String>,
    position: Duration,
}

#[derive(Default)]
pub struct QueueSync {
    enabled: bool,
    started: bool,
    edited: bool,
    failed: bool,
    offered: Option<Point>,
    sent: Option<Point>,
    sent_at: Option<Instant>,
    checked_at: Option<Instant>,
    checking: Option<Task<()>>,
    sending: Option<Task<()>>,
}

impl Point {
    fn is_near(&self, other: &Self) -> bool {
        self.song == other.song && self.position.abs_diff(other.position) < NEAR
    }
}

impl Playback {
    pub(super) fn set_queue_sync(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let enabled = enabled && self.backend.syncs_queue();
        if self.sync.enabled == enabled {
            return;
        }
        self.sync = QueueSync {
            enabled,
            sent: self
                .folder
                .as_deref()
                .and_then(|folder| store::load(folder, store::SYNC)),
            ..Default::default()
        };
        if enabled {
            self.check_queue(cx);
        } else {
            self.hide_offer(cx);
        }
    }

    pub(super) fn check_queue(&mut self, cx: &mut Context<Self>) {
        let recent = self
            .sync
            .checked_at
            .is_some_and(|at| at.elapsed() < CHECK_EVERY);
        if !self.sync.enabled || self.sync.checking.is_some() || recent || self.is_playing() {
            return;
        }
        let found = self.backend.play_queue();
        self.sync.checking = Some(cx.spawn(async move |this, cx| {
            let found = found.await;
            this.update(cx, |this, cx| {
                this.sync.checking = None;
                if let Ok(found) = found {
                    this.sync.checked_at = Some(Instant::now());
                    if let Some(queue) = found {
                        this.consider(queue, cx);
                    }
                }
            })
            .ok();
        }));
    }

    fn consider(&mut self, queue: PlayQueue, cx: &mut Context<Self>) {
        let Some(song) = queue.songs.get(queue.current) else {
            return;
        };
        let found = Point {
            song: Some(song.id.clone()),
            position: queue.position,
        };
        let known = [&self.sync.sent, &self.sync.offered, &Some(self.point())];
        let known = known.into_iter().flatten().any(|it| it.is_near(&found));
        if known || self.is_playing() {
            return;
        }
        self.sync.started = false;
        self.sync.offered = Some(found);
        self.offer(queue, cx);
    }

    fn offer(&self, queue: PlayQueue, cx: &mut Context<Self>) {
        let song = &queue.songs[queue.current];
        let place = match queue.app.as_str() {
            "" | "naviwave" => "on another device".to_owned(),
            app => format!("in {app}"),
        };
        let message = format!(
            "{} by {} was playing {place}.",
            song.title.trim(),
            song.artist
        );
        let playback = cx.weak_entity();
        let window = self.window;
        let notification = Notification::new()
            .id::<Offer>()
            .title("Pick up where you left off?")
            .message(message)
            .autohide(false)
            .action(move |_, _, cx| {
                let (playback, queue) = (playback.clone(), queue.clone());
                Button::new("continue-queue")
                    .label("Continue")
                    .primary()
                    .small()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.dismiss(window, cx);
                        playback
                            .update(cx, |playback, cx| playback.continue_queue(&queue, cx))
                            .ok();
                    }))
            });
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| {
                    window.push_notification(notification, cx);
                })
                .ok();
        });
    }

    fn hide_offer(&self, cx: &mut Context<Self>) {
        let window = self.window;
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| window.remove_notification::<Offer>(cx))
                .ok();
        });
    }

    fn continue_queue(&mut self, queue: &PlayQueue, cx: &mut Context<Self>) {
        let Some(song) = queue.songs.get(queue.current) else {
            return;
        };
        let start = match queue.position < song.duration {
            true => queue.position,
            false => Duration::ZERO,
        };
        self.unsaved = true;
        self.autoplay.reset();
        if let Some(id) = self.queue.restore(&queue.songs, queue.current) {
            self.play_from(id, start, cx);
            self.scroll_to_current();
        }
    }

    pub(super) fn send_queue(&mut self, cx: &mut Context<Self>) {
        if !self.sync.enabled || self.sync.checking.is_some() {
            return;
        }
        let playing = self.is_playing();
        if !self.sync.started {
            if !playing {
                return;
            }
            self.sync.started = true;
            self.sync.edited = true;
            if self.sync.offered.is_some() {
                self.hide_offer(cx);
            }
        }
        self.sync.edited |= self.unsaved;
        let point = self.point();
        let sent = self.sync.sent.as_ref();
        let changed = self.sync.edited || sent.is_none_or(|sent| sent.song != point.song);
        let moved = sent.is_none_or(|sent| sent.position != point.position);
        if !(changed || moved) {
            return;
        }
        let wait = if self.sync.failed || (playing && !changed) {
            SEND_POSITION_EVERY
        } else {
            SEND_CHANGES_EVERY
        };
        let recent = self.sync.sent_at.is_some_and(|at| at.elapsed() < wait);
        if recent || self.sync.sending.is_some() || self.catalog.read(cx).is_offline() {
            return;
        }
        self.sync.sent_at = Some(Instant::now());
        self.sync.edited = false;
        let current = self.queue.current();
        let songs = current.into_iter().chain(self.queue.upcoming());
        let songs: Vec<_> = songs
            .filter(|_| current.is_some())
            .take(SONGS)
            .map(|entry| entry.song.clone())
            .collect();
        let saved = self.backend.save_play_queue(&songs, point.position);
        let folder = self.folder.clone();
        self.sync.sending = Some(cx.spawn(async move |this, cx| {
            let saved = saved.await;
            if saved.is_ok()
                && let Some(folder) = folder
            {
                let point = point.clone();
                let kept = async move { store::save(&folder, store::SYNC, &point) };
                cx.background_spawn(kept).await.ok();
            }
            this.update(cx, |this, _| {
                this.sync.sending = None;
                this.sync.failed = saved.is_err();
                match saved {
                    Ok(()) => this.sync.sent = Some(point),
                    Err(_) => this.sync.edited = true,
                }
            })
            .ok();
        }));
    }

    fn point(&self) -> Point {
        let song = self.queue.current().map(|entry| entry.song.id.clone());
        let position = match song {
            Some(_) if !self.is_finished() => self.position(),
            _ => Duration::ZERO,
        };
        Point { song, position }
    }
}
