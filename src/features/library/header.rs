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
    features::settings::Layout,
    titlebar::{
        CONTROLS_INSET, HEADER_HEIGHT, Side, WindowHandle, controls_width, window_controls,
        window_handle,
    },
    ui::{MARGIN, label},
};

const THUMBNAIL: Pixels = px(40.);
const COVER: Pixels = px(180.);
const FILTER_WIDTH: Pixels = px(200.);
const SHRINKS_FIRST: f32 = 1e5;
const ONE_LINE: Pixels = px(720.);
const ONE_LINE_WITH_COVER: Pixels = px(860.);

impl Library {
    pub fn header(&self, width: Pixels, window: &Window, cx: &mut Context<Self>) -> WindowHandle {
        let controls = (!self.playback.read(cx).shows_panel())
            .then(|| window_controls(Side::Right, window, cx))
            .flatten();
        let width = match controls {
            Some(_) => width - controls_width(Side::Right, window, cx),
            None => width,
        };
        let muted = cx.theme().muted_foreground;
        let open = self.current();
        let actions = open.page.actions(cx);
        let compact = !self.has_banner(cx);
        let cover = compact.then(|| open.page.cover(THUMBNAIL, cx)).flatten();
        let heading = compact.then(|| {
            let caption = caption(&open.page, cx)
                .text_xs()
                .line_height(px(16.))
                .text_color(muted);
            div()
                .flex()
                .flex_col()
                .child(title(&open.page, cx).text_lg().line_height(px(22.)))
                .child(caption)
        });
        let one_line = match cover {
            Some(_) => ONE_LINE_WITH_COVER,
            None => ONE_LINE,
        };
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
            .child(div().flex_1().min_w_0().children(heading))
            .children(actions)
            .children(beside)
            .children(controls.map(|controls| controls.mr(CONTROLS_INSET - MARGIN)));
        let header = div()
            .flex_none()
            .px(MARGIN)
            .border_b_1()
            .border_color(match compact {
                true => cx.theme().border,
                false => transparent_black(),
            })
            .child(line)
            .children(below);
        window_handle("header", header)
    }

    fn has_banner(&self, cx: &App) -> bool {
        self.settings.read(cx).layout == Layout::Default && self.current().page.has_cover()
    }

    pub fn banner(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.has_banner(cx) {
            return None;
        }
        let page = &self.current().page;
        let caption = caption(page, cx).text_color(cx.theme().muted_foreground);
        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap_1()
            .child(title(page, cx).text_2xl())
            .child(caption);
        Some(
            div()
                .flex()
                .flex_none()
                .items_end()
                .gap_6()
                .px(MARGIN)
                .pt_4()
                .pb_2()
                .children(page.cover(COVER, cx))
                .child(text),
        )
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

fn title(page: &Page, cx: &App) -> Stateful<Div> {
    let title = page.title(cx);
    let full_title = title.clone();
    div()
        .id("page-title")
        .role(Role::Heading)
        .aria_level(1)
        .aria_label(title.clone())
        .max_w_full()
        .self_start()
        .truncate()
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
        .tooltip(move |window, cx| Tooltip::new(full_title.clone()).build(window, cx))
}

fn caption(page: &Page, cx: &mut App) -> Div {
    let credits = page.credits(cx).map(|credits| {
        credits.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
    });
    let details = page.details(cx).map(|details| {
        let mut details = label("page-details", details).min_w_0().truncate();
        details.style().flex_shrink = Some(SHRINKS_FIRST);
        details
    });
    let separator =
        (credits.is_some() && details.is_some()).then(|| div().flex_none().px_1().child("·"));
    div()
        .flex()
        .min_w_0()
        .children(credits)
        .children(separator)
        .children(details)
        .children(page.rating(cx).map(|rating| rating.pl_3()))
}
