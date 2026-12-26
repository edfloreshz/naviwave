mod index;
mod store;

use std::{path::PathBuf, sync::Arc, time::Duration};

use gpui_kit::*;
use serde::{Deserialize, Serialize};

use crate::subsonic::{Album, AlbumOrder, AlbumSource, Song, Subsonic};
use index::Index;

pub use index::SearchResults;

const CHECK_EVERY: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Default, Serialize, Deserialize)]
struct Plays {
    recent: Option<Vec<Album>>,
    most: Option<Vec<Album>>,
}

pub struct Catalog {
    subsonic: Subsonic,
    folder: Option<PathBuf>,
    index: Option<Index>,
    plays: Plays,
    error: Option<SharedString>,
    _sync: Task<()>,
}

impl Catalog {
    pub fn new(subsonic: Subsonic, folder: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            subsonic,
            folder,
            index: None,
            plays: Plays::default(),
            error: None,
            _sync: Task::ready(()),
        };
        this.sync(cx);
        this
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
        self.error = None;
        cx.notify();
        let subsonic = self.subsonic.clone();
        let folder = self.folder.clone();
        self._sync = cx.spawn(async move |this, cx| {
            let saved = cx.background_spawn({
                let folder = folder.clone();
                async move {
                    let folder = folder?;
                    let index = store::load(&folder, store::LIBRARY).map(Index::new);
                    let plays = store::load::<Plays>(&folder, store::PLAYS);
                    Some((index, plays.unwrap_or_default()))
                }
            });
            let mut modified = None;
            if let Some((index, plays)) = saved.await {
                modified = index.as_ref().and_then(Index::modified);
                let updated = this.update(cx, |this, cx| {
                    this.plays.recent = this.plays.recent.take().or(plays.recent);
                    this.plays.most = this.plays.most.take().or(plays.most);
                    if let Some(index) = index {
                        this.set(index, cx);
                    }
                });
                if updated.is_err() {
                    return;
                }
            }

            let mut synced = false;
            loop {
                if !synced || modified.is_some() {
                    let result = match subsonic.contents(modified).await {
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
                    let updated = this.update(cx, |this, cx| match result {
                        Ok(Some(index)) => this.set(index, cx),
                        Ok(None) => {}
                        Err(error) => {
                            this.error = Some(error.to_string().into());
                            cx.notify();
                        }
                    });
                    if updated.is_err() {
                        return;
                    }
                }
                cx.background_executor().timer(CHECK_EVERY).await;
            }
        });
    }

    fn set(&mut self, index: Index, cx: &mut Context<Self>) {
        self.index = Some(index);
        self.error = None;
        cx.notify();
    }
}
