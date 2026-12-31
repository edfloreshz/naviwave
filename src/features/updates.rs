use std::time::Duration;

use gpui_kit::*;

use crate::server::{latest_version, numbers};

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

const DOWNLOAD_PAGE: &str = "https://github.com/edfloreshz/naviwave/releases/latest";
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const RETRY_EVERY: Duration = Duration::from_secs(60 * 60);

#[derive(Clone, Copy, PartialEq)]
pub enum Check {
    NotYet,
    Checking,
    Done,
    Failed,
}

pub struct VersionSkipped(pub String);

pub struct Updates {
    automatic: bool,
    skipped: Option<String>,
    latest: Option<String>,
    check: Check,
    checks: Task<()>,
}

struct Shared(Entity<Updates>);

impl Global for Shared {}

impl EventEmitter<VersionSkipped> for Updates {}

impl Updates {
    pub fn share(updates: Entity<Self>, cx: &mut App) {
        cx.set_global(Shared(updates));
    }

    pub fn shared(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().0.clone()
    }

    pub fn new(automatic: bool, skipped: Option<String>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            automatic,
            skipped,
            latest: None,
            check: Check::NotYet,
            checks: Task::ready(()),
        };
        if automatic {
            this.check(cx);
        }
        this
    }

    pub fn set_automatic(&mut self, automatic: bool, cx: &mut Context<Self>) {
        if self.automatic == automatic {
            return;
        }
        self.automatic = automatic;
        if automatic {
            self.check(cx);
        }
        cx.notify();
    }

    pub fn check(&mut self, cx: &mut Context<Self>) {
        self.check = Check::Checking;
        cx.notify();
        self.checks = cx.spawn(async move |this, cx| {
            loop {
                let latest = latest_version().await;
                let wait = if latest.is_ok() {
                    CHECK_EVERY
                } else {
                    RETRY_EVERY
                };
                let again = this.update(cx, |this, cx| {
                    match latest {
                        Ok(version) => {
                            this.latest = Some(version);
                            this.check = Check::Done;
                        }
                        Err(_) => this.check = Check::Failed,
                    }
                    cx.notify();
                    this.automatic
                });
                if !again.unwrap_or(false) {
                    return;
                }
                cx.background_executor().timer(wait).await;
                let automatic = this.read_with(cx, |this, _| this.automatic);
                if !automatic.unwrap_or(false) {
                    return;
                }
            }
        });
    }

    pub fn state(&self) -> Check {
        self.check
    }

    pub fn available(&self) -> Option<&String> {
        let newer = |latest: &&String| numbers(latest) > numbers(CURRENT);
        self.latest.as_ref().filter(newer)
    }

    pub fn notice(&self) -> Option<&String> {
        let version = self.available().filter(|_| self.automatic)?;
        (self.skipped.as_ref() != Some(version)).then_some(version)
    }

    pub fn skip(&mut self, cx: &mut Context<Self>) {
        if let Some(version) = self.available().cloned() {
            self.skipped = Some(version.clone());
            cx.emit(VersionSkipped(version));
            cx.notify();
        }
    }
}

pub fn open_download_page(cx: &App) {
    cx.open_url(DOWNLOAD_PAGE);
}
