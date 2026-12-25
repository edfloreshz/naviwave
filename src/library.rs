use std::{sync::Arc, time::Duration};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Icon,
        input::{InputEvent, InputState},
        slider::{SliderEvent, SliderState},
    },
    prelude::FluentBuilder as _,
    *,
};

use crate::{
    browse::Grid,
    config::Account,
    covers::Covers,
    pages::{Page, Pages},
    player::{Player, Snapshot, Source},
    queue::{Entry, Queue},
    sidebar::SIDEBAR_WIDTH,
    subsonic::{AlbumOrder, AlbumSource, Server, Song, Subsonic},
};

const TICK: Duration = Duration::from_millis(100);
const PREFETCH: Duration = Duration::from_secs(20);
const RESTART_AFTER: Duration = Duration::from_secs(3);

pub enum LibraryEvent {
    SignOut,
    Volume(f32),
}

pub struct Library {
    pub subsonic: Subsonic,
    pub account: Account,
    pub host: SharedString,
    pub covers: Covers,
    pub pages: Pages,
    pub search: Entity<InputState>,
    pub queue: Queue,
    pub show_queue: bool,
    pub queue_scroll: UniformListScrollHandle,
    pub progress: Entity<SliderState>,
    pub volume: Entity<SliderState>,
    pub error: Option<SharedString>,
    player: Player,
    snapshot: Snapshot,
    scrubbing: bool,
    loading: bool,
    request: usize,
    next: Option<u64>,
    next_failed: bool,
    dropped: Option<u64>,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<LibraryEvent> for Library {}

impl Library {
    pub fn new(
        subsonic: Subsonic,
        player: Player,
        account: Account,
        volume: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        player.set_volume(volume);
        let slider = |value: f32| {
            SliderState::new()
                .min(0.)
                .max(1.)
                .step(0.001)
                .default_value(value)
        };
        let progress = cx.new(|_| slider(0.));
        let volume = cx.new(|_| slider(volume));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let subscriptions = [
            cx.subscribe(&search, |this, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    this.search_changed(cx);
                }
            }),
            cx.subscribe(&progress, |this, _, event, cx| match event {
                SliderEvent::Change(_) => this.scrubbing = true,
                SliderEvent::Release(value) => {
                    this.scrubbing = false;
                    this.seek(value.end(), cx);
                }
            }),
            cx.subscribe(&volume, |this, _, event, cx| match event {
                SliderEvent::Change(value) => this.player.set_volume(value.end()),
                SliderEvent::Release(value) => {
                    this.player.set_volume(value.end());
                    cx.emit(LibraryEvent::Volume(value.end()));
                }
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

        let mut this = Self {
            snapshot: player.snapshot(),
            subsonic,
            host: Server::from_url(&account.url).host().into(),
            account,
            covers: Covers::default(),
            pages: Pages::new(Page::Albums(Grid::new(AlbumSource::Library(
                AlbumOrder::Name,
            )))),
            search,
            queue: Queue::default(),
            show_queue: false,
            queue_scroll: UniformListScrollHandle::new(),
            progress,
            volume,
            error: None,
            player,
            scrubbing: false,
            loading: false,
            request: 0,
            next: None,
            next_failed: false,
            dropped: None,
            _subscriptions: subscriptions,
        };
        let (root, _) = this.pages.current();
        this.load_albums(root, cx);
        this
    }

    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        self.covers.clear(cx);
        cx.emit(LibraryEvent::SignOut);
    }

    pub fn play_all(&mut self, songs: &[Arc<Song>], start: usize, cx: &mut Context<Self>) {
        if let Some(id) = self.queue.replace(songs, start) {
            self.play(id, cx);
        }
    }

    pub fn enqueue(&mut self, songs: &[Arc<Song>], cx: &mut Context<Self>) {
        let idle = self.queue.current().is_none();
        self.edit_queue(cx, |queue| queue.append(songs));
        if idle && let Some(id) = self.queue.entries().first().map(|entry| entry.id) {
            self.play(id, cx);
        }
    }

    pub fn edit_queue(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Queue)) {
        edit(&mut self.queue);
        if self.next.is_some() && self.next != self.queue.following().map(|entry| entry.id) {
            self.request += 1;
            self.player.clear_queue();
            self.dropped = self.next.take();
        }
        cx.notify();
    }

    pub fn play(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(entry) = self.queue.get(id).cloned() else {
            return;
        };
        self.queue.select(id);
        self.request += 1;
        self.next = None;
        self.dropped = None;
        self.loading = true;
        self.error = None;
        self.player.set_paused(true);
        self.fetch(&entry, cx, |this, source| {
            this.loading = false;
            if let Some(source) = source {
                this.player.load(source);
            }
        });
        cx.notify();
    }

