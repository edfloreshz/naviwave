mod index;
mod store;

use std::{path::PathBuf, sync::Arc, time::Duration};

use gpui_kit::*;

use crate::subsonic::{Song, Subsonic};
use index::Index;

pub use index::SearchResults;

const CHECK_EVERY: Duration = Duration::from_secs(5 * 60);

pub struct Catalog {
    subsonic: Subsonic,
    folder: Option<PathBuf>,
    index: Option<Index>,
    error: Option<SharedString>,
    _sync: Task<()>,
}

impl Catalog {
    pub fn new(subsonic: Subsonic, folder: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            subsonic,
            folder,
            index: None,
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
                async move { store::load(&folder?).map(Index::new) }
            });
            let mut modified = None;
            if let Some(index) = saved.await {
                modified = index.modified();
                if this.update(cx, |this, cx| this.set(index, cx)).is_err() {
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
                                    store::save(&folder, &contents).ok();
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
