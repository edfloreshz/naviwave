mod controls;

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use anyhow::Result;
use gpui_kit::*;
use serde::{Deserialize, Serialize};

use super::{
    catalog::Catalog,
    covers::{self, file_for},
    playlists::Playlists,
};
use crate::{
    server::{Backend, COVER_SIZE, Lyrics, Problem, Quality, Song},
    store,
};

pub use controls::{confirm_remove_all, download_button, download_item};

const AT_ONCE: usize = 2;
const RETRY_AFTER: Duration = Duration::from_secs(15);
const MEASURE_EVERY: Duration = Duration::from_millis(200);

pub struct DownloadFailed(pub SharedString);

#[derive(Clone)]
pub enum Target {
    Songs(Vec<Arc<Song>>),
    Playlist(String),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Progress {
    Missing,
    Running { done: usize, total: usize },
    Saved,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Kept {
    songs: Vec<Arc<Song>>,
    playlists: HashMap<String, Vec<Arc<Song>>>,
}

impl Kept {
    fn all(&self) -> impl Iterator<Item = &Arc<Song>> {
        self.songs.iter().chain(self.playlists.values().flatten())
    }
}

struct Download {
    percent: Arc<AtomicU32>,
    task: Task<()>,
}

pub struct Downloads {
    backend: Backend,
    catalog: Entity<Catalog>,
    playlists: Entity<Playlists>,
    folder: Option<PathBuf>,
    quality: Option<Quality>,
    limit: Option<u64>,
    kept: Kept,
    wanted: HashSet<String>,
    saved: HashMap<String, u64>,
    failed: HashSet<String>,
    lyrics: HashSet<String>,
    lyrics_skipped: HashSet<String>,
    fetching_lyrics: Option<Task<()>>,
    running: HashMap<String, Download>,
    percents: Entity<HashMap<String, u32>>,
    measuring: Option<Task<()>>,
    attempts: usize,
    ready: bool,
    stopped: bool,
    waiting: Option<Task<()>>,
    _subscription: Subscription,
}

impl EventEmitter<DownloadFailed> for Downloads {}

impl Downloads {
    pub fn new(
        backend: Backend,
        catalog: Entity<Catalog>,
        playlists: Entity<Playlists>,
        folder: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Self {
        let kept: Kept = folder
            .as_deref()
            .and_then(|folder| store::load(folder, store::DOWNLOADS))
            .unwrap_or_default();
        let wanted: HashSet<String> = kept.all().map(|song| song.id.clone()).collect();
        if let Some(folder) = folder.clone() {
            let wanted = wanted.clone();
            let found = cx.background_spawn(async move { find_saved(&folder, wanted) });
            cx.spawn(async move |this, cx| {
                let (saved, lyrics) = found.await;
                this.update(cx, |this, cx| {
                    this.saved = saved;
                    this.lyrics = lyrics;
                    this.ready = true;
                    this.remove_unwanted(cx);
                    this.start(cx);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        let subscription = cx.observe(&playlists, |this, _, cx| this.follow_playlists(cx));
        Self {
            backend,
            catalog,
            playlists,
            folder,
            quality: None,
            limit: None,
            kept,
            wanted,
            saved: HashMap::new(),
            failed: HashSet::new(),
            lyrics: HashSet::new(),
            lyrics_skipped: HashSet::new(),
            fetching_lyrics: None,
            running: HashMap::new(),
            percents: cx.new(|_| HashMap::new()),
            measuring: None,
            attempts: 0,
            ready: false,
            stopped: false,
            waiting: None,
            _subscription: subscription,
        }
    }

    pub fn set_quality(&mut self, quality: Quality, cx: &mut Context<Self>) {
        if self.quality.replace(quality).is_none() {
            self.start(cx);
        }
    }

    pub fn set_limit(&mut self, limit: Option<u64>, cx: &mut Context<Self>) {
        if self.limit != limit {
            self.limit = limit;
            self.start(cx);
            cx.notify();
        }
    }

    pub fn is_full(&self) -> bool {
        self.limit.is_some_and(|limit| self.totals().1 >= limit)
    }

    fn next(&self) -> Option<&Arc<Song>> {
        self.kept.all().find(|song| {
            !self.has(&song.id)
                && !self.failed.contains(&song.id)
                && !self.running.contains_key(&song.id)
        })
    }

    fn report_full(&self, cx: &mut Context<Self>) {
        if self.is_full() && self.next().is_some() {
            let text = "The download limit is reached. Raise it in Settings or remove downloads.";
            cx.emit(DownloadFailed(text.into()));
        }
    }

    pub fn has(&self, song: &str) -> bool {
        self.saved.contains_key(song)
    }

    pub fn file(&self, song: &str) -> Option<PathBuf> {
        let folder = self.folder.as_deref().filter(|_| self.has(song))?;
        Some(file_for(&songs_in(folder), song))
    }

    pub fn lyrics(
        &self,
        song: &str,
    ) -> impl Future<Output = Option<Option<Lyrics>>> + Send + use<> {
        let folder = self.folder.as_deref();
        let file = folder.map(|folder| file_for(&lyrics_in(folder), song));
        async move {
            let bytes = fs::read(file?).ok()?;
            serde_json::from_slice(&bytes).ok()
        }
    }

    pub fn keep_lyrics(&mut self, song: &str, lyrics: &Option<Lyrics>) {
        let Some(folder) = self
            .folder
            .as_deref()
            .filter(|_| self.wanted.contains(song))
        else {
            return;
        };
        if lyrics.is_none() && self.lyrics.contains(song) {
            return;
        }
        let file = file_for(&lyrics_in(folder), song);
        if let Ok(bytes) = serde_json::to_vec(lyrics) {
            drop(store::run_later(file, move |file| {
                store::replace(file, &bytes, false)?;
                Ok(())
            }));
            self.lyrics.insert(song.to_owned());
        }
    }

    pub fn songs(&self) -> Vec<Arc<Song>> {
        let mut seen = HashSet::new();
        let songs = self.kept.all();
        songs
            .filter(|song| self.has(&song.id) && seen.insert(song.id.as_str()))
            .cloned()
            .collect()
    }

    pub fn totals(&self) -> (usize, u64) {
        (self.saved.len(), self.saved.values().sum())
    }

    pub fn is_empty(&self) -> bool {
        self.kept.songs.is_empty() && self.kept.playlists.is_empty()
    }

    pub fn progress(&self, target: &Target) -> Progress {
        let songs = match target {
            Target::Songs(songs) => songs,
            Target::Playlist(id) => match self.kept.playlists.get(id) {
                Some(songs) if songs.is_empty() => return Progress::Saved,
                Some(songs) => songs,
                None => return Progress::Missing,
            },
        };
        if songs.is_empty() || songs.iter().any(|song| !self.wanted.contains(&song.id)) {
            return Progress::Missing;
        }
        let done = songs.iter().filter(|song| self.has(&song.id)).count();
        let running = |song: &Arc<Song>| !self.has(&song.id) && !self.failed.contains(&song.id);
        if done == songs.len() {
            Progress::Saved
        } else if !self.stopped
            && songs.iter().any(running)
            && (!self.is_full() || songs.iter().any(|song| self.running.contains_key(&song.id)))
        {
            Progress::Running {
                done,
                total: songs.len(),
            }
        } else {
            Progress::Missing
        }
    }

    pub fn percent(&self, target: &Target, cx: &App) -> f32 {
        let songs = match target {
            Target::Songs(songs) => Some(songs),
            Target::Playlist(id) => self.kept.playlists.get(id),
        };
        let Some(songs) = songs.filter(|songs| !songs.is_empty()) else {
            return 0.;
        };
        let percents = self.percents.read(cx);
        let percent = |song: &Arc<Song>| match self.has(&song.id) {
            true => 100,
            false => percents.get(&song.id).copied().unwrap_or_default(),
        };
        songs.iter().map(percent).sum::<u32>() as f32 / songs.len() as f32
    }

    pub fn percents(&self) -> &Entity<HashMap<String, u32>> {
        &self.percents
    }

    pub fn is_removable(&self, target: &Target) -> bool {
        match target {
            Target::Playlist(id) => self.kept.playlists.contains_key(id),
            Target::Songs(songs) => {
                let songs: HashSet<&str> = songs.iter().map(|song| song.id.as_str()).collect();
                let mut kept = self.kept.songs.iter();
                kept.any(|song| songs.contains(song.id.as_str()))
            }
        }
    }

    pub fn add(&mut self, target: &Target, cx: &mut Context<Self>) {
        let added = match target {
            Target::Songs(songs) => {
                let kept: HashSet<String> =
                    self.kept.songs.iter().map(|it| it.id.clone()).collect();
                let new = songs.iter().filter(|song| !kept.contains(&song.id));
                self.kept.songs.extend(new.cloned());
                songs.clone()
            }
            Target::Playlist(id) => {
                let playlist = self.playlists.read(cx).get(id);
                let songs = playlist
                    .and_then(|playlist| playlist.songs.clone())
                    .unwrap_or_default();
                self.kept.playlists.insert(id.clone(), songs.clone());
                songs
            }
        };
        for song in added {
            self.failed.remove(&song.id);
        }
        self.stopped = false;
        self.changed(cx);
        self.report_full(cx);
    }

    pub fn remove(&mut self, target: &Target, cx: &mut Context<Self>) {
        match target {
            Target::Songs(songs) => {
                let songs: HashSet<&str> = songs.iter().map(|song| song.id.as_str()).collect();
                let kept = &mut self.kept.songs;
                kept.retain(|song| !songs.contains(song.id.as_str()));
            }
            Target::Playlist(id) => {
                self.kept.playlists.remove(id);
            }
        }
        self.changed(cx);
    }

    pub fn remove_all(&mut self, cx: &mut Context<Self>) {
        self.kept = Kept::default();
        self.changed(cx);
    }

    pub fn forget(&mut self) {
        self.folder = None;
        self.waiting = None;
        self.measuring = None;
        self.fetching_lyrics = None;
        self.running.clear();
    }

    fn follow_playlists(&mut self, cx: &mut Context<Self>) {
        let playlists = self.playlists.read(cx);
        let settled = playlists.is_up_to_date();
        let mut changed = false;
        self.kept.playlists.retain(|id, songs| {
            let Some(playlist) = playlists.get(id) else {
                changed |= settled;
                return !settled;
            };
            if let Some(current) = &playlist.songs
                && !current
                    .iter()
                    .map(|song| &song.id)
                    .eq(songs.iter().map(|song| &song.id))
            {
                songs.clone_from(current);
                changed = true;
            }
            true
        });
        if changed {
            self.changed(cx);
        }
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.wanted = self.kept.all().map(|song| song.id.clone()).collect();
        self.remove_unwanted(cx);
        self.failed.retain(|id| self.wanted.contains(id));
        self.lyrics_skipped.clear();
        if let Some(folder) = &self.folder {
            let saved = store::save_later(folder, store::DOWNLOADS, self.kept.clone());
            cx.spawn(async move |this, cx| {
                if let Err(error) = saved.await {
                    let text = format!("Couldn't save the list of downloads: {error}");
                    this.update(cx, |_, cx| cx.emit(DownloadFailed(text.into())))
                        .ok();
                }
            })
            .detach();
        }
        self.start(cx);
        cx.notify();
    }

    fn remove_unwanted(&mut self, cx: &App) {
        let Some(folder) = &self.folder else {
            return;
        };
        let wanted = &self.wanted;
        let (songs, texts) = (songs_in(folder), lyrics_in(folder));
        let dropped = self.running.extract_if(|id, _| !wanted.contains(id));
        let mut unwanted: Vec<_> = dropped.map(|(id, _)| file_for(&songs, &id)).collect();
        let saved = self.saved.extract_if(|id, _| !wanted.contains(id));
        let before = unwanted.len();
        unwanted.extend(saved.map(|(id, _)| file_for(&songs, &id)));
        let removed = unwanted.len() > before;
        let lyrics = self.lyrics.extract_if(|id| !wanted.contains(id));
        unwanted.extend(lyrics.map(|id| file_for(&texts, &id)));
        for file in unwanted {
            drop(store::remove_later(file));
        }
        if removed {
            self.remove_covers(folder, cx);
        }
    }

    fn covers_of(&self, song: &Song, cx: &App) -> Vec<String> {
        let album = song.album_id.as_deref();
        let album = album.and_then(|id| self.catalog.read(cx).album(id));
        let album = album.and_then(|album| album.cover);
        song.cover.clone().into_iter().chain(album).collect()
    }

    fn remove_covers(&self, folder: &Path, cx: &App) {
        let folder = covers_in(folder);
        let used: HashSet<PathBuf> = self
            .kept
            .all()
            .flat_map(|song| self.covers_of(song, cx))
            .map(|id| file_for(&folder, &id))
            .collect();
        drop(store::run_later(folder, move |folder| {
            for file in fs::read_dir(folder).into_iter().flatten().flatten() {
                if !used.contains(&file.path()) {
                    fs::remove_file(file.path()).ok();
                }
            }
            Ok(())
        }));
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let Some((folder, quality)) = self.folder.clone().zip(self.quality) else {
            return;
        };
        if !self.ready {
            return;
        }
        self.fetch_lyrics(cx);
        while !self.stopped
            && !self.is_full()
            && self.waiting.is_none()
            && self.running.len() < AT_ONCE
        {
            let Some(song) = self.next().cloned() else {
                return;
            };
            self.attempts += 1;
            let file = file_for(&songs_in(&folder), &song.id);
            let partial = file.with_extension(format!("{}.partial", self.attempts));
            let covers = self.covers_of(&song, cx).into_iter();
            let covers = covers
                .map(|id| (file_for(&covers_in(&folder), &id), id))
                .collect();
            let backend = self.backend.clone();
            let id = song.id.clone();
            let current = self.catalog.read(cx).song(&id).unwrap_or(&song).clone();
            let percent = Arc::new(AtomicU32::new(0));
            let received = percent.clone();
            let task = cx.spawn(async move |this, cx| {
                store::settled().await.ok();
                save_covers(&backend, covers).await;
                let mut result = backend
                    .download(&current, quality, &partial, received)
                    .await;
                if result.is_ok() {
                    let partial = partial.clone();
                    let moved = store::run_later(file, move |file| {
                        fs::rename(partial, file)?;
                        Ok(())
                    });
                    if let Err(error) = moved.await {
                        result = Err(error);
                    }
                }
                if result.is_err() {
                    store::remove_later(partial).await.ok();
                }
                this.update(cx, |this, cx| this.finished(&song, result, cx))
                    .ok();
            });
            self.running.insert(id, Download { percent, task });
            self.measure(cx);
        }
    }

    fn fetch_lyrics(&mut self, cx: &mut Context<Self>) {
        if self.fetching_lyrics.is_some() {
            return;
        }
        self.fetching_lyrics = Some(cx.spawn(async move |this, cx| {
            loop {
                let next = this.update(cx, |this, _| {
                    let next = this.kept.all().find(|song| {
                        this.has(&song.id)
                            && !this.lyrics.contains(&song.id)
                            && !this.lyrics_skipped.contains(&song.id)
                    });
                    let next = next.map(|song| (song.id.clone(), this.backend.lyrics(song)));
                    if next.is_none()
                        && let Some(task) = this.fetching_lyrics.take()
                    {
                        task.detach();
                    }
                    next
                });
                let Ok(Some((id, lyrics))) = next else {
                    return;
                };
                let lyrics = lyrics.await;
                let offline = this.update(cx, |this, cx| {
                    if let Ok(lyrics) = &lyrics {
                        this.keep_lyrics(&id, lyrics);
                    }
                    let offline = lyrics.is_err() && this.catalog.read(cx).is_offline();
                    if !offline && !this.lyrics.contains(&id) {
                        this.lyrics_skipped.insert(id);
                    }
                    offline
                });
                match offline {
                    Ok(true) => cx.background_executor().timer(RETRY_AFTER).await,
                    Ok(false) => {}
                    Err(_) => return,
                }
            }
        }));
    }

    fn measure(&mut self, cx: &mut Context<Self>) {
        if self.measuring.is_some() {
            return;
        }
        self.measuring = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(MEASURE_EVERY).await;
                let finished = this.update(cx, |this, cx| {
                    let running = this.running.iter();
                    let found: HashMap<_, _> = running
                        .map(|(id, it)| (id.clone(), it.percent.load(Ordering::Relaxed)))
                        .collect();
                    let finished = found.is_empty();
                    if *this.percents.read(cx) != found {
                        this.percents.update(cx, |percents, cx| {
                            *percents = found;
                            cx.notify();
                        });
                    }
                    if finished && let Some(task) = this.measuring.take() {
                        task.detach();
                    }
                    finished
                });
                if finished.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    fn finished(&mut self, song: &Song, result: Result<u64>, cx: &mut Context<Self>) {
        if let Some(download) = self.running.remove(&song.id) {
            download.task.detach();
        }
        match result {
            Ok(size) => {
                self.saved.insert(song.id.clone(), size);
            }
            Err(error) if Problem::is_unreachable(&error) => self.retry_later(cx),
            Err(error) => {
                if error.is::<io::Error>() {
                    self.stopped = true;
                } else {
                    self.failed.insert(song.id.clone());
                }
                let text = format!("Couldn't download “{}”: {error}", song.title);
                cx.emit(DownloadFailed(text.into()));
            }
        }
        self.start(cx);
        if self.running.is_empty() {
            self.report_full(cx);
        }
        cx.notify();
    }

    fn retry_later(&mut self, cx: &mut Context<Self>) {
        self.waiting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RETRY_AFTER).await;
            this.update(cx, |this, cx| {
                if let Some(task) = this.waiting.take() {
                    task.detach();
                }
                this.start(cx);
            })
            .ok();
        }));
    }
}

fn songs_in(folder: &Path) -> PathBuf {
    folder.join("songs")
}

pub fn covers_in(folder: &Path) -> PathBuf {
    folder.join("covers")
}

fn lyrics_in(folder: &Path) -> PathBuf {
    folder.join("lyrics")
}

fn find_saved(folder: &Path, wanted: HashSet<String>) -> (HashMap<String, u64>, HashSet<String>) {
    let (songs, texts) = (songs_in(folder), lyrics_in(folder));
    remove_partial(&songs);
    let saved = wanted.iter().filter_map(|id| {
        let details = fs::metadata(file_for(&songs, id)).ok()?;
        Some((id.clone(), details.len()))
    });
    let saved = saved.collect();
    let written = |id: &String| file_for(&texts, id).exists();
    (saved, wanted.into_iter().filter(written).collect())
}

fn remove_partial(folder: &Path) {
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        if file.path().extension().is_some_and(|it| it == "partial") {
            fs::remove_file(file.path()).ok();
        }
    }
}

async fn save_covers(backend: &Backend, covers: Vec<(PathBuf, String)>) {
    for (file, id) in covers {
        if !file.exists()
            && let Ok(bytes) = backend.cover(&id, COVER_SIZE).await
        {
            covers::save(&file, &bytes).ok();
        }
    }
}
