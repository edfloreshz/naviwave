use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::*;

use super::{Playback, Repeat, queue::Entry};
use crate::{
    features::catalog::Filter,
    server::{Problem, Song},
};

const BATCH: usize = 10;
const CANDIDATES: usize = 50;
const UPCOMING: usize = 1;
const REMEMBERED: usize = 200;
const JUST_PLAYED: usize = 20;
const RETRY_AFTER: Duration = Duration::from_secs(30);

pub struct AutoplayChanged(pub bool);

#[derive(Default)]
pub struct Autoplay {
    enabled: bool,
    filling: Option<Task<()>>,
    retry_at: Option<Instant>,
    start: bool,
    played: VecDeque<String>,
}

impl Autoplay {
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn is_filling(&self) -> bool {
        self.filling.is_some()
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled != enabled {
            self.enabled = enabled;
            self.reset();
        }
    }

    pub fn reset(&mut self) {
        self.filling = None;
        self.retry_at = None;
        self.start = false;
    }

    pub fn start_when_filled(&mut self) {
        if self.enabled {
            self.retry_at = None;
            self.start = true;
        }
    }

    pub fn cancel_start(&mut self) {
        self.start = false;
    }

    pub fn remember(&mut self, song: &str) {
        self.played.push_back(song.to_owned());
        if self.played.len() > REMEMBERED {
            self.played.pop_front();
        }
    }
}

impl Playback {
    pub(super) fn toggle_autoplay(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.set_autoplay(enabled, cx);
        cx.emit(AutoplayChanged(enabled));
        cx.notify();
    }

    pub(super) fn set_autoplay(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.autoplay.set_enabled(enabled);
        if !enabled && self.queue.has_autoplayed_upcoming() {
            self.edit_queue(cx, |queue| queue.clear_autoplayed());
        }
    }

    fn is_running_out(&self, cx: &App) -> bool {
        self.autoplay.is_enabled()
            && self.repeat == Repeat::Off
            && self
                .queue
                .upcoming()
                .iter()
                .filter(|entry| self.is_available(&entry.song, cx))
                .nth(UPCOMING)
                .is_none()
    }

    pub(super) fn fill_queue(&mut self, cx: &mut Context<Self>) {
        let waiting = self.autoplay.retry_at.is_some_and(|at| Instant::now() < at);
        if waiting || self.autoplay.filling.is_some() || !self.is_running_out(cx) {
            return;
        }
        let seed = self.queue.current().or_else(|| self.queue.last_played());
        let seed = seed.cloned();
        let catalog = self.catalog.read(cx);
        if seed.is_none() && catalog.counts().is_none() {
            return;
        }
        let similar = seed
            .as_ref()
            .filter(|_| !catalog.is_offline())
            .map(|seed| self.backend.similar(&seed.song.id, CANDIDATES));
        self.autoplay.filling = Some(cx.spawn(async move |this, cx| {
            let similar = match similar {
                Some(similar) => similar.await,
                None => Ok(Vec::new()),
            };
            this.update(cx, |this, cx| {
                this.autoplay.filling = None;
                cx.notify();
                let unreachable = similar.as_ref().is_err_and(Problem::is_unreachable);
                if unreachable {
                    this.catalog.update(cx, |catalog, cx| catalog.sync(cx));
                }
                let similar = similar.unwrap_or_default();
                this.extend_queue(seed.as_ref(), similar, unreachable, cx);
            })
            .ok();
        }));
        cx.notify();
    }

    fn extend_queue(
        &mut self,
        seed: Option<&Entry>,
        similar: Vec<Arc<Song>>,
        unreachable: bool,
        cx: &mut Context<Self>,
    ) {
        let start = std::mem::take(&mut self.autoplay.start);
        let gone = seed.is_some_and(|seed| self.queue.get(seed.id).is_none());
        if gone || !self.is_running_out(cx) {
            return;
        }
        let seed = seed.map(|seed| seed.song.as_ref());
        let songs = self.pick(seed, similar, unreachable, cx);
        if songs.is_empty() {
            self.autoplay.retry_at = Some(Instant::now() + RETRY_AFTER);
            return;
        }
        self.autoplay.retry_at = None;
        self.edit_queue(cx, |queue| queue.autoplay(&songs));
        if start
            && self.queue.current().is_none()
            && let Some(id) = self.queue.next_up().map(|entry| entry.id)
        {
            self.play(id, cx);
        }
    }

    fn pick(
        &self,
        seed: Option<&Song>,
        similar: Vec<Arc<Song>>,
        unreachable: bool,
        cx: &App,
    ) -> Vec<Arc<Song>> {
        let catalog = self.catalog.read(cx);
        let downloads = self.downloads.read(cx);
        let playable = |song: &Song| match unreachable {
            true => downloads.has(&song.id),
            false => self.is_available(song, cx),
        };
        let queued = self.queue.entries().iter().rev();
        let queued = queued.map(|entry| entry.song.id.as_str());
        let mut recent: HashSet<&str> = queued.clone().take(REMEMBERED).collect();
        recent.extend(self.autoplay.played.iter().map(String::as_str));

        let take = |songs: &[Arc<Song>], skip: &HashSet<&str>| {
            let mut seen = HashSet::new();
            songs
                .iter()
                .filter(|song| !skip.contains(song.id.as_str()) && seen.insert(song.id.as_str()))
                .filter(|song| playable(song))
                .take(BATCH)
                .cloned()
                .collect::<Vec<_>>()
        };

        let artists = seed.into_iter().flat_map(|seed| &seed.artists);
        let genres = seed.into_iter().flat_map(|seed| &seed.genres);
        let mut related: Vec<_> = artists
            .flat_map(|artist| catalog.artist_songs(artist))
            .chain(genres.flat_map(|genre| catalog.genre_songs(genre)))
            .collect();
        fastrand::shuffle(&mut related);
        let mut library = catalog.songs(&Filter::default()).unwrap_or_default();
        fastrand::shuffle(&mut library);

        let just_played = JUST_PLAYED.min(library.len() / 2).max(1);
        let just_played: HashSet<&str> = queued.take(just_played).collect();
        let tiers = [similar, related, library];
        [recent, just_played]
            .iter()
            .flat_map(|skip| tiers.iter().map(move |songs| (songs, skip)))
            .map(|(songs, skip)| take(songs, skip))
            .find(|songs| !songs.is_empty())
            .unwrap_or_default()
    }
}
