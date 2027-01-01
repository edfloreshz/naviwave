use std::{sync::Arc, time::Duration};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        slider::Slider,
    },
    prelude::FluentBuilder as _,
    *,
};

use super::{GoToAlbum, Panel, Playback, queue::Repeat};
use crate::{
    accent::Accent,
    features::{
        artists::{artist_handler, artist_links},
        covers::{RADIUS, tile},
        favorites::star_button,
        playlists::add_button,
        rating::rating_stars,
    },
    server::{Favorite, Rated},
    ui::{clock, seek_label},
};

pub const ARTWORK_MIN: Pixels = px(48.);
pub const ARTWORK_MAX: Pixels = px(200.);
const BAR_PADDING: Pixels = px(12.);
pub(super) const PROGRESS_MAX: Pixels = px(720.);
const INFO_WIDTH: Pixels = px(212.);
const RATING_STAR: Pixels = px(10.);
const RATING_STAR_LARGE: Pixels = px(16.);
const HOUR: Duration = Duration::from_secs(3600);

pub(super) struct Parts {
    pub cover: Option<Stateful<Div>>,
    pub names: Option<(Stateful<Div>, Div)>,
    pub actions: Option<Div>,
    pub transport: Div,
    pub progress: Div,
    pub volume: Div,
}

