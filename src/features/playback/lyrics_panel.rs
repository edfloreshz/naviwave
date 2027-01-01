use std::time::{Duration, Instant};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        scroll::ScrollableElement as _,
    },
    prelude::FluentBuilder as _,
    *,
};

use super::{Panel, Playback};
use crate::{
    server::Lyrics,
    titlebar::{HEADER_HEIGHT, Side, window_controls, window_handle},
    ui::{heading, label},
};

const LEAD: Duration = Duration::from_millis(200);
const HANDS_OFF: Duration = Duration::from_secs(4);
const GLIDE: f32 = 0.18;

#[derive(Default)]
enum State {
    #[default]
    Loading,
    Found(Lyrics),
    Missing,
    Failed(SharedString),
}

#[derive(Default)]
pub struct ShownLyrics {
    song: Option<String>,
    state: State,
    line: Option<usize>,
    scrolled: Option<Instant>,
    scroll: ScrollHandle,
    loading: Option<Task<()>>,
}

impl Playback {
    pub fn follow_lyrics(&mut self, cx: &mut Context<Self>) {
        if self.panel != Some(Panel::Lyrics) {
            return;
        }
        let song = self.queue.current().map(|entry| &entry.song.id);
        if self.lyrics.song.as_ref() != song {
            self.load_lyrics(cx);
        }
        let line = match &self.lyrics.state {
            State::Found(lyrics) => lyrics.line_at(self.position() + LEAD),
            _ => None,
        };
        let expired = |at: &mut Instant| at.elapsed() >= HANDS_OFF;
        let released = self.lyrics.scrolled.take_if(expired).is_some();
        if self.lyrics.line != line || released {
            self.lyrics.line = line;
            cx.notify();
        }
    }

    fn load_lyrics(&mut self, cx: &mut Context<Self>) {
        let song = self.queue.current().map(|entry| entry.song.clone());
        self.lyrics = ShownLyrics {
            song: song.as_ref().map(|song| song.id.clone()),
            ..ShownLyrics::default()
        };
        cx.notify();
        let Some(song) = song else {
            return;
        };
        let saved = cx.background_spawn(self.downloads.read(cx).lyrics(&song.id));
        let offline = self.catalog.read(cx).is_offline();
        let backend = self.backend.clone();
        self.lyrics.loading = Some(cx.spawn(async move |this, cx| {
            let mut saved = saved.await;
            if offline && let Some(saved) = saved.take() {
                this.update(cx, |this, cx| {
                    this.lyrics.state = saved.map_or(State::Missing, State::Found);
                    cx.notify();
                })
                .ok();
                return;
            }
            let lyrics = backend.lyrics(&song).await;
            this.update(cx, |this, cx| {
                if let Ok(lyrics) = &lyrics {
                    this.downloads
                        .update(cx, |downloads, _| downloads.keep_lyrics(&song.id, lyrics));
                }
                this.lyrics.state = match (lyrics, saved) {
                    (Ok(Some(lyrics)), _) | (_, Some(Some(lyrics))) => State::Found(lyrics),
                    (Ok(None), _) | (_, Some(None)) => State::Missing,
                    (Err(error), None) => State::Failed(error.to_string().into()),
                };
                cx.notify();
            })
            .ok();
        }));
    }

    pub(super) fn lyrics_content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        self.lyrics.glide(window);
        let muted = cx.theme().muted_foreground;
        let note = |text: SharedString| {
            div()
                .p_4()
                .text_color(muted)
                .child(label("lyrics-note", text))
        };
        match &self.lyrics.state {
            _ if self.lyrics.song.is_none() => note("Play a song to see its lyrics.".into()),
            State::Loading => note("Loading lyrics…".into()),
            State::Missing => note("There are no lyrics for this song.".into()),
            State::Failed(error) => note(error.clone())
                .flex()
                .flex_col()
                .items_start()
                .gap_3()
                .child(
                    Button::new("retry-lyrics")
                        .label("Try again")
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| this.load_lyrics(cx))),
                ),
            State::Found(lyrics) => self.lyric_lines(lyrics, cx),
        }
    }

    pub fn lyrics_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let content = self.lyrics_content(window, cx);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(self.panel_width)
            .h_full()
            .border_l_1()
            .border_color(cx.theme().sidebar_border)
            .child(window_handle(
                "lyrics-heading",
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .h(HEADER_HEIGHT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(heading("Lyrics"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new("expand-lyrics")
                                    .icon(IconName::Maximize2)
                                    .ghost()
                                    .small()
                                    .accessibility_label("Expand lyrics")
                                    .tooltip("Expand lyrics")
                                    .on_click(cx.listener(|this, _, _, cx| this.expand_lyrics(cx))),
                            )
                            .children(
                                window_controls(Side::Right, window, cx)
                                    .map(|controls| controls.mr_neg_2()),
                            ),
                    ),
            ))
            .child(content)
    }

    fn lyric_lines(&self, lyrics: &Lyrics, cx: &mut Context<Self>) -> Div {
        let (foreground, muted) = (cx.theme().foreground, cx.theme().muted_foreground);
        let hover = cx.theme().list_hover;
        let expanded = self.is_expanded();
        let lines = lyrics.lines.iter().enumerate().map(|(index, line)| {
            let active = self.lyrics.line == Some(index);
            let line_start = line.start;
            let text = match line.text.as_str() {
                "" if lyrics.synced => "♪".into(),
                "" => " ".into(),
                text => SharedString::from(text.to_owned()),
            };
            div()
                .id(index)
                .flex_none()
                .mx_2()
                .px_2()
                .rounded(px(6.))
                .aria_selected(active)
                .when(!line.text.is_empty(), |line| match line_start {
                    Some(_) => line.role(Role::Button).aria_label(text.clone()),
                    None => line.role(Role::Label).aria_value(text.clone()),
                })
                .child(text.clone())
                .when(lyrics.synced, |line| {
                    line.map(|line| match expanded {
                        true => line.py_3().text_3xl(),
                        false => line.py_2().text_lg(),
                    })
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if active { foreground } else { muted })
                })
                .when(!lyrics.synced, |line| {
                    line.py_1().when(expanded, |line| line.text_xl())
                })
                .when_some(line.start, |line, start| {
                    line.cursor_pointer()
                        .hover(move |line| line.bg(hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.lyrics.scrolled = None;
                            this.seek(start, cx);
                        }))
                })
        });
        div()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("lyrics")
                    .flex()
                    .flex_col()
                    .size_full()
                    .pb_6()
                    .overflow_y_scroll()
                    .track_scroll(&self.lyrics.scroll)
                    .on_scroll(cx.listener(|this, _, _, _| {
                        this.lyrics.scrolled = Some(Instant::now());
                    }))
                    .children(lines),
            )
            .vertical_scrollbar(&self.lyrics.scroll)
    }
}

impl ShownLyrics {
    fn glide(&self, window: &Window) {
        let Some(line) = self.line.filter(|_| self.scrolled.is_none()) else {
            return;
        };
        let Some(bounds) = self.scroll.bounds_for_item(line) else {
            window.request_animation_frame();
            return;
        };
        let furthest = self.scroll.max_offset().y;
        let target = self.scroll.bounds().center().y - bounds.center().y;
        let target = target.min(Pixels::ZERO).max(-furthest);
        let mut offset = self.scroll.offset();
        let left = target - offset.y;
        if left.abs() < px(1.) {
            offset.y = target;
        } else {
            offset.y += left * GLIDE;
            window.request_animation_frame();
        }
        self.scroll.set_offset(offset);
    }
}
