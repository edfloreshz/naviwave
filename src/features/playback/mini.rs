use std::{sync::Arc, time::Duration};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        slider::{Slider, SliderEvent, SliderState},
        window_paddings,
    },
    *,
};

use super::{Playback, shortcuts::playback_shortcuts};
use crate::{
    accent::Accent,
    dock,
    features::{
        covers::{RADIUS, tile},
        favorites::star_button,
    },
    glass,
    menu::{self, ToggleMiniPlayer},
    server::Favorite,
    titlebar::{self, REPLACES_TITLEBAR, window_handle},
    ui::{self, clock, seek_label},
};

const SIZE: Size<Pixels> = size(px(340.), px(132.));
const MARGIN: Pixels = px(24.);
const COVER: Pixels = px(72.);

pub struct CloseMiniPlayer;

impl EventEmitter<CloseMiniPlayer> for Playback {}

pub struct MiniPlayer {
    playback: Entity<Playback>,
    progress: Entity<SliderState>,
    scrubbing: bool,
    focus: FocusHandle,
    _subscriptions: [Subscription; 5],
}

impl Playback {
    pub fn toggle_mini_player(&mut self, cx: &mut Context<Self>) {
        if self.mini {
            self.close_mini_player(cx);
        } else {
            self.open_mini_player(cx);
        }
    }

    pub fn close_mini_player(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.mini) {
            cx.emit(CloseMiniPlayer);
            cx.notify();
        }
    }

    fn open_mini_player(&mut self, cx: &mut Context<Self>) {
        self.mini = true;
        let playback = cx.entity();
        let main = self.window;
        cx.defer(move |cx| {
            let display = main.update(cx, |_, window, cx| window.display(cx));
            let display = display.ok().flatten();
            let bounds = match &display {
                Some(display) => {
                    let corner = display.visible_bounds().bottom_right();
                    let origin = corner - point(SIZE.width + MARGIN, SIZE.height + MARGIN);
                    WindowBounds::Windowed(Bounds::new(origin, SIZE))
                }
                None => WindowBounds::centered(None, SIZE, cx),
            };
            let options = WindowOptions {
                window_bounds: Some(bounds),
                display_id: display.map(|display| display.id()),
                titlebar: None,
                kind: WindowKind::Floating,
                app_owns_titlebar_drag: REPLACES_TITLEBAR,
                window_decorations: titlebar::DECORATIONS,
                is_resizable: false,
                is_minimizable: false,
                window_background: glass::background(),
                app_id: Some("dev.edfloreshz.naviwave".into()),
                ..Default::default()
            };
            let view = playback.clone();
            let opened = open_window(options, cx, move |window, cx| {
                window.set_window_title("Mini Player");
                glass::reveal(window, cx);
                cx.new(|cx| MiniPlayer::new(view, main, window, cx))
            });
            cx.spawn(async move |cx| {
                let opened = opened.await;
                cx.update(|cx| match opened {
                    Ok(_) => {
                        dock::keep_floating_windows();
                        if cfg!(target_os = "macos") && playback.read(cx).mini {
                            main.update(cx, |_, window, _| window.minimize_window())
                                .ok();
                        }
                    }
                    Err(error) => playback.update(cx, |playback, cx| {
                        playback.mini = false;
                        let error = format!("Couldn't open the mini player: {error}");
                        playback.show_error(error, cx);
                    }),
                });
            })
            .detach();
        });
        cx.notify();
    }

    fn progress(&self) -> f32 {
        let duration = self.duration();
        if duration.is_zero() {
            return 0.;
        }
        (self.position().as_secs_f32() / duration.as_secs_f32()).min(1.)
    }

    fn duration(&self) -> Duration {
        self.queue
            .current()
            .map_or(Duration::ZERO, |entry| entry.song.duration)
    }
}

impl MiniPlayer {
    fn new(
        playback: Entity<Playback>,
        main: AnyWindowHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let value = playback.read(cx).progress();
        let progress = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(1.)
                .step(0.001)
                .default_value(value)
        });
        let clock = playback.read(cx).clock.clone();
        let subscriptions = [
            cx.observe_in(&playback, window, |this, _, window, cx| {
                this.follow(window, cx);
            }),
            cx.observe_in(&clock, window, |this, _, window, cx| {
                this.follow(window, cx);
            }),
            cx.subscribe_in(&playback, window, |_, _, _: &CloseMiniPlayer, window, _| {
                window.remove_window()
            }),
            cx.subscribe(&progress, |this, _, event, cx| match event {
                SliderEvent::Change(_) => this.scrubbing = true,
                SliderEvent::Release(value) => {
                    this.scrubbing = false;
                    let fraction = value.end().clamp(0., 1.);
                    this.playback.update(cx, |playback, cx| {
                        playback.seek(playback.duration().mul_f32(fraction), cx);
                    });
                }
            }),
            cx.on_release(move |this, cx| {
                this.playback.update(cx, |playback, cx| {
                    playback.mini = false;
                    cx.notify();
                });
                cx.defer(move |cx| {
                    main.update(cx, |_, window, _| window.activate_window())
                        .ok();
                });
            }),
        ];
        if !playback.read(cx).mini {
            window.defer(cx, |window, _| window.remove_window());
        }
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            playback,
            progress,
            scrubbing: false,
            focus,
            _subscriptions: subscriptions,
        }
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.scrubbing {
            let value = self.playback.read(cx).progress();
            self.progress
                .update(cx, |progress, cx| progress.set_value(value, window, cx));
        }
        cx.notify();
    }

    fn close(&self, cx: &mut Context<Self>) {
        self.playback
            .update(cx, |playback, cx| playback.close_mini_player(cx));
    }
}

