mod button;
mod page;

use std::{path::PathBuf, time::Duration};

use gpui_kit::*;
use serde::{Deserialize, Serialize};

use crate::{
    server::{Backend, Favorite, Problem, Starred, Tries},
    store,
};

pub use button::star_button;
pub use page::FavoritesPage;

const CHECK_EVERY: Duration = Duration::from_secs(5 * 60);
const RETRY_AFTER: Duration = Duration::from_secs(15);

#[derive(Clone, Serialize, Deserialize)]
struct Change {
    item: Favorite,
    starred: bool,
}

pub struct Favorites {
    backend: Backend,
    folder: Option<PathBuf>,
    starred: Option<Starred>,
    waiting: Vec<Change>,
    changes: usize,
    error: Option<SharedString>,
    sending: Option<Task<()>>,
    _refreshing: Task<()>,
}

impl Favorites {
    pub fn new(backend: Backend, folder: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let (starred, waiting) = folder
            .as_deref()
            .and_then(|folder| store::load(folder, store::FAVORITES))
            .unwrap_or_default();
        let mut this = Self {
            backend,
            folder,
            starred,
            waiting,
            changes: 0,
            error: None,
            sending: None,
            _refreshing: Task::ready(()),
        };
        this.refresh(cx);
        this.send(cx);
        this
    }

    pub fn starred(&self) -> Option<&Starred> {
        self.starred.as_ref()
    }

    pub fn error(&self) -> Option<SharedString> {
        self.error.clone()
    }

    pub fn contains(&self, item: &Favorite) -> bool {
        self.starred
            .as_ref()
            .is_some_and(|starred| starred.contains(item))
    }

    pub fn toggle(&mut self, item: &Favorite, cx: &mut Context<Self>) {
        let starred = !self.contains(item);
        self.set(std::slice::from_ref(item), starred, cx);
    }

    pub fn set(&mut self, items: &[Favorite], starred: bool, cx: &mut Context<Self>) {
        for item in items {
            if self.contains(item) == starred {
                continue;
            }
            self.starred.get_or_insert_default().set(item, starred);
            self.waiting.push(Change {
                item: item.clone(),
                starred,
            });
        }
        self.changes += 1;
        self.save();
        self.send(cx);
        cx.notify();
    }

    pub fn forget(&mut self) {
        self.folder = None;
        self.sending = None;
        self._refreshing = Task::ready(());
        self.waiting.clear();
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        cx.notify();
        let backend = self.backend.clone();
        self._refreshing = cx.spawn(async move |this, cx| {
            loop {
                let Ok(changes) = this.read_with(cx, |this, _| {
                    this.waiting.is_empty().then_some(this.changes)
                }) else {
                    return;
                };
                let Some(changes) = changes else {
                    cx.background_executor().timer(RETRY_AFTER).await;
                    continue;
                };
                let result = backend.starred().await;
                if result.as_ref().is_err_and(Problem::is_rejected) {
                    return;
                }
                let failed = result.is_err();
                let updated = this.update(cx, |this, cx| {
                    match result {
                        Ok(_) if this.changes != changes => return,
                        Ok(starred) => {
                            this.error = None;
                            if this.starred.as_ref() == Some(&starred) {
                                return;
                            }
                            this.starred = Some(starred);
                            this.save();
                        }
                        Err(error) => this.error = Some(error.to_string().into()),
                    }
                    cx.notify();
                });
                if updated.is_err() {
                    return;
                }
                cx.background_executor()
                    .timer(if failed { RETRY_AFTER } else { CHECK_EVERY })
                    .await;
            }
        });
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        if self.sending.is_some() || self.waiting.is_empty() {
            return;
        }
        let backend = self.backend.clone();
        self.sending = Some(cx.spawn(async move |this, cx| {
            let mut tries = Tries::default();
            loop {
                let next = this.update(cx, |this, cx| {
                    let next = this.waiting.first().cloned();
                    if next.is_none() {
                        this.sending = None;
                        this.refresh(cx);
                    }
                    next
                });
                let Ok(Some(change)) = next else {
                    return;
                };
                match backend.set_starred(&change.item, change.starred).await {
                    Err(error) if Problem::is_rejected(&error) => return,
                    Err(error) if tries.may_retry(&error) => {
                        cx.background_executor().timer(RETRY_AFTER).await;
                    }
                    _ => {
                        tries = Tries::default();
                        let removed = this.update(cx, |this, _| {
                            this.waiting.remove(0);
                            this.save();
                        });
                        if removed.is_err() {
                            return;
                        }
                    }
                }
            }
        }));
    }

    fn save(&self) {
        if let Some(folder) = &self.folder {
            let contents = (self.starred.clone(), self.waiting.clone());
            drop(store::save_later(folder, store::FAVORITES, contents));
        }
    }
}
