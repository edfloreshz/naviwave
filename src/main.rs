mod mp3;
mod mp4;
mod player;
mod remote;
mod subsonic;

use std::{ops::Range, time::Duration};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        slider::{Slider, SliderEvent, SliderState},
    },
    prelude::FluentBuilder as _,
    *,
};

use player::{Player, Snapshot};
use subsonic::{Song, Subsonic};

const TICK: Duration = Duration::from_millis(100);
const PREFETCH: Duration = Duration::from_secs(20);

struct App {
    subsonic: Subsonic,
    player: Player,
    songs: Vec<Song>,
    selected: Option<usize>,
    queued: Option<usize>,
    request: usize,
    snapshot: Snapshot,
    progress: Entity<SliderState>,
    scrubbing: bool,
    status: SharedString,
    _subscription: Subscription,
}

impl App {
    fn new(
        subsonic: Subsonic,
        player: Player,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let progress = cx.new(|_| SliderState::new().min(0.).max(1.).step(0.001));
        let subscription = cx.subscribe_in(&progress, window, |this, _, event, _, _| match event {
            SliderEvent::Change(_) => this.scrubbing = true,
            SliderEvent::Release(value) => {
                this.scrubbing = false;
                if let Some(song) = this.current() {
                    let position = song.duration as f64 * value.end() as f64;
                    this.player.seek(Duration::from_secs_f64(position));
                }
            }
        });

        let songs = subsonic.songs();
        cx.spawn(async move |this, cx| {
            let songs = songs.await;
            this.update(cx, |this, cx| {
                match songs {
                    Ok(songs) => {
                        this.status = format!("{} songs", songs.len()).into();
                        this.songs = songs;
                    }
                    Err(error) => this.status = format!("{error:#}").into(),
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);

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

        Self {
            snapshot: player.snapshot(),
            subsonic,
            player,
            songs: Vec::new(),
            selected: None,
            queued: None,
            request: 0,
            progress,
            scrubbing: false,
            status: "Loading library…".into(),
            _subscription: subscription,
        }
    }

    fn current(&self) -> Option<&Song> {
        self.songs.get(self.selected?)
    }

    fn play(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selected = Some(index);
        self.queued = None;
        self.request += 1;
        self.open(index, cx, |player, source| player.load(source));
        cx.notify();
    }

    fn open(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Player, player::Source) + 'static,
    ) {
        let Some(song) = self.songs.get(index) else {
            return;
        };
        let request = self.request;
        let source = self.subsonic.open(index as u64, song);
        cx.spawn(async move |this, cx| {
            let source = source.await;
            this.update(cx, |this, cx| {
                if this.request != request {
                    if let Ok(source) = source {
                        drop(source);
                    }
                    return;
                }
                match source {
                    Ok(source) => then(&mut this.player, source),
                    Err(error) => this.status = format!("{error:#}").into(),
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_none() || self.snapshot.finished {
            self.play(self.selected.unwrap_or_default(), cx);
        } else {
            self.player.set_paused(!self.player.is_paused());
            cx.notify();
        }
    }

    fn skip(&mut self, offset: isize, cx: &mut Context<Self>) {
        let target = self
            .selected
            .and_then(|index| index.checked_add_signed(offset))
            .filter(|index| *index < self.songs.len());
        if let Some(index) = target {
            self.play(index, cx);
        }
    }

    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(error) = self.player.take_error() {
            self.status = error.into();
            cx.notify();
        }

        let snapshot = self.player.snapshot();
        if snapshot == self.snapshot {
            return;
        }
        self.snapshot = snapshot;

        let playing = snapshot.track.map(|track| track as usize);
        if playing.is_some() && playing == self.queued {
            self.selected = self.queued.take();
        }

        if let Some(song) = self.current().filter(|_| playing == self.selected) {
            let duration = Duration::from_secs(song.duration);
            let next = self.selected.map(|index| index + 1);
            if !self.scrubbing && !duration.is_zero() {
                let value = snapshot.position.as_secs_f32() / duration.as_secs_f32();
                self.progress.update(cx, |progress, cx| {
                    progress.set_value(value.min(1.), window, cx)
                });
            }
            if self.queued.is_none()
                && next.is_some_and(|next| next < self.songs.len())
                && duration.saturating_sub(snapshot.position) < PREFETCH
            {
                self.queued = next;
                self.open(next.unwrap(), cx, |player, source| player.enqueue(source));
            }
        }
        cx.notify();
    }

    fn rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        range
            .map(|index| {
                let song = &self.songs[index];
                let selected = self.selected == Some(index);
                let hover = cx.theme().list_hover;
                div()
                    .id(index)
                    .flex()
                    .items_center()
                    .w_full()
                    .h(px(44.))
                    .px_4()
                    .gap_4()
                    .when(selected, |row| row.bg(cx.theme().list_active))
                    .hover(move |row| row.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.play(index, cx)))
                    .child(div().flex_1().truncate().child(song.title.clone()))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{} — {}", song.artist, song.album)),
                    )
                    .child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(clock(Duration::from_secs(song.duration))),
                    )
            })
            .collect()
    }
}

impl Render for App {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self
            .current()
            .map_or(SharedString::default(), |song| song.title.clone().into());
        let duration = self
            .current()
            .map_or(Duration::ZERO, |song| Duration::from_secs(song.duration));
        let paused = self.selected.is_none() || self.snapshot.finished || self.player.is_paused();
        let idle = self.songs.is_empty();

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .text_sm()
            .child(uniform_list("songs", self.songs.len(), cx.processor(Self::rows)).flex_1())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_4()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        div().flex().justify_between().child(title).child(
                            div()
                                .text_color(cx.theme().muted_foreground)
                                .child(self.status.clone()),
                        ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                Button::new("previous")
                                    .icon(IconName::SkipBack)
                                    .ghost()
                                    .small()
                                    .disabled(idle)
                                    .on_click(cx.listener(|this, _, _, cx| this.skip(-1, cx))),
                            )
                            .child(
                                Button::new("toggle")
                                    .icon(if paused {
                                        IconName::Play
                                    } else {
                                        IconName::Pause
                                    })
                                    .primary()
                                    .disabled(idle)
                                    .on_click(cx.listener(|this, _, _, cx| this.toggle(cx))),
                            )
                            .child(
                                Button::new("next")
                                    .icon(IconName::SkipForward)
                                    .ghost()
                                    .small()
                                    .disabled(idle)
                                    .on_click(cx.listener(|this, _, _, cx| this.skip(1, cx))),
                            )
                            .child(clock(self.snapshot.position))
                            .child(div().flex_1().child(Slider::new(&self.progress)))
                            .child(clock(duration)),
                    ),
            )
    }
}

fn clock(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn main() -> anyhow::Result<()> {
    let subsonic = Subsonic::from_env()?;
    let player = Player::open_default()?;

    application()
        .with_assets(assets::AllAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            init(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(900.), px(600.)), cx)),
                ..Default::default()
            };
            open_window(options, cx, |window, cx| {
                cx.new(|cx| App::new(subsonic, player, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
    Ok(())
}