impl Playback {
    pub(super) fn parts(
        &mut self,
        size: Pixels,
        large: Option<Arc<RenderImage>>,
        cx: &mut Context<Self>,
    ) -> Parts {
        self.clock.read(cx);
        let song = self.queue.current().map(|entry| entry.song.clone());
        let duration = song.as_ref().map_or(Duration::ZERO, |song| song.duration);
        let idle = song.is_none();
        let unplayed = self.queue.history_len() == 0;
        let last = idle && self.queue.next_up().is_none();
        let shuffled = self.queue.is_shuffled();
        let (repeat_icon, repeat_label) = match self.repeat {
            Repeat::Off => (IconName::Repeat, "Repeat: off"),
            Repeat::All => (IconName::Repeat, "Repeat: all"),
            Repeat::One => (IconName::Repeat1, "Repeat: one song"),
        };
        let (icon, label) = if self.is_playing() {
            (IconName::Pause, "Pause")
        } else {
            (IconName::Play, "Play")
        };
        let time_width = px(if duration < HOUR { 36. } else { 52. });
        let time = |time: Duration| div().flex_none().w(time_width).child(clock(time));
        let muted = cx.theme().muted_foreground;
        let accent = Accent::of(self.tint(cx), cx);
        let (volume_icon, volume_label) = if self.is_muted(cx) {
            (IconName::VolumeX, "Unmute")
        } else {
            (IconName::Volume2, "Mute")
        };
        let open_artist = artist_handler(cx);
        let star = song
            .clone()
            .map(|song| star_button(Favorite::Song(song), &self.favorites, cx).small());
        let add = song.clone().map(|song| {
            add_button(
                Button::new("add-current-to-playlist").ghost().small(),
                Anchor::BottomLeft,
                vec![song],
                &self.playlists,
            )
        });
        let cover_id = song.as_ref().and_then(|song| song.cover.as_deref());
        let picture =
            cover_id.and_then(|id| self.covers.update(cx, |covers, cx| covers.get(id, cx)));
        let picture = large.or(picture);
        let expanded = size >= ARTWORK_MAX;
        let cover =
            (!idle || size > ARTWORK_MIN).then(|| tile(picture, size, Corners::all(RADIUS), cx));
        let album = song.as_ref().and_then(|song| song.album_id.clone());
        let link = |part: Stateful<Div>, label: SharedString| {
            part.when_some(album.clone(), |part, album| {
                part.role(Role::Link)
                    .aria_label(label)
                    .cursor_pointer()
                    .hover(|part| part.underline())
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(GoToAlbum(album.clone()))))
            })
        };
        let cover = cover.map(|cover| {
            link(
                div().id("current-cover").flex_none().child(cover),
                "Go to album".into(),
            )
        });
        let names = song.as_ref().map(|song| {
            let title = link(div().id("current-title"), song.title.clone().into())
                .max_w_full()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(song.title.clone());
            let artist = artist_links(&song.artist, &song.artists, &open_artist)
                .text_color(muted)
                .map(|artist| match expanded {
                    true => artist.max_w_full(),
                    false => artist.text_xs(),
                });
            (title, artist)
        });
        let rating = song.clone().and_then(|song| {
            let size = if expanded {
                RATING_STAR_LARGE
            } else {
                RATING_STAR
            };
            rating_stars(Rated::Song(song), size, &self.catalog, cx)
        });
        let actions = song.is_some().then(|| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .items_center()
                .gap_1()
                .child(div().flex().gap_3().children(star).children(add))
                .children(rating)
        });
        let transport = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                Button::new("shuffle")
                    .icon(IconName::Shuffle)
                    .ghost()
                    .small()
                    .selected(shuffled)
                    .accessibility_label("Shuffle")
                    .toggled(shuffled)
                    .tooltip(if shuffled {
                        "Shuffle: on"
                    } else {
                        "Shuffle: off"
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_shuffle(cx))),
            )
            .child(
                Button::new("previous")
                    .icon(IconName::SkipBack)
                    .accessibility_label("Previous")
                    .ghost()
                    .small()
                    .disabled(idle && unplayed)
                    .on_click(cx.listener(|this, _, _, cx| this.previous(cx))),
            )
            .child(
                accent
                    .button(Button::new("toggle"), cx)
                    .icon(icon)
                    .accessibility_label(label)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle(cx))),
            )
            .child(
                Button::new("next")
                    .icon(IconName::SkipForward)
                    .accessibility_label("Next")
                    .ghost()
                    .small()
                    .disabled(last)
                    .on_click(cx.listener(|this, _, _, cx| this.skip(cx))),
            )
            .child(
                Button::new("repeat")
                    .icon(repeat_icon)
                    .ghost()
                    .small()
                    .selected(self.repeat != Repeat::Off)
                    .accessibility_label(repeat_label)
                    .tooltip(repeat_label)
                    .on_click(cx.listener(|this, _, _, cx| this.cycle_repeat(cx))),
            );
        let progress = div()
            .flex()
            .items_center()
            .gap_3()
            .w_full()
            .text_xs()
            .text_color(muted)
            .font_features(FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
            .child(time(self.position()).text_right())
            .child(
                div().flex_1().child(
                    accent
                        .slider(Slider::new(&self.progress))
                        .disabled(idle)
                        .accessibility_label(seek_label(self.position(), duration)),
                ),
            )
            .child(time(duration));
        let volume = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                Button::new("mute")
                    .icon(volume_icon)
                    .ghost()
                    .small()
                    .tooltip(volume_label)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_mute(window, cx);
                    })),
            )
            .child(
                div().w(px(90.)).mr_2().child(
                    accent
                        .slider(Slider::new(&self.volume))
                        .accessibility_label("Volume"),
                ),
            )
            .child(self.sleep_button(cx))
            .child(
                Button::new("lyrics")
                    .icon(IconName::MessageSquareQuote)
                    .ghost()
                    .small()
                    .selected(self.panel == Some(Panel::Lyrics))
                    .toggled(self.panel == Some(Panel::Lyrics))
                    .tooltip("Lyrics")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_panel(Panel::Lyrics, cx);
                    })),
            )
            .child(
                Button::new("queue")
                    .icon(IconName::ListMusic)
                    .ghost()
                    .small()
                    .selected(self.panel == Some(Panel::Queue))
                    .toggled(self.panel == Some(Panel::Queue))
                    .tooltip("Queue")
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_panel(Panel::Queue, cx))),
            )
            .child(
                Button::new("mini-player")
                    .icon(IconName::PictureInPicture2)
                    .ghost()
                    .small()
                    .selected(self.mini)
                    .toggled(self.mini)
                    .tooltip("Mini player")
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_mini_player(cx))),
            );
        Parts {
            cover,
            names,
            actions,
            transport,
            progress,
            volume,
        }
    }

    pub fn bar(&mut self, size: Pixels, cx: &mut Context<Self>) -> Div {
        let Parts {
            cover,
            names,
            actions,
            transport,
            progress,
            volume,
        } = self.parts(size, None, cx);
        let content = div()
            .flex()
            .items_center()
            .gap_4()
            .px_4()
            .py(BAR_PADDING)
            .min_h(size + BAR_PADDING * 2.);
        let content = if size >= ARTWORK_MAX {
            let names = names.map(|(title, artist)| {
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .w_full()
                    .min_w_0()
                    .child(title.text_xl())
                    .child(artist)
            });
            let column = div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .flex_1()
                .min_w_0()
                .children(names)
                .children(actions)
                .child(transport)
                .child(progress.max_w(PROGRESS_MAX))
                .child(volume);
            content.children(cover).child(column)
        } else {
            let names =
                names.map(|(title, artist)| div().flex_1().min_w_0().child(title).child(artist));
            let current = div()
                .flex()
                .items_center()
                .gap_3()
                .w(INFO_WIDTH + size)
                .flex_none()
                .children(cover)
                .children(names)
                .children(actions);
            let center = div()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .flex_1()
                .min_w_0()
                .child(transport)
                .child(progress);
            content
                .child(current)
                .child(center)
                .child(volume.justify_end().w(px(288.)).flex_none())
        };

        div()
            .flex()
            .flex_col()
            .flex_none()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(content)
    }
}