    fn fetch(
        &mut self,
        entry: &Entry,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Option<Source>) + 'static,
    ) {
        let request = self.request;
        let source = self.subsonic.open(entry.id, &entry.song);
        cx.spawn(async move |this, cx| {
            let source = source.await;
            this.update(cx, |this, cx| {
                if this.request != request {
                    return;
                }
                let source = source
                    .map_err(|error| this.error = Some(error.to_string().into()))
                    .ok();
                then(this, source);
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
    }

    fn is_loaded(&self) -> bool {
        !self.loading
            && self.snapshot.track.is_some()
            && self.snapshot.track == self.queue.current().map(|entry| entry.id)
    }

    pub fn is_playing(&self) -> bool {
        self.loading || (self.is_loaded() && !self.snapshot.finished && !self.player.is_paused())
    }

    pub fn position(&self) -> Duration {
        if self.is_loaded() {
            self.snapshot.position
        } else {
            Duration::ZERO
        }
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        if self.is_loaded() && !self.snapshot.finished {
            self.player.set_paused(!self.player.is_paused());
            cx.notify();
        } else if let Some(id) = self.queue.current().map(|entry| entry.id) {
            self.play(id, cx);
        }
    }

    pub fn previous(&mut self, cx: &mut Context<Self>) {
        let target = match self.queue.previous() {
            Some(entry) if self.position() < RESTART_AFTER => Some(entry.id),
            _ => self.queue.current().map(|entry| entry.id),
        };
        if let Some(id) = target {
            self.play(id, cx);
        }
    }

    pub fn skip(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.queue.following().map(|entry| entry.id) {
            self.play(id, cx);
        }
    }

    fn seek(&mut self, fraction: f32, cx: &mut Context<Self>) {
        if !self.is_loaded() {
            return;
        }
        let Some(entry) = self.queue.current() else {
            return;
        };
        let position = entry.song.duration.mul_f32(fraction.clamp(0., 1.));
        if self.snapshot.finished {
            self.play(entry.id, cx);
        } else {
            self.player.seek(entry.id, position);
        }
    }

    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(error) = self.player.take_error() {
            self.error = Some(error.into());
            cx.notify();
        }
        let snapshot = self.player.snapshot();
        if snapshot != self.snapshot {
            self.snapshot = snapshot;
            cx.notify();
        }
        self.advance(cx);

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

    fn advance(&mut self, cx: &mut Context<Self>) {
        let playing = self.snapshot.track;
        if self.loading || playing.is_none() {
            return;
        }
        if playing == self.next {
            self.queue.select(self.next.take().unwrap_or_default());
            cx.notify();
        } else if playing == self.dropped {
            self.dropped = None;
            self.player.set_paused(true);
            return self.skip(cx);
        }
        if !self.is_loaded() {
            return;
        }

        let Some(next) = self.queue.following().cloned() else {
            return;
        };
        if self.next == Some(next.id) {
            if self.next_failed && self.snapshot.finished {
                self.play(next.id, cx);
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
                self.play(next.id, cx);
            }
        } else if remaining < PREFETCH {
            self.next = Some(next.id);
            self.next_failed = false;
            self.fetch(&next, cx, |this, source| match source {
                Some(source) => this.player.enqueue(source),
                None => this.next_failed = true,
            });
        }
    }

    pub fn cover(&mut self, id: Option<&str>, size: Pixels, cx: &mut Context<Self>) -> Div {
        let image = id.and_then(|id| self.covers.get(id, &self.subsonic, cx));
        div()
            .flex_none()
            .size(size)
            .rounded(px(6.))
            .overflow_hidden()
            .bg(cx.theme().muted)
            .flex()
            .items_center()
            .justify_center()
            .when(image.is_none(), |cover| {
                cover.child(
                    Icon::new(IconName::Music)
                        .size(size * 0.3)
                        .text_color(cx.theme().muted_foreground.opacity(0.5)),
                )
            })
            .when_some(image, |cover, image| {
                cover.child(
                    img(ImageSource::Render(image))
                        .size_full()
                        .rounded(px(6.))
                        .object_fit(ObjectFit::Cover),
                )
            })
    }
}

impl Render for Library {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut width = window.viewport_size().width - SIDEBAR_WIDTH;
        if self.show_queue {
            width -= crate::playing::QUEUE_WIDTH;
        }
        let page = match self.pages.current() {
            (id, Page::Albums(_)) => self.album_grid(id, width, cx),
            (id, Page::Album(_)) => self.album_page(id, cx),
            (_, Page::Search(_)) => self.search_results(width, cx),
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(cx))
                    .child(div().flex_1().min_w_0().h_full().child(page))
                    .when(self.show_queue, |row| row.child(self.queue_panel(cx))),
            )
            .child(self.player_bar(cx))
    }
}

pub fn clock(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}
