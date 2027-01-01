use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui_kit::*;
use serde::{Deserialize, Serialize};

use crate::{
    server::{Backend, Problem, Song, Tries},
    store,
};

const RETRY_AFTER: Duration = Duration::from_secs(30);
const LONGEST_WAIT: Duration = Duration::from_secs(4 * 60);

pub struct PlaysReported;

#[derive(Clone, Serialize, Deserialize)]
struct Play {
    song: String,
    time: i64,
}

pub struct Plays {
    backend: Backend,
    folder: Option<PathBuf>,
    waiting: Vec<Play>,
    sending: Option<Task<()>>,
    enabled: bool,
}

impl EventEmitter<PlaysReported> for Plays {}

impl Plays {
    pub fn new(backend: Backend, folder: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let waiting = folder
            .as_deref()
            .and_then(|folder| store::load(folder, store::UNSENT))
            .unwrap_or_default();
        let mut this = Self {
            backend,
            folder,
            waiting,
            sending: None,
            enabled: true,
        };
        this.send(cx);
        this
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn announce(&self, song: &Song, cx: &mut Context<Self>) {
        if !self.enabled {
            return;
        }
        let announced = self.backend.now_playing(&song.id);
        cx.background_spawn(async move { announced.await.ok() })
            .detach();
    }

    pub fn record(&mut self, song: &Song, heard: Duration, cx: &mut Context<Self>) {
        if !self.enabled {
            return;
        }
        let started = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .saturating_sub(heard);
        self.waiting.push(Play {
            song: song.id.clone(),
            time: started.as_millis() as i64,
        });
        self.save();
        self.send(cx);
    }

    pub fn forget(&mut self) {
        self.folder = None;
        self.sending = None;
        self.waiting.clear();
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        if self.sending.is_some() || self.waiting.is_empty() {
            return;
        }
        let backend = self.backend.clone();
        self.sending = Some(cx.spawn(async move |this, cx| {
            let mut reported = false;
            let mut tries = Tries::default();
            loop {
                let next = this.update(cx, |this, cx| {
                    let next = this.waiting.first().cloned();
                    if next.is_none() {
                        this.sending = None;
                        if reported {
                            cx.emit(PlaysReported);
                        }
                    }
                    next
                });
                let Ok(Some(play)) = next else {
                    return;
                };
                let result = backend.report_play(&play.song, play.time).await;
                reported |= result.is_ok();
                match result {
                    Err(error) if Problem::is_rejected(&error) => return,
                    Err(error) if tries.may_retry(&error) => {
                        if std::mem::take(&mut reported)
                            && this.update(cx, |_, cx| cx.emit(PlaysReported)).is_err()
                        {
                            return;
                        }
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
            drop(store::save_later(
                folder,
                store::UNSENT,
                self.waiting.clone(),
            ));
        }
    }
}

pub fn counts_after(song: &Song) -> Duration {
    if song.duration.is_zero() {
        LONGEST_WAIT
    } else {
        (song.duration / 2).min(LONGEST_WAIT)
    }
}
