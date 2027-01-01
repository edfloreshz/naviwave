mod filter;
mod index;
mod ratings;

use std::{
    cmp::Reverse,
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use gpui_kit::*;
use serde::{Deserialize, Serialize};

use crate::server::{
    Album, AlbumOrder, AlbumSource, Artist, Backend, CONTENTS_VERSION, Contents, Period, Problem,
    Song,
};
use crate::{features::artists::forget_saved, store};
use index::Index;
use ratings::Ratings;

pub use filter::Filter;
pub use index::{
    ArtistAlbums, ArtistSummary, GenreSummary, PeriodSummary, SearchResults, best_named, normalize,
};

const CHECK_EVERY: Duration = Duration::from_secs(5 * 60);
const REMEMBERED_STARTS: usize = 100;
const RETRY_EVERY: Duration = Duration::from_secs(15);

#[derive(Clone, Default, Serialize, Deserialize)]
struct Plays {
    recent: Option<Vec<Album>>,
    most: Option<Vec<Album>>,
    #[serde(default)]
    started: Vec<Started>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Started {
    album: String,
    time: i64,
}

pub struct SavedCatalog {
    index: Index,
    plays: Plays,
    ratings: Ratings,
}

impl SavedCatalog {
    pub fn load(folder: &Path) -> Option<Self> {
        let mut contents: Contents = store::load(folder, store::LIBRARY)?;
        if contents.version < CONTENTS_VERSION {
            contents.modified = None;
        }
        let mut index = Index::new(contents);
        let ratings: Ratings = store::load(folder, store::RATINGS).unwrap_or_default();
        for (id, rating) in ratings.all() {
            index.rate(id, rating);
        }
        Some(Self {
            index,
            ratings,
            plays: store::load(folder, store::PLAYS).unwrap_or_default(),
        })
    }
}

pub struct Rejected(pub SharedString);
pub struct PlaysChanged;
pub struct Synced;
pub struct StartsChanged;

pub struct Catalog {
    backend: Backend,
    folder: Option<PathBuf>,
    index: Option<Index>,
    plays: Plays,
    ratings: Ratings,
    error: Option<SharedString>,
    offline: bool,
    syncing: bool,
    _sync: Task<()>,
    _counting: Task<()>,
}

impl EventEmitter<Rejected> for Catalog {}
impl EventEmitter<PlaysChanged> for Catalog {}
impl EventEmitter<Synced> for Catalog {}
impl EventEmitter<StartsChanged> for Catalog {}

impl Catalog {
    pub fn new(
        backend: Backend,
        folder: Option<PathBuf>,
        saved: Option<SavedCatalog>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (index, plays, ratings) = match saved {
            Some(saved) => (Some(saved.index), saved.plays, saved.ratings),
            None => Default::default(),
        };
        let mut this = Self {
            backend,
            folder,
            index,
            plays,
            ratings,
            error: None,
            offline: false,
            syncing: false,
            _sync: Task::ready(()),
            _counting: Task::ready(()),
        };
        this.sync(cx);
        this.send_ratings(cx);
        this
    }

    pub fn backend(&self) -> &Backend {
        &self.backend
    }

    pub fn folder(&self) -> Option<&PathBuf> {
        self.folder.as_ref()
    }

    pub fn is_offline(&self) -> bool {
        self.offline
    }

    pub fn is_syncing(&self) -> bool {
        self.syncing
    }

    pub fn counts(&self) -> Option<(usize, usize)> {
        let contents = self.index.as_ref()?.contents();
        Some((contents.songs.len(), contents.albums.len()))
    }

    pub fn cover_ids(&self) -> Vec<String> {
        let Some(contents) = self.index.as_ref().map(Index::contents) else {
            return Vec::new();
        };
        let albums = contents
            .albums
            .iter()
            .filter_map(|album| album.cover.as_ref());
        let songs = contents.songs.iter().filter_map(|song| song.cover.as_ref());
        let mut seen = HashSet::new();
        let ids = albums.chain(songs).filter(|id| seen.insert(*id));
        ids.cloned().collect()
    }

    pub fn error(&self) -> Option<SharedString> {
        self.error.clone().filter(|_| self.index.is_none())
    }

    pub fn search(&self, query: &str) -> Option<SearchResults> {
        self.index.as_ref().map(|index| index.search(query))
    }

    pub fn albums(&self, source: &AlbumSource) -> Option<Vec<Album>> {
        self.index.as_ref()?.albums(source)
    }

    pub fn artists(&self) -> Option<Vec<ArtistSummary>> {
        self.index.as_ref().map(Index::artists)
    }

    pub fn artist(&self, id: &str) -> Option<ArtistSummary> {
        let mut artists = self.artists()?.into_iter();
        artists.find(|summary| summary.artist.id == id)
    }

    pub fn picture(&self, artist: &Artist) -> Option<&String> {
        self.index.as_ref()?.picture(artist)
    }

    pub fn artist_albums(&self, artist: &Artist) -> Option<ArtistAlbums> {
        let albums = self.index.as_ref()?.artist_albums(artist);
        (!albums.own.is_empty() || !albums.appears_on.is_empty()).then_some(albums)
    }

    pub fn most_played(&self, artist: &Artist, count: usize) -> Vec<Arc<Song>> {
        let index = self.index.as_ref();
        index.map_or_else(Vec::new, |index| index.most_played(artist, count))
    }

    pub fn artist_songs(&self, artist: &Artist) -> Vec<Arc<Song>> {
        let index = self.index.as_ref();
        index.map_or_else(Vec::new, |index| index.artist_songs(artist))
    }

    pub fn genres(&self) -> Option<Vec<GenreSummary>> {
        self.index.as_ref().map(Index::genres)
    }

    pub fn genre_songs(&self, genre: &str) -> Vec<Arc<Song>> {
        let index = self.index.as_ref();
        index.map_or_else(Vec::new, |index| index.genre_songs(genre))
    }

    pub fn years(&self) -> Option<Vec<(PeriodSummary, Vec<PeriodSummary>)>> {
        self.index.as_ref().map(Index::years)
    }

    pub fn period_songs(&self, period: Period) -> Vec<Arc<Song>> {
        let index = self.index.as_ref();
        index.map_or_else(Vec::new, |index| index.period_songs(period))
    }

    pub fn album(&self, id: &str) -> Option<Album> {
        self.index.as_ref()?.album(id)
    }

    pub fn songs(&self, filter: &Filter) -> Option<Vec<Arc<Song>>> {
        Some(self.index.as_ref()?.songs(filter))
    }

    pub fn song(&self, id: &str) -> Option<&Arc<Song>> {
        self.index.as_ref()?.song(id)
    }

    pub fn count_plays(&mut self, cx: &mut Context<Self>) {
        let Some(index) = &self.index else {
            return;
        };
        let updates = self.backend.new_plays(index.album_plays());
        self._counting = cx.spawn(async move |this, cx| {
            let Ok(updates) = updates.await else {
                return;
            };
            if updates.is_empty() {
                return;
            }
            this.update(cx, |this, cx| {
                let Some(index) = &mut this.index else {
                    return;
                };
                index.update_plays(updates);
                if let Some(folder) = this.folder.clone() {
                    let contents = index.contents().clone();
                    cx.background_spawn(
                        async move { store::save(&folder, store::LIBRARY, &contents) },
                    )
                    .detach_and_log_err(cx);
                }
                cx.notify();
            })
            .ok();
        });
    }

    pub fn last_plays(&self, source: &AlbumSource) -> Option<Vec<Album>> {
        match source {
            AlbumSource::Library(AlbumOrder::Played) => self.plays.recent.clone(),
            AlbumSource::Library(AlbumOrder::MostPlayed) => self.plays.most.clone(),
            _ => None,
        }
    }

    pub fn remember_plays(
        &mut self,
        source: &AlbumSource,
        albums: &[Album],
        cx: &mut Context<Self>,
    ) {
        let last = match source {
            AlbumSource::Library(AlbumOrder::Played) => &mut self.plays.recent,
            AlbumSource::Library(AlbumOrder::MostPlayed) => &mut self.plays.most,
            _ => return,
        };
        if last.as_deref() == Some(albums) {
            return;
        }
        *last = Some(albums.to_vec());
        self.save_plays(cx);
    }

    pub fn start_album(&mut self, album: String, cx: &mut Context<Self>) {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64;
        let started = &mut self.plays.started;
        started.retain(|started| started.album != album);
        started.insert(0, Started { album, time });
        started.truncate(REMEMBERED_STARTS);
        self.save_plays(cx);
        cx.emit(StartsChanged);
    }

    pub fn with_started(&self, albums: &[Album]) -> Vec<Album> {
        let mut albums = albums.to_vec();
        for started in &self.plays.started {
            let known = albums.iter().position(|album| album.id == started.album);
            let place = known.or_else(|| {
                albums.push(self.album(&started.album)?);
                Some(albums.len() - 1)
            });
            if let Some(place) = place {
                let played = &mut albums[place].played;
                *played = (*played).max(Some(started.time));
            }
        }
        albums.sort_by_key(|album| Reverse(album.played));
        albums
    }

    fn save_plays(&self, cx: &mut Context<Self>) {
        if let Some(folder) = self.folder.clone() {
            let plays = self.plays.clone();
            cx.background_spawn(async move { store::save(&folder, store::PLAYS, &plays) })
                .detach_and_log_err(cx);
        }
    }

    pub fn album_songs(&self, album: &str) -> Option<Vec<Arc<Song>>> {
        let songs = self.index.as_ref()?.album_songs(album);
        (!songs.is_empty()).then_some(songs)
    }

    pub fn sync(&mut self, cx: &mut Context<Self>) {
        let modified = self.index.as_ref().and_then(Index::modified);
        self.sync_since(modified, cx);
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Some(folder) = self.folder.clone() {
            cx.background_spawn(async move { forget_saved(folder) })
                .detach();
        }
        self.sync_since(None, cx);
    }

    fn sync_since(&mut self, mut modified: Option<i64>, cx: &mut Context<Self>) {
        self.error = None;
        self.syncing = true;
        cx.notify();
        let backend = self.backend.clone();
        let folder = self.folder.clone();
        self._sync = cx.spawn(async move |this, cx| {
            let mut synced = false;
            let mut offline = false;
            loop {
                if !synced || modified.is_some() {
                    let started = Instant::now();
                    let result = match backend.contents(modified).await {
                        Ok(Some(contents)) => {
                            modified = contents.modified;
                            let folder = folder.clone();
                            let index = cx.background_spawn(async move {
                                if let Some(folder) = folder {
                                    store::save(&folder, store::LIBRARY, &contents).ok();
                                }
                                Index::new(contents)
                            });
                            Ok(Some(index.await))
                        }
                        Ok(None) => Ok(None),
                        Err(error) => Err(error),
                    };
                    synced |= result.is_ok();
                    offline = result.as_ref().is_err_and(Problem::is_unreachable);
                    if let Err(error) = &result
                        && Problem::is_rejected(error)
                    {
                        let rejected = Rejected(error.to_string().into());
                        this.update(cx, |_, cx| cx.emit(rejected)).ok();
                        return;
                    }
                    let updated = this.update(cx, |this, cx| {
                        let finished = std::mem::take(&mut this.syncing);
                        let changed =
                            finished || this.offline != offline || !matches!(result, Ok(None));
                        this.offline = offline;
                        this.error = None;
                        match result {
                            Ok(Some(mut index)) => {
                                this.ratings.forget_before(started);
                                this.save_ratings();
                                for (id, rating) in this.ratings.all() {
                                    index.rate(id, rating);
                                }
                                this.index = Some(index);
                                cx.emit(Synced);
                            }
                            Ok(None) => this.count_plays(cx),
                            Err(error) => this.error = Some(error.to_string().into()),
                        }
                        if changed {
                            cx.notify();
                        }
                    });
                    if updated.is_err() {
                        return;
                    }
                }
                cx.background_executor()
                    .timer(if offline { RETRY_EVERY } else { CHECK_EVERY })
                    .await;
            }
        });
    }
}
