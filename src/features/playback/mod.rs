mod autoplay;
mod bar;
mod commands;
mod controls;
mod lyrics_panel;
mod lyrics_view;
mod mini;
mod plays;
mod queue;
mod queue_panel;
mod saved;
mod shortcuts;
mod sleep;
mod song_row;
mod sync;

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    component::{
        WindowExt as _,
        notification::Notification,
        slider::{SliderEvent, SliderState},
    },
    *,
};
use souvlaki::{MediaControlEvent, SeekDirection};

use super::{
    artists::OpenArtist,
    catalog::{Catalog, Filter},
    covers::Covers,
    downloads::{DownloadFailed, Downloads},
    favorites::Favorites,
    playlists::{Playlists, PlaylistsEvent},
    selection::Selection,
    settings::Settings,
};
use crate::{
    audio::{AudioFile, Crossfade, Equalizer, Loss, OutputDevice, Player, Snapshot, Source},
    config::Account,
    server::{Backend, Problem, Quality, Song},
};
use autoplay::Autoplay;
use controls::Controls;
use lyrics_panel::ShownLyrics;
use lyrics_view::LargeCover;
use plays::{Plays, counts_after};
use queue::{Entry, Queue};
use queue_panel::Reorder;
use saved::Place;
use sleep::SleepTimer;
use sync::QueueSync;

pub use bar::{ARTWORK_MAX, ARTWORK_MIN};
pub use commands::Status;
pub use plays::PlaysReported;
pub use queue::Repeat;
pub use queue_panel::DraggedEntry;
pub use shortcuts::{on, playback_shortcuts};
pub use sleep::Sleep;
pub use song_row::{song_heading, song_row};

const TICK: Duration = Duration::from_millis(100);
const PREFETCH: Duration = Duration::from_secs(20);
const SAVE_EVERY: Duration = Duration::from_secs(5);
const SILENT: f32 = 0.0005;
const RESTART_AFTER: Duration = Duration::from_secs(3);
const RANDOM: usize = 50;

const UNAVAILABLE: f32 = 0.4;

#[derive(Clone, Copy, PartialEq)]
pub enum Panel {
    Queue,
    Lyrics,
}

pub struct VolumeChanged(pub f32);
pub struct GoToAlbum(pub String);
pub struct AlbumStarted(pub String);

struct Next {
    track: u64,
    entry: u64,
    failed: bool,
}

pub struct Clock;

pub struct Playback {
    backend: Backend,
    catalog: Entity<Catalog>,
    covers: Entity<Covers>,
    favorites: Entity<Favorites>,
    playlists: Entity<Playlists>,
    downloads: Entity<Downloads>,
    settings: Entity<Settings>,
    queue: Queue,
    panel: Option<Panel>,
    panel_width: Pixels,
    expanded: bool,
    large_cover: Option<LargeCover>,
    tint: Option<Hsla>,
    lyrics: ShownLyrics,
    queue_scroll: UniformListScrollHandle,
    queue_focus: FocusHandle,
    reorder: Option<Reorder>,
    selection: Selection,
    clock: Entity<Clock>,
    progress: Entity<SliderState>,
    volume: Entity<SliderState>,
    audible: f32,
    window: AnyWindowHandle,
    player: Player,
    snapshot: Snapshot,
    scrubbing: bool,
    loading: bool,
    starting: bool,
    held: bool,
    sought: bool,
    request: usize,
    track: u64,
    last_track: u64,
    resume: Duration,
    heard: Duration,
    ticked: Instant,
    announced: Option<u64>,
    plays: Entity<Plays>,
    next: Option<Next>,
    dropped: Option<u64>,
    repeat: Repeat,
    autoplay: Autoplay,
    sync: QueueSync,
    sleep: Option<SleepTimer>,
    quality: Quality,
    crossfade: Crossfade,
    equalizer: Equalizer,
    output: Option<OutputDevice>,
    reopening: Task<()>,
    folder: Option<PathBuf>,
    unsaved: bool,
    saving: bool,
    saved_place: Option<Place>,
    controls: Option<Controls>,
    mini: bool,
    _subscriptions: [Subscription; 11],
}

