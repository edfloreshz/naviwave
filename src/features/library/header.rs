use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        input::Input,
        tooltip::Tooltip,
    },
    *,
};

use super::{Library, pages::Page};
use crate::{
    titlebar::{HEADER_HEIGHT, WindowHandle, window_handle},
    ui::MARGIN,
};

const FILTER_WIDTH: Pixels = px(200.);
const SHRINKS_FIRST: f32 = 1e5;
const ONE_LINE: Pixels = px(680.);
const ONE_LINE_WITH_COVER: Pixels = px(820.);

impl Library {
    pub fn header(&self, width: Pixels, cx: &mut Context<Self>) -> WindowHandle {
        let muted = cx.theme().muted_foreground;
        let open = self.current();
        let title = open.page.title(cx);
        let details = open.page.details(cx);
        let actions = open.page.actions(cx);
        let cover = open.page.cover(cx);
        let credits = open.page.credits(cx).map(|credits| {
            credits.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        });
        let details = details.map(|details| {
            let mut details = div().min_w_0().truncate().child(details);
            details.style().flex_shrink = Some(SHRINKS_FIRST);
            details
        });
        let one_line = match cover {
            Some(_) => ONE_LINE_WITH_COVER,
            None => ONE_LINE,
        };
        let separator =
            (credits.is_some() && details.is_some()).then(|| div().flex_none().px_1().child("·"));
        let caption = div()
            .flex()
            .min_w_0()
            .text_xs()
            .line_height(px(16.))
            .text_color(muted)
            .children(credits)
            .children(separator)
            .children(details);
        let full_title = title.clone();
        let filter = Input::new(&open.filter)
            .aria_label("Filter this page")
            .prefix(Icon::new(IconName::ListFilter).small().text_color(muted))
            .cleanable(true);
        let (beside, below) = if width < one_line && !actions.is_empty() {
            (None, Some(div().pb_3().child(filter)))
        } else {
            (Some(div().flex_none().w(FILTER_WIDTH).child(filter)), None)
        };
        let line = div()
            .flex()
            .items_center()
            .gap_2()
            .h(HEADER_HEIGHT)
            .children(self.back_button(cx))
            .children(cover)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .id("page-title")
                            .max_w_full()
                            .self_start()
                            .truncate()
                            .text_lg()
                            .line_height(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title)
                            .tooltip(move |window, cx| {
                                Tooltip::new(full_title.clone()).build(window, cx)
                            }),
                    )
                    .child(caption),
            )
            .children(beside)
            .children(actions);
        let header = div()
            .flex_none()
            .px(MARGIN)
            .border_b_1()
            .border_color(cx.theme().border)
            .child(line)
            .children(below);
        window_handle("header", header)
    }

    fn back_button(&self, cx: &mut Context<Self>) -> Option<Button> {
        let (current, below) = self.stack.split_last()?;
        if matches!(current.page, Page::Search(_)) {
            return None;
        }
        let previous = below.last().unwrap_or(&self.root);
        Some(
            Button::new("back")
                .icon(IconName::ArrowLeft)
                .ghost()
                .tooltip(format!("Back to {}", previous.page.title(cx)))
                .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
        )
    }
}
