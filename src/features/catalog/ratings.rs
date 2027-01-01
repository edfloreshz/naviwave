use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use gpui_kit::*;
use serde::{Deserialize, Serialize};

use super::Catalog;
use crate::{
    server::{Problem, Rated, Tries},
    store,
};

const RETRY_AFTER: Duration = Duration::from_secs(15);

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Ratings {
    recent: HashMap<String, Recent>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Recent {
    rating: u8,
    sent: bool,
    #[serde(skip)]
    time: Option<Instant>,
}

impl Ratings {
    pub fn forget_before(&mut self, synced: Instant) {
        self.recent
            .retain(|_, it| !it.sent || it.time.is_some_and(|time| time >= synced));
    }

    pub fn all(&self) -> impl Iterator<Item = (&String, u8)> {
        self.recent.iter().map(|(id, recent)| (id, recent.rating))
    }

    fn unsent(&self) -> Option<(String, u8)> {
        let mut recent = self.recent.iter();
        let (id, recent) = recent.find(|(_, recent)| !recent.sent)?;
        Some((id.clone(), recent.rating))
    }
}

impl Catalog {
    pub fn rates(&self) -> bool {
        self.backend.rates()
    }

    pub fn rating(&self, item: &Rated) -> u8 {
        if let Some(recent) = self.ratings.recent.get(item.id()) {
            return recent.rating;
        }
        let index = self.index.as_ref();
        match item {
            Rated::Song(song) => index
                .and_then(|index| index.song(&song.id))
                .map_or(song.rating, |song| song.rating),
            Rated::Album(album) => index
                .and_then(|index| index.album(&album.id))
                .map_or(album.rating, |album| album.rating),
        }
    }

    pub fn rate(&mut self, items: &[Rated], rating: u8, cx: &mut Context<Self>) {
        for item in items {
            let recent = Recent {
                rating,
                sent: false,
                time: None,
            };
            self.ratings.recent.insert(item.id().to_owned(), recent);
            if let Some(index) = &mut self.index {
                index.rate(item.id(), rating);
            }
        }
        self.save_ratings();
        self.send_ratings(cx);
        cx.notify();
    }

    pub(super) fn send_ratings(&mut self, cx: &mut Context<Self>) {
        if self.sending_ratings.is_some() || self.ratings.unsent().is_none() {
            return;
        }
        let backend = self.backend.clone();
        self.sending_ratings = Some(cx.spawn(async move |this, cx| {
            let mut tries = Tries::default();
            loop {
                let next = this.update(cx, |this, _| {
                    let next = this.ratings.unsent();
                    if next.is_none() {
                        this.sending_ratings = None;
                    }
                    next
                });
                let Ok(Some((id, rating))) = next else {
                    return;
                };
                match backend.set_rating(&id, rating).await {
                    Err(error) if Problem::is_rejected(&error) => return,
                    Err(error) if tries.may_retry(&error) => {
                        cx.background_executor().timer(RETRY_AFTER).await;
                    }
                    _ => {
                        tries = Tries::default();
                        let sent = this.update(cx, |this, _| {
                            if let Some(recent) = this.ratings.recent.get_mut(&id)
                                && recent.rating == rating
                            {
                                recent.sent = true;
                                recent.time = Some(Instant::now());
                            }
                            this.save_ratings();
                        });
                        if sent.is_err() {
                            return;
                        }
                    }
                }
            }
        }));
    }

    pub(super) fn save_ratings(&self) {
        if let Some(folder) = &self.folder {
            drop(store::save_later(
                folder,
                store::RATINGS,
                self.ratings.clone(),
            ));
        }
    }
}