impl EventEmitter<VolumeChanged> for Playback {}
impl EventEmitter<PlaysReported> for Playback {}
impl EventEmitter<OpenArtist> for Playback {}
impl EventEmitter<GoToAlbum> for Playback {}
impl EventEmitter<AlbumStarted> for Playback {}

impl Playback {
    pub fn new(
        catalog: Entity<Catalog>,
        covers: Entity<Covers>,
        account: &Account,
        player: Player,
        settings: Entity<Settings>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let folder = account.cache_folder();
        let volume = player.volume();
        let output = player.wanted().cloned();
        let audible = if volume > SILENT { volume } else { 1. };
        let backend = catalog.read(cx).backend().clone();
        let slider = |value: f32| {
            SliderState::new()
                .min(0.)
                .max(1.)
                .step(0.001)
                .default_value(value)
        };
        let progress = cx.new(|_| slider(0.));
        let volume = cx.new(|_| slider(volume));
        let favorites = cx.new(|cx| Favorites::new(backend.clone(), folder.clone(), cx));
        let playlists = cx.new(|cx| {
            let (catalog, favorites) = (catalog.clone(), favorites.clone());
            Playlists::new(backend.clone(), folder.clone(), catalog, favorites, cx)
        });
        let plays = cx.new(|cx| Plays::new(backend.clone(), folder.clone(), cx));
        let downloads = cx.new(|cx| {
            Downloads::new(
                backend.clone(),
                catalog.clone(),
                playlists.clone(),
                account.downloads_folder(),
                cx,
            )
        });
        let subscriptions = [
            cx.observe(&catalog, |this, _, cx| this.check_next(cx)),
            cx.observe(&downloads, |this, _, cx| this.check_next(cx)),
            cx.observe(&settings, |this, _, cx| this.configure(cx)),
            cx.subscribe(&downloads, |this, _, DownloadFailed(error), cx| {
                this.show_error(error.clone(), cx);
            }),
            cx.subscribe(&playlists, |this, _, event, cx| {
                if let PlaylistsEvent::Failed(error) = event {
                    this.show_error(error.clone(), cx);
                }
            }),
            cx.subscribe(&plays, |_, _, _: &PlaysReported, cx| cx.emit(PlaysReported)),
            cx.subscribe(&progress, |this, _, event, cx| match event {
                SliderEvent::Change(_) => this.scrubbing = true,
                SliderEvent::Release(value) => {
                    this.scrubbing = false;
                    if let Some(entry) = this.queue.current() {
                        let fraction = value.end().clamp(0., 1.);
                        this.seek(entry.song.duration.mul_f32(fraction), cx);
                    }
                }
            }),
            cx.subscribe(&volume, |this, _, event, cx| match event {
                SliderEvent::Change(value) => {
                    this.player.set_volume(value.end());
                    cx.notify();
                }
                SliderEvent::Release(value) => {
                    this.player.set_volume(value.end());
                    this.keep_volume(value.end(), cx);
                }
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.check_queue(cx);
                }
            }),
            cx.on_release(|this, cx| {
                this.save_now();
                this.drop_large_cover(cx);
            }),
            cx.on_app_quit(|this, _| {
                this.save_now();
                async {}
            }),
        ];

        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this
                    .update_in(cx, |this, window, cx| this.tick(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        let controls = Controls::new(window).map(|(controls, mut events)| {
            cx.spawn(async move |this, cx| {
                while let Some(event) = events.recv().await {
                    if this.update(cx, |this, cx| this.control(event, cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
            controls
        });
        let (queue, repeat, resume, heard) =
            folder.as_deref().and_then(saved::load).unwrap_or_default();

        let mut this = Self {
            snapshot: player.snapshot(),
            backend,
            catalog,
            covers,
            favorites,
            playlists,
            downloads,
            settings,
            queue,
            panel: None,
            panel_width: Pixels::ZERO,
            expanded: false,
            large_cover: None,
            tint: None,
            lyrics: ShownLyrics::default(),
            queue_scroll: UniformListScrollHandle::new(),
            queue_focus: cx.focus_handle(),
            reorder: None,
            selection: Selection::default(),
            clock: cx.new(|_| Clock),
            progress,
            volume,
            audible,
            window: window.window_handle(),
            player,
            scrubbing: false,
            loading: false,
            starting: false,
            held: false,
            sought: false,
            request: 0,
            track: 0,
            last_track: 0,
            resume,
            heard,
            ticked: Instant::now(),
            announced: None,
            plays,
            next: None,
            dropped: None,
            repeat,
            autoplay: Autoplay::default(),
            sync: QueueSync::default(),
            sleep: None,
            quality: Quality::default(),
            crossfade: Crossfade::default(),
            equalizer: Equalizer::default(),
            output,
            reopening: Task::ready(()),
            folder,
            unsaved: false,
            saving: false,
            saved_place: None,
            controls,
            mini: false,
            _subscriptions: subscriptions,
        };
        this.configure(cx);
        this
    }

    pub fn catalog(&self) -> &Entity<Catalog> {
        &self.catalog
    }

    pub fn covers(&self) -> &Entity<Covers> {
        &self.covers
    }

    pub fn favorites(&self) -> &Entity<Favorites> {
        &self.favorites
    }

    pub fn playlists(&self) -> &Entity<Playlists> {
        &self.playlists
    }

    pub fn downloads(&self) -> &Entity<Downloads> {
        &self.downloads
    }

    pub fn is_available(&self, song: &Song, cx: &App) -> bool {
        !self.catalog.read(cx).is_offline() || self.downloads.read(cx).has(&song.id)
    }

    pub fn is_queue_focused(&self, window: &Window) -> bool {
        self.queue_focus.is_focused(window)
    }

    pub fn shows_panel(&self) -> bool {
        self.panel.is_some()
    }

    pub fn side_panel(
        &mut self,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        self.panel_width = width;
        Some(match self.panel? {
            Panel::Queue => self.queue_panel(window, cx),
            Panel::Lyrics => self.lyrics_panel(window, cx),
        })
    }

    pub fn show_error(&self, error: impl Into<SharedString>, cx: &mut Context<Self>) {
        let window = self.window;
        let error = error.into();
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| {
                    let notification = Notification::error(error.clone()).id1::<Self>(error);
                    window.push_notification(notification, cx);
                })
                .ok();
        });
    }

    fn is_current(&self, song: &Song) -> bool {
        self.queue
            .current()
            .is_some_and(|entry| entry.song.id == song.id)
    }

    fn can_play(&self, songs: &[Arc<Song>], cx: &mut Context<Self>) -> bool {
        let playable = songs.is_empty() || songs.iter().any(|song| self.is_available(song, cx));
        if !playable {
            self.show_error("You're offline and this isn't downloaded.", cx);
        }
        playable
    }

    pub fn play_all(&mut self, songs: &[Arc<Song>], start: Option<usize>, cx: &mut Context<Self>) {
        let wanted = start.and_then(|start| songs.get(start));
        if !self.can_play(wanted.map_or(songs, std::slice::from_ref), cx) {
            return;
        }
        self.unsaved = true;
        self.autoplay.reset();
        let Some(first) = self.queue.replace(songs, start, self.wraps()) else {
            return;
        };
        let missing = |entry: &&Entry| start.is_none() && !self.is_available(&entry.song, cx);
        let skipped = self.queue.current().filter(missing);
        let next = skipped.and_then(|_| self.following(cx));
        self.play(next.map_or(first, |entry| entry.id), cx);
        self.scroll_to_current();
    }

    pub fn play_album(&mut self, album: &str, cx: &mut Context<Self>) {
        if let Some(songs) = self.catalog.read(cx).album_songs(album) {
            self.play_all(&songs, None, cx);
            return;
        }
        let request = self.request;
        let songs = self.backend.songs(album);
        cx.spawn(async move |this, cx| {
            let songs = songs.await;
            this.update(cx, |this, cx| match songs {
                Ok(songs) if this.request == request => this.play_all(&songs, None, cx),
                Ok(_) => {}
                Err(error) => this.show_error(error.to_string(), cx),
            })
        })
        .detach_and_log_err(cx);
    }

    pub fn play_playlist(&mut self, id: &str, cx: &mut Context<Self>) {
        let playlist = self.playlists.read(cx).get(id);
        if let Some(songs) = playlist.and_then(|playlist| playlist.songs.clone())
            && !songs.is_empty()
        {
            self.play_all(&songs, None, cx);
        }
    }

    pub fn shuffle_all(&mut self, songs: &[Arc<Song>], cx: &mut Context<Self>) {
        if !self.can_play(songs, cx) {
            return;
        }
        self.queue.set_shuffled(true);
        self.play_all(songs, None, cx);
    }

    pub fn enqueue(&mut self, songs: &[Arc<Song>], cx: &mut Context<Self>) {
        self.add(cx, |queue| queue.append(songs));
    }

    pub fn play_next(&mut self, songs: &[Arc<Song>], cx: &mut Context<Self>) {
        self.add(cx, |queue| queue.insert_next(songs));
    }

    fn add(&mut self, cx: &mut Context<Self>, add: impl FnOnce(&mut Queue)) {
        let idle = self.queue.current().is_none();
        self.edit_queue(cx, |queue| {
            if idle {
                queue.clear_autoplayed();
            }
            add(queue);
        });
        if idle && let Some(id) = self.queue.next_up().map(|entry| entry.id) {
            self.play(id, cx);
        }
    }

    fn edit_queue(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Queue)) {
        edit(&mut self.queue);
        self.unsaved = true;
        self.check_next(cx);
        cx.notify();
    }

    fn check_next(&mut self, cx: &App) {
        let upcoming = self.upcoming(cx).map(|entry| entry.id);
        if let Some(next) = self.next.take_if(|next| Some(next.entry) != upcoming) {
            self.request += 1;
            self.player.clear_queue();
            self.dropped = Some(next.track);
        }
    }

    fn wraps(&self) -> bool {
        self.repeat == Repeat::All
    }

    fn upcoming(&self, cx: &App) -> Option<&Entry> {
        match self.repeat {
            _ if self.stops_after_song() => None,
            Repeat::One => self.queue.current(),
            _ => self.following(cx),
        }
    }

    fn following(&self, cx: &App) -> Option<&Entry> {
        let next = self.next.as_ref().filter(|next| !next.failed);
        self.queue.following(self.wraps(), |entry| {
            next.is_some_and(|next| next.entry == entry.id) || self.is_available(&entry.song, cx)
        })
    }

    fn set_shuffled(&mut self, shuffled: bool, cx: &mut Context<Self>) {
        self.edit_queue(cx, |queue| queue.set_shuffled(shuffled));
        self.scroll_to_current();
    }

    fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        let next = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        self.set_repeat(next, cx);
    }

    pub fn set_repeat(&mut self, repeat: Repeat, cx: &mut Context<Self>) {
        if self.is_finished() {
            self.player.set_paused(true);
        }
        self.repeat = repeat;
        self.edit_queue(cx, |_| {});
    }

    fn new_track(&mut self) -> u64 {
        self.last_track += 1;
        self.last_track
    }

    fn play(&mut self, id: u64, cx: &mut Context<Self>) {
        self.play_from(id, Duration::ZERO, cx);
    }

    fn play_from(&mut self, id: u64, start: Duration, cx: &mut Context<Self>) {
        let Some(entry) = self.queue.get(id).cloned() else {
            return;
        };
        self.queue.select(id);
        self.autoplay.cancel_start();
        self.request += 1;
        self.next = None;
        self.dropped = None;
        self.loading = true;
        self.starting = false;
        self.held = false;
        self.sought = false;
        self.resume = start;
        self.heard = Duration::ZERO;
        self.track = self.new_track();
        self.player.set_paused(true);
        self.fetch(self.track, &entry, cx, move |this, source| {
            this.loading = false;
            if let Some(source) = source {
                this.starting = true;
                let start = this.resume;
                this.player.load(Source { start, ..source });
                this.player.set_paused(this.held);
            }
        });
        cx.notify();
    }

    fn fetch(
        &mut self,
        track: u64,
        entry: &Entry,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Option<Source>) + 'static,
    ) {
        let (request, quality) = (self.request, self.quality);
        let backend = self.backend.clone();
        let song = self
            .catalog
            .read(cx)
            .song(&entry.song.id)
            .unwrap_or(&entry.song)
            .clone();
        let saved = self.downloads.read(cx).file(&song.id);
        cx.spawn(async move |this, cx| {
            let saved =
                saved.map(|path| cx.background_spawn(async move { AudioFile::read(&path) }));
            let saved = match saved {
                Some(file) => file.await.ok(),
                None => None,
            };
            let source = match saved {
                Some(file) => Ok(Source {
                    track,
                    start: Duration::ZERO,
                    blend: Duration::ZERO,
                    loudness: song.loudness,
                    file,
                }),
                None => backend.open(track, &song, quality).await,
            };
            this.update(cx, |this, cx| {
                if this.request != request {
                    return;
                }
                if source.as_ref().is_err_and(Problem::is_unreachable)
                    && !this.catalog.read(cx).is_offline()
                {
                    this.catalog.update(cx, |catalog, cx| catalog.sync(cx));
                }
                let source = source
                    .map_err(|error| this.show_error(error.to_string(), cx))
                    .ok();
                then(this, source);
                this.check_next(cx);
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
    }

    fn is_opening(&self) -> bool {
        self.loading || self.starting
    }

    fn is_loaded(&self) -> bool {
        !self.loading && self.snapshot.track == Some(self.track)
    }

    fn is_finished(&self) -> bool {
        self.is_loaded() && self.snapshot.finished
    }

    fn is_playing(&self) -> bool {
        (self.is_opening() && !self.held)
            || (self.is_loaded() && !self.snapshot.finished && !self.player.is_paused())
    }

    fn position(&self) -> Duration {
        if self.is_loaded() {
            self.snapshot.position
        } else {
            self.resume
        }
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.is_opening() {
            self.hold(!self.held);
            cx.notify();
        } else if self.is_loaded() && !self.snapshot.finished {
            self.player.set_paused(!self.player.is_paused());
            cx.notify();
        } else if let Some(id) = self.queue.current().map(|entry| entry.id) {
            if self.is_loaded() {
                self.play(id, cx);
            } else {
                let heard = self.heard;
                self.play_from(id, self.resume, cx);
                self.heard = heard;
            }
        } else if let Some(id) = self.queue.next_up().map(|entry| entry.id) {
            self.play(id, cx);
        } else {
            self.play_random(cx);
        }
    }

    pub(super) fn pause(&mut self, cx: &mut Context<Self>) {
        if self.is_opening() {
            self.hold(true);
        } else {
            self.player.set_paused(true);
        }
        cx.notify();
    }

    fn hold(&mut self, held: bool) {
        self.held = held;
        if !self.loading {
            self.player.set_paused(held);
        }
    }

    fn play_random(&mut self, cx: &mut Context<Self>) {
        let catalog = self.catalog.read(cx);
        let mut songs = catalog.songs(&Filter::default()).unwrap_or_default();
        songs.retain(|song| self.is_available(song, cx));
        fastrand::shuffle(&mut songs);
        songs.truncate(RANDOM);
        self.add(cx, |queue| queue.append(&songs));
    }

    fn finish_queue(&mut self, cx: &mut Context<Self>) {
        self.stop();
        self.edit_queue(cx, Queue::finish);
    }

    fn stop(&mut self) {
        self.request += 1;
        self.next = None;
        self.dropped = None;
        self.loading = false;
        self.starting = false;
        self.resume = Duration::ZERO;
        self.heard = Duration::ZERO;
        self.track = self.new_track();
        self.player.set_paused(true);
        self.player.clear_queue();
    }

    pub fn previous(&mut self, cx: &mut Context<Self>) {
        let target = match self
            .queue
            .previous(self.wraps(), |entry| self.is_available(&entry.song, cx))
        {
            Some(entry) if self.position() < RESTART_AFTER => Some(entry.id),
            _ => self.queue.current().map(|entry| entry.id),
        };
        if let Some(id) = target {
            self.play(id, cx);
        }
    }

    pub fn skip(&mut self, cx: &mut Context<Self>) {
        let idle = self.queue.current().is_none();
        let next = match idle {
            true => self.queue.next_up(),
            false => self.following(cx),
        };
        if let Some(id) = next.map(|entry| entry.id) {
            self.play(id, cx);
        } else if !idle {
            self.finish_queue(cx);
            if self.repeat == Repeat::Off {
                self.autoplay.start_when_filled();
            }
        }
    }

    fn seek(&mut self, position: Duration, cx: &mut Context<Self>) {
        let Some(entry) = self.queue.current() else {
            return;
        };
        let position = position.min(entry.song.duration);
        if self.is_opening() || !self.is_loaded() {
            self.sought = self.starting;
            self.resume = position;
            cx.notify();
        } else if self.snapshot.finished {
            self.play_from(entry.id, position, cx);
        } else {
            self.player.seek(self.track, position);
        }
    }

    fn control(&mut self, event: MediaControlEvent, cx: &mut Context<Self>) {
        match event {
            MediaControlEvent::Toggle => self.toggle(cx),
            MediaControlEvent::Play if !self.is_playing() => self.toggle(cx),
            MediaControlEvent::Pause | MediaControlEvent::Stop if self.is_playing() => {
                self.toggle(cx)
            }
            MediaControlEvent::Next => self.skip(cx),
            MediaControlEvent::Previous => self.previous(cx),
            MediaControlEvent::SetPosition(position) => self.seek(position.0, cx),
            MediaControlEvent::SeekBy(direction, amount) => {
                let position = match direction {
                    SeekDirection::Forward => self.position() + amount,
                    SeekDirection::Backward => self.position().saturating_sub(amount),
                };
                self.seek(position, cx);
            }
            MediaControlEvent::SetShuffle(shuffled) => self.set_shuffled(shuffled, cx),
            _ => {}
        }
    }

    fn update_controls(&mut self, cx: &mut Context<Self>) {
        let (playing, position) = (self.is_playing() && !self.starting, self.position());
        let Some(controls) = &mut self.controls else {
            return;
        };
        controls.show_shuffle(self.queue.is_shuffled());
        let Some(entry) = self.queue.current() else {
            controls.clear();
            return;
        };
        let cover = entry
            .song
            .cover
            .as_deref()
            .filter(|_| controls.needs_cover(entry.id))
            .and_then(|id| self.covers.update(cx, |covers, cx| covers.file(id, cx)));
        controls.show(entry, cover, playing, position);
    }

    fn place(&self) -> Option<Place> {
        let (position, heard) = if self.is_finished() {
            Default::default()
        } else {
            (self.position(), self.heard)
        };
        Some(Place {
            entry: self.queue.current()?.id,
            position,
            heard,
        })
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let place = self.place();
        let moved = match (place, self.saved_place) {
            (Some(place), Some(saved)) => {
                place.entry != saved.entry || place.position.abs_diff(saved.position) >= SAVE_EVERY
            }
            (place, saved) => place != saved,
        };
        if self.saving || !(self.unsaved || moved) {
            return;
        }
        let Some(folder) = &self.folder else {
            return;
        };
        let queue = self.unsaved.then(|| (self.queue.clone(), self.repeat));
        let saved = saved::save(folder, queue, place);
        self.saving = true;
        self.unsaved = false;
        self.saved_place = place;
        cx.spawn(async move |this, cx| {
            let saved = saved.await;
            this.update(cx, |this, _| this.saving = false)?;
            saved
        })
        .detach_and_log_err(cx);
    }

    fn save_now(&mut self) {
        if let Some(folder) = &self.folder {
            let queue = (self.queue.clone(), self.repeat);
            drop(saved::save(folder, Some(queue), self.place()));
        }
    }

    fn follow_artwork(&mut self, cx: &mut Context<Self>) {
        let song = self.queue.current().map(|entry| entry.song.clone());
        let cover = song.and_then(|song| song.cover.clone());
        let tint = cover.and_then(|id| {
            let found = self.covers.update(cx, |covers, cx| covers.tint(&id, cx));
            found.unwrap_or(self.tint)
        });
        if self.tint != tint {
            self.tint = tint;
            cx.notify();
        }
    }

    fn tint(&self, cx: &App) -> Option<Hsla> {
        self.tint.filter(|_| self.settings.read(cx).adaptive_accent)
    }

    fn configure(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.read(cx).clone();
        self.quality = settings.streaming_quality;
        self.player.set_levelling(settings.levelling);
        self.crossfade = settings.crossfade;
        self.set_equalizer(settings.equalizer);
        self.set_output(settings.output.as_ref(), cx);
        self.set_autoplay(settings.autoplay, cx);
        self.set_queue_sync(settings.sync_queue, cx);
        self.plays
            .update(cx, |plays, _| plays.set_enabled(settings.report_plays));
        self.downloads.update(cx, |downloads, cx| {
            downloads.set_limit(settings.download_limit.bytes(), cx);
            downloads.set_quality(settings.download_quality, cx);
        });
        cx.notify();
    }

    pub fn set_equalizer(&mut self, equalizer: Equalizer) {
        self.equalizer = equalizer;
        self.player.set_equalizer(&equalizer);
    }

    fn set_output(&mut self, output: Option<&OutputDevice>, cx: &mut Context<Self>) {
        if self.output.as_ref() != output {
            self.output = output.cloned();
            self.reopen_output(cx);
        }
    }

    fn reopen_output(&mut self, cx: &mut Context<Self>) {
        let output = self.output.clone();
        let opened = cx.background_spawn(async move { Player::open(output.as_ref()) });
        self.reopening = cx.spawn(async move |this, cx| {
            let opened = opened.await;
            this.update(cx, |this, cx| this.use_output(opened, cx)).ok();
        });
    }

    fn use_output(&mut self, opened: Result<Player>, cx: &mut Context<Self>) {
        let playing = self.is_playing();
        let (position, heard) = match self.is_finished() {
            true => Default::default(),
            false => (self.position(), self.heard),
        };
        let player = match opened {
            Ok(player) => player,
            Err(error) => {
                self.player.set_paused(true);
                self.show_error(format!("Couldn't open audio output: {error}"), cx);
                return;
            }
        };
        let old = self.player.replace(player);
        cx.background_spawn(async move { drop(old) }).detach();
        self.player.set_equalizer(&self.equalizer);
        self.request += 1;
        self.next = None;
        self.dropped = None;
        self.loading = false;
        self.starting = false;
        self.track = self.new_track();
        self.snapshot = self.player.snapshot();
        self.resume = position;
        if playing && let Some(id) = self.queue.current().map(|entry| entry.id) {
            self.play_from(id, position, cx);
        }
        self.heard = heard;
        cx.notify();
    }

    fn blend_into(&self, next: &Song) -> Duration {
        let Some(song) = self.queue.current().map(|entry| &entry.song) else {
            return Duration::ZERO;
        };
        if song.leads_into(next) {
            return Duration::ZERO;
        }
        let longest = song.duration.min(next.duration) / 2;
        self.crossfade.length().min(longest)
    }

    pub fn forget(&mut self, cx: &mut Context<Self>) {
        self.folder = None;
        self.sync = QueueSync::default();
        self.plays.update(cx, |plays, _| plays.forget());
        self.downloads.update(cx, |downloads, _| downloads.forget());
    }

    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(error) = self.player.take_error() {
            self.show_error(error, cx);
        }
        if let Some(loss) = self.player.take_loss() {
            if loss == Loss::Disconnected {
                self.pause(cx);
            }
            self.reopen_output(cx);
        }
        let snapshot = self.player.snapshot();
        if self.starting && (snapshot.track == Some(self.track) || snapshot.finished) {
            self.starting = false;
            if std::mem::take(&mut self.sought) && snapshot.track == Some(self.track) {
                self.player.seek(self.track, self.resume);
            }
            cx.notify();
        }
        let elapsed = std::mem::replace(&mut self.ticked, Instant::now()).elapsed();
        self.listen(&snapshot, elapsed, cx);
        if snapshot != self.snapshot {
            let before = std::mem::replace(&mut self.snapshot, snapshot);
            if (before.track, before.finished) == (snapshot.track, snapshot.finished) {
                self.clock.update(cx, |_, cx| cx.notify());
            } else {
                cx.notify();
            }
        }
        self.check_sleep(cx);
        self.advance(cx);
        self.fill_queue(cx);
        self.follow_lyrics(cx);
        self.follow_large_cover(cx);
        self.follow_artwork(cx);
        self.update_controls(cx);
        self.send_queue(cx);
        self.save(cx);

        if !self.scrubbing {
            let duration = self
                .queue
                .current()
                .map_or(Duration::ZERO, |entry| entry.song.duration);
            let value = if duration.is_zero() {
                0.
            } else {
                (self.position().as_secs_f32() / duration.as_secs_f32()).min(1.)
            };
            if (self.progress.read(cx).value().end() - value).abs() > f32::EPSILON {
                self.progress
                    .update(cx, |progress, cx| progress.set_value(value, window, cx));
            }
        }
    }

    fn listen(&mut self, snapshot: &Snapshot, elapsed: Duration, cx: &mut Context<Self>) {
        if !self.is_loaded() || snapshot.track != self.snapshot.track {
            return;
        }
        let Some(song) = self.queue.current().map(|entry| entry.song.clone()) else {
            return;
        };
        if self.announced != Some(self.track) && self.is_playing() {
            self.announced = Some(self.track);
            self.autoplay.remember(&song.id);
            self.plays.update(cx, |plays, cx| plays.announce(&song, cx));
            if self.plays.read(cx).is_enabled()
                && let Some(album) = song.album_id.clone()
            {
                cx.emit(AlbumStarted(album));
            }
        }
        let played = snapshot
            .position
            .saturating_sub(self.snapshot.position)
            .min(elapsed);
        let counted = counts_after(&song);
        let before = self.heard;
        self.heard += played;
        if before < counted && self.heard >= counted {
            let heard = self.heard;
            self.plays
                .update(cx, |plays, cx| plays.record(&song, heard, cx));
        }
    }

    fn advance(&mut self, cx: &mut Context<Self>) {
        let playing = self.snapshot.track;
        if self.is_opening() || playing.is_none() {
            return;
        }
        if let Some(next) = self.next.take_if(|next| Some(next.track) == playing) {
            self.queue.select(next.entry);
            self.track = next.track;
            self.resume = Duration::ZERO;
            self.heard = Duration::ZERO;
            cx.notify();
        } else if playing == self.dropped {
            self.dropped = None;
            self.resume = Duration::ZERO;
            self.player.set_paused(true);
            if self.stops_after_song() {
                self.sleep_after_song(cx);
            } else if let Some(id) = self.upcoming(cx).map(|entry| entry.id) {
                self.play(id, cx);
            }
            return;
        }
        if !self.is_loaded() {
            return;
        }
        if self.stops_after_song() {
            if self.snapshot.finished {
                self.sleep_after_song(cx);
            }
            return;
        }

        let Some(upcoming) = self.upcoming(cx).cloned() else {
            if self.snapshot.finished && !self.autoplay.is_filling() {
                self.finish_queue(cx);
            }
            return;
        };
        if let Some(next) = self.next.as_ref().filter(|next| next.entry == upcoming.id) {
            if next.failed && self.snapshot.finished {
                self.play(upcoming.id, cx);
            }
            return;
        }
        let remaining = self
            .queue
            .current()
            .map_or(Duration::ZERO, |entry| entry.song.duration)
            .saturating_sub(self.snapshot.position);
        if self.snapshot.finished {
            if self.dropped.is_none() && !self.player.is_paused() {
                self.play(upcoming.id, cx);
            }
        } else if remaining < PREFETCH + self.crossfade.length() * 2 {
            let track = self.new_track();
            let blend = self.blend_into(&upcoming.song);
            self.next = Some(Next {
                track,
                entry: upcoming.id,
                failed: false,
            });
            self.fetch(track, &upcoming, cx, move |this, source| match source {
                Some(source) => this.player.enqueue(Source { blend, ..source }),
                None => {
                    if let Some(next) = &mut this.next {
                        next.failed = true;
                    }
                }
            });
        }
    }
}