impl Render for MiniPlayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let playback = self.playback.read(cx);
        let song = playback.queue.current().map(|entry| entry.song.clone());
        let idle = song.is_none();
        let unplayed = playback.queue.history_len() == 0;
        let last = idle && playback.queue.next_up().is_none();
        let (icon, label) = if playback.is_playing() {
            (IconName::Pause, "Pause")
        } else {
            (IconName::Play, "Play")
        };
        let (position, duration) = (playback.position(), playback.duration());
        let accent = Accent::of(playback.tint(cx), cx);
        let covers = playback.covers.clone();
        let favorites = playback.favorites.clone();
        let muted = cx.theme().muted_foreground;
        let cover = song.as_ref().and_then(|song| song.cover.as_deref());
        let cover = cover.and_then(|id| covers.update(cx, |covers, cx| covers.get(id, cx)));
        let star = song.clone().map(|song| {
            star_button(Favorite::Song(song), &favorites, cx)
                .small()
                .into_any_element()
        });
        let (title, artist) = match &song {
            Some(song) => (song.title.clone(), song.artist.clone()),
            None => ("Nothing playing".into(), Default::default()),
        };
        let names = div()
            .flex_1()
            .min_w_0()
            .child(
                ui::label("song-title", title)
                    .truncate()
                    .font_weight(FontWeight::MEDIUM),
            )
            .child(
                ui::label("song-artist", artist)
                    .truncate()
                    .text_xs()
                    .text_color(muted),
            );
        let back = Button::new("close-mini-player")
            .icon(IconName::Maximize2)
            .ghost()
            .xsmall()
            .tooltip("Back to Naviwave")
            .on_click(cx.listener(|this, _, _, cx| this.close(cx)));
        let transport = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                Button::new("previous")
                    .icon(IconName::SkipBack)
                    .accessibility_label("Previous")
                    .ghost()
                    .small()
                    .disabled(idle && unplayed)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.playback
                            .update(cx, |playback, cx| playback.previous(cx));
                    })),
            )
            .child(
                accent
                    .button(Button::new("toggle"), cx)
                    .icon(icon)
                    .accessibility_label(label)
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.playback.update(cx, |playback, cx| playback.toggle(cx));
                    })),
            )
            .child(
                Button::new("next")
                    .icon(IconName::SkipForward)
                    .accessibility_label("Next")
                    .ghost()
                    .small()
                    .disabled(last)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.playback.update(cx, |playback, cx| playback.skip(cx));
                    })),
            )
            .child(div().flex_1())
            .children(star);
        let progress = div()
            .flex()
            .items_center()
            .gap_3()
            .text_xs()
            .text_color(muted)
            .font_features(FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
            .child(div().flex_none().child(clock(position)))
            .child(
                div()
                    .flex_1()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        accent
                            .slider(Slider::new(&self.progress))
                            .disabled(idle)
                            .accessibility_label(seek_label(position, duration)),
                    ),
            )
            .child(div().flex_none().child(clock(duration)));
        let content = div()
            .flex()
            .flex_col()
            .justify_center()
            .gap_1()
            .size_full()
            .px_4()
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(tile(cover, COVER, Corners::all(RADIUS), cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .justify_between()
                            .flex_1()
                            .min_w_0()
                            .child(div().flex().gap_2().child(names).child(back))
                            .child(transport),
                    ),
            )
            .child(progress);
        let frame = window_paddings(window);
        let wanted = size(
            SIZE.width + frame.left + frame.right,
            SIZE.height + frame.top + frame.bottom,
        );
        if window.viewport_size() != wanted {
            window.defer(cx, move |window, _| window.resize(wanted));
        }
        playback_shortcuts(div(), &self.playback)
            .key_context(menu::LIBRARY)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &ToggleMiniPlayer, _, cx| this.close(cx)))
            .size_full()
            .bg(glass::tint(cx.theme().sidebar, window))
            .text_color(cx.theme().foreground)
            .text_sm()
            .child(window_handle("mini-player", content))
    }
}
