mod dialogs;
mod icon;
mod menu;
mod page;
mod smart;
mod smart_form;

use std::{
    collections::{HashSet, VecDeque},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use gpui_kit::*;

use super::{
    catalog::{Catalog, Filter},
    favorites::Favorites,
};
use crate::{
    config,
    server::{Backend, Playlist, PlaylistChange, Problem, Song},
    store,
};

pub use dialogs::{confirm_delete, name_new, rename};
pub use icon::playlist_icon;
pub use menu::{add_button, add_items, add_missing};
pub use page::{DraggedSong, PlaylistPage};
pub use smart_form::{edit_smart, new_smart};

use smart::{Rules, SmartPlaylist};

const CHECK_EVERY: Duration = Duration::from_secs(5 * 60);
const RETRY_AFTER: Duration = Duration::from_secs(15);

pub enum PlaylistsEvent {
    Created(String),
    Deleted(String),
    Failed(SharedString),
}

struct Change {
    before: Playlist,
    change: PlaylistChange,
}

pub struct Playlists {
    backend: Backend,
    folder: Option<PathBuf>,
    catalog: Entity<Catalog>,
    favorites: Entity<Favorites>,
    playlists: Vec<Playlist>,
    smart: Vec<SmartPlaylist>,
    waiting: VecDeque<Change>,
    changes: usize,
    loaded: bool,
    error: Option<SharedString>,
    sending: Option<Task<()>>,
    filling: Task<()>,
    _refreshing: Task<()>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<PlaylistsEvent> for Playlists {}

impl Playlists {
    pub fn new(
        backend: Backend,
        folder: Option<PathBuf>,
        catalog: Entity<Catalog>,
        favorites: Entity<Favorites>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = [
            cx.observe(&catalog, |this, _, cx| this.fill_smart(cx)),
            cx.observe(&favorites, |this, _, cx| this.fill_smart(cx)),
        ];
        let smart = config::folder().ok();
        let smart = smart.and_then(|folder| store::load(&folder, store::SMART_PLAYLISTS));
        let mut this = Self {
            backend,
            catalog,
            favorites,
            smart: smart.unwrap_or_default(),
            playlists: folder
                .as_deref()
                .and_then(|folder| store::load(folder, store::PLAYLISTS))
                .unwrap_or_default(),
            folder,
            waiting: VecDeque::new(),
            changes: 0,
            loaded: false,
            error: None,
            sending: None,
            filling: Task::ready(()),
            _refreshing: Task::ready(()),
            _subscriptions: subscriptions,
        };
        this.fill_smart(cx);
        this.refresh(cx);
        this
    }

    pub fn all(&self) -> &[Playlist] {
        &self.playlists
    }

    pub fn get(&self, id: &str) -> Option<&Playlist> {
        self.playlists.iter().find(|playlist| playlist.id == id)
    }

    pub fn catalog(&self) -> &Entity<Catalog> {
        &self.catalog
    }

    pub fn smart(&self, id: &str) -> Option<&SmartPlaylist> {
        self.smart.iter().find(|playlist| playlist.id == id)
    }

    pub fn matching(&self, rules: &Rules, cx: &App) -> Option<Vec<Arc<Song>>> {
        let songs = self.catalog.read(cx).songs(&Filter::default())?;
        Some(rules.choose(songs, &self.starred_songs(cx)))
    }

    fn starred_songs(&self, cx: &App) -> HashSet<String> {
        let starred = self.favorites.read(cx).starred();
        let songs = starred.into_iter().flat_map(|starred| &starred.songs);
        songs.map(|song| song.id.clone()).collect()
    }

    pub fn save_smart(&mut self, playlist: SmartPlaylist, cx: &mut Context<Self>) {
        let id = playlist.id.clone();
        let known = self.smart.iter_mut().find(|known| known.id == id);
        let new = known.is_none();
        match known {
            Some(known) => *known = playlist,
            None => self.smart.push(playlist),
        }
        self.keep_smart(cx);
        self.fill_smart(cx);
        if new {
            cx.emit(PlaylistsEvent::Created(id));
        }
    }

    fn delete_smart(&mut self, id: &str, cx: &mut Context<Self>) {
        self.smart.retain(|playlist| playlist.id != id);
        self.keep_smart(cx);
        self.fill_smart(cx);
        cx.emit(PlaylistsEvent::Deleted(id.to_owned()));
    }

    fn keep_smart(&self, cx: &mut Context<Self>) {
        let saved = config::folder()
            .map(|folder| store::save_later(&folder, store::SMART_PLAYLISTS, self.smart.clone()));
        cx.spawn(async move |this, cx| {
            let saved = async { saved?.await };
            if let Err(error) = saved.await {
                this.update(cx, |this, cx| {
                    this.failed("save your smart playlists", &error, cx);
                })
                .ok();
            }
        })
        .detach();
    }

    fn fill_smart(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let known = std::mem::take(&mut self.playlists);
        let (mut smart, playlists): (Vec<_>, Vec<_>) =
            known.into_iter().partition(Playlist::is_smart);
        self.playlists = playlists;
        self.playlists.extend(self.smart.iter().map(|it| {
            let known = smart.iter_mut().find(|known| known.id == it.id);
            it.playlist(known.and_then(|known| known.songs.take()))
        }));
        self.sort();
        self.filling = Task::ready(());
        if self.smart.is_empty() {
            return;
        }
        let Some(songs) = self.catalog.read(cx).songs(&Filter::default()) else {
            return;
        };
        let (smart, starred) = (self.smart.clone(), self.starred_songs(cx));
        let filled = cx.background_spawn(async move {
            let fill = |it: &SmartPlaylist| {
                let songs = it.rules.choose(songs.clone(), &starred);
                it.playlist(Some(songs))
            };
            smart.iter().map(fill).collect::<Vec<_>>()
        });
        self.filling = cx.spawn(async move |this, cx| {
            let filled = filled.await;
            this.update(cx, |this, cx| {
                this.playlists.retain(|playlist| !playlist.is_smart());
                this.playlists.extend(filled);
                this.sort();
                cx.notify();
            })
            .ok();
        });
    }

    pub fn error(&self) -> Option<SharedString> {
        self.error.clone()
    }

    pub fn forget(&mut self) {
        self.folder = None;
        self.sending = None;
        self._refreshing = Task::ready(());
        self.waiting.clear();
    }

    pub fn create(
        &mut self,
        name: String,
        songs: Vec<Arc<Song>>,
        open: bool,
        cx: &mut Context<Self>,
    ) {
        let created = self.backend.create_playlist(&name, &songs);
        cx.spawn(async move |this, cx| {
            let created = created.await;
            this.update(cx, |this, cx| {
                match created {
                    Ok(playlist) => {
                        this.changes += 1;
                        let id = playlist.id.clone();
                        this.store(playlist);
                        if open {
                            cx.emit(PlaylistsEvent::Created(id));
                        }
                    }
                    Err(error) => this.failed(&format!("create “{name}”"), &error, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn change(&mut self, id: &str, change: PlaylistChange, cx: &mut Context<Self>) {
        let Some(index) = self.playlists.iter().position(|it| it.id == id) else {
            return;
        };
        if self.playlists[index].is_smart() {
            if matches!(change, PlaylistChange::Delete) {
                self.delete_smart(id, cx);
            }
            return;
        }
        self.waiting.push_back(Change {
            before: self.playlists[index].clone(),
            change: change.clone(),
        });
        self.changes += 1;
        if matches!(change, PlaylistChange::Delete) {
            self.playlists.remove(index);
            cx.emit(PlaylistsEvent::Deleted(id.to_owned()));
        } else {
            self.playlists[index].apply(change);
            self.sort();
        }
        self.send(cx);
        cx.notify();
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        cx.notify();
        let backend = self.backend.clone();
        self._refreshing = cx.spawn(async move |this, cx| {
            loop {
                let Ok(changes) = this.read_with(cx, |this, _| this.changes) else {
                    return;
                };
                let result = backend.playlists().await;
                if result.as_ref().is_err_and(Problem::is_rejected) {
                    return;
                }
                let failed = result.is_err();
                let outdated = this.update(cx, |this, cx| {
                    let outdated = match result {
                        Ok(_) if !this.is_settled(changes) => return None,
                        Ok(found) => {
                            this.error = None;
                            this.loaded = true;
                            this.merge(found)
                        }
                        Err(error) => {
                            this.error = Some(error.to_string().into());
                            Vec::new()
                        }
                    };
                    this.fill_smart(cx);
                    Some(outdated)
                });
                let Ok(outdated) = outdated else { return };
                let Some(outdated) = outdated else {
                    cx.background_executor().timer(RETRY_AFTER).await;
                    continue;
                };
                let mut missed = failed;
                for id in outdated {
                    let playlist = backend.playlist(&id).await;
                    let updated = this.update(cx, |this, cx| {
                        if !this.is_settled(changes) {
                            return false;
                        }
                        match playlist {
                            Ok(playlist) => this.store(playlist),
                            Err(_) => missed = true,
                        }
                        cx.notify();
                        true
                    });
                    match updated {
                        Ok(true) => {}
                        Ok(false) => {
                            missed = true;
                            break;
                        }
                        Err(_) => return,
                    }
                }
                cx.background_executor()
                    .timer(if missed { RETRY_AFTER } else { CHECK_EVERY })
                    .await;
            }
        });
    }

    pub fn is_up_to_date(&self) -> bool {
        self.loaded && self.waiting.is_empty()
    }

    fn is_settled(&self, changes: usize) -> bool {
        self.changes == changes && self.waiting.is_empty()
    }

    fn merge(&mut self, found: Vec<Playlist>) -> Vec<String> {
        let mut outdated = Vec::new();
        let mut known = std::mem::take(&mut self.playlists);
        self.playlists = found
            .into_iter()
            .map(|mut playlist| {
                let old = known.iter_mut().find(|old| old.id == playlist.id);
                let (songs, changed) = old
                    .map(|old| (old.songs.take(), old.changed.take()))
                    .unwrap_or_default();
                if songs.is_none()
                    || changed.is_none()
                    || changed != playlist.changed
                    || !playlist.editable
                {
                    outdated.push(playlist.id.clone());
                    playlist.changed = changed;
                }
                if let Some(songs) = &songs {
                    playlist.count = songs.len();
                }
                playlist.songs = songs;
                playlist
            })
            .collect();
        self.playlists
            .extend(known.into_iter().filter(Playlist::is_smart));
        self.sort();
        self.save();
        outdated
    }

    fn store(&mut self, playlist: Playlist) {
        self.playlists.retain(|it| it.id != playlist.id);
        self.playlists.push(playlist);
        self.sort();
        self.save();
    }

    fn sort(&mut self) {
        self.playlists
            .sort_by_cached_key(|playlist| playlist.name.to_lowercase());
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        if self.sending.is_some() || self.waiting.is_empty() {
            return;
        }
        let backend = self.backend.clone();
        self.sending = Some(cx.spawn(async move |this, cx| {
            loop {
                let request = this.read_with(cx, |this, _| {
                    let next = this.waiting.front()?;
                    let songs = next.before.songs.as_deref();
                    Some(backend.change_playlist(&next.before.id, songs, &next.change))
                });
                let Ok(Some(request)) = request else { return };
                let result = request.await;
                let more = this.update(cx, |this, cx| {
                    let Some(sent) = this.waiting.pop_front() else {
                        return false;
                    };
                    match result {
                        Ok(playlist) => {
                            let mut waiting = this.waiting.iter();
                            let pending = waiting.any(|it| it.before.id == sent.before.id);
                            if let Some(playlist) = playlist.filter(|_| !pending) {
                                this.store(playlist);
                            }
                            this.save();
                        }
                        Err(error) => {
                            while let Some(change) = this.waiting.pop_back() {
                                this.store(change.before);
                            }
                            this.store(Playlist {
                                changed: None,
                                ..sent.before
                            });
                            this.failed(sent.change.describe(), &error, cx);
                            this.refresh(cx);
                        }
                    }
                    if this.waiting.is_empty() {
                        this.sending = None;
                    }
                    cx.notify();
                    !this.waiting.is_empty()
                });
                if !more.unwrap_or(false) {
                    return;
                }
            }
        }));
    }

    fn failed(&self, what: &str, error: &anyhow::Error, cx: &mut Context<Self>) {
        let text = format!("Couldn't {what}: {error}");
        cx.emit(PlaylistsEvent::Failed(text.into()));
    }

    fn save(&self) {
        if let Some(folder) = &self.folder
            && self.waiting.is_empty()
        {
            let playlists = self.playlists.iter().filter(|it| !it.is_smart());
            let playlists: Vec<_> = playlists.cloned().collect();
            drop(store::save_later(folder, store::PLAYLISTS, playlists));
        }
    }
}
