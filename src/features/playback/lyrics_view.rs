use std::sync::Arc;

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        window_paddings,
    },
    *,
};

use super::{
    ARTWORK_MAX, Playback,
    bar::{PROGRESS_MAX, Parts},
};
use crate::titlebar::{CONTROLS_INSET, HEADER_HEIGHT, Side, window_controls, window_handle};

const ARTWORK_LARGEST: Pixels = px(520.);
const CONTROLS_HEIGHT: Pixels = px(296.);
const COLUMN_PADDING: Pixels = px(48.);

pub struct LargeCover {
    id: String,
    picture: Option<Arc<RenderImage>>,
    _loading: Task<()>,
}

impl Playback {
    pub(super) fn follow_large_cover(&mut self, cx: &mut Context<Self>) {
        let song = self.queue.current().filter(|_| self.is_expanded());
        let id = song.and_then(|entry| entry.song.cover.clone());
        if self.large_cover.as_ref().map(|cover| &cover.id) == id.as_ref() {
            return;
        }
        self.drop_large_cover(cx);
        cx.notify();
        let Some(id) = id else {
            return;
        };
        let picture = self.covers.read(cx).large(&id, cx);
        let loading = cx.spawn(async move |this, cx| {
            let Ok(picture) = picture.await else {
                return;
            };
            this.update(cx, |this, cx| {
                if let Some(cover) = &mut this.large_cover {
                    cover.picture = Some(picture);
                    cx.notify();
                }
            })
            .ok();
        });
        self.large_cover = Some(LargeCover {
            id,
            picture: None,
            _loading: loading,
        });
    }

    pub(super) fn drop_large_cover(&mut self, cx: &mut App) {
        if let Some(picture) = self.large_cover.take().and_then(|cover| cover.picture) {
            cx.drop_image(picture, None);
        }
    }

    pub fn lyrics_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let frame = window_paddings(window);
        let viewport = window.viewport_size();
        let width = (viewport.width - frame.left - frame.right) / 2. - COLUMN_PADDING * 2.;
        let height = viewport.height - frame.top - frame.bottom - HEADER_HEIGHT - CONTROLS_HEIGHT;
        let size = width.min(height).clamp(ARTWORK_MAX, ARTWORK_LARGEST);
        let current = self.queue.current();
        let current = current.and_then(|entry| entry.song.cover.as_ref());
        let large = self.large_cover.as_ref();
        let large = large.filter(|cover| Some(&cover.id) == current);
        let large = large.and_then(|cover| cover.picture.clone());
        let Parts {
            cover,
            names,
            actions,
            transport,
            progress,
            volume,
        } = self.parts(size, large, cx);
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
        let player = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .items_center()
            .justify_center()
            .gap_3()
            .px(COLUMN_PADDING)
            .pb_6()
            .children(cover)
            .children(names)
            .children(actions)
            .child(transport)
            .child(progress.max_w(size.max(PROGRESS_MAX / 2.)))
            .child(volume);
        let lyrics = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(self.lyrics_content(window, cx));
        let collapse = Button::new("collapse-lyrics")
            .icon(IconName::Minimize2)
            .ghost()
            .small()
            .accessibility_label("Collapse lyrics")
            .tooltip("Collapse lyrics")
            .on_click(cx.listener(|this, _, _, cx| this.collapse_lyrics(cx)));
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .px(CONTROLS_INSET)
            .h(HEADER_HEIGHT)
            .children(window_controls(Side::Left, window, cx))
            .child(div().flex_1())
            .child(collapse)
            .children(window_controls(Side::Right, window, cx));
        div()
            .flex()
            .flex_col()
            .size_full()
            .text_color(cx.theme().foreground)
            .child(window_handle("expanded-lyrics-heading", header))
            .child(div().flex().flex_1().min_h_0().child(player).child(lyrics))
    }
}
