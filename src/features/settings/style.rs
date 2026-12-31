use gpui_kit::{
    component::{
        ActiveTheme as _,
        button::{Button, ButtonCustomVariant, ButtonVariants as _},
    },
    *,
};

use crate::accent;

#[derive(Clone, Copy)]
pub struct Palette {
    pub window: Hsla,
    pub sidebar: Hsla,
    pub hover: Hsla,
    pub card: Hsla,
    pub button: Hsla,
    pub pressed: Hsla,
    pub line: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
}

pub fn palette(cx: &App) -> Palette {
    let color = |hex| Hsla::from(rgb(hex));
    let theme = cx.theme();
    let (accent, on_accent) = match cfg!(target_os = "macos") || accent::is_set(cx) {
        true => (Some(theme.primary), theme.primary_foreground),
        false => (None, white()),
    };
    if cx.theme().is_dark() {
        Palette {
            window: color(0x1e1e1e),
            sidebar: color(0x363638),
            hover: white().opacity(0.08),
            card: color(0x282829),
            button: color(0x3d3d3f),
            pressed: color(0x4c4c4f),
            line: color(0x39393b),
            muted: color(0x98989d),
            accent: accent.unwrap_or(color(0x2f7cf6)),
            on_accent,
        }
    } else {
        Palette {
            window: color(0xf5f5f7),
            sidebar: color(0xe6e6e9),
            hover: black().opacity(0.06),
            card: color(0xffffff),
            button: color(0xebebed),
            pressed: color(0xdcdcdf),
            line: color(0xe8e8ea),
            muted: color(0x6e6e73),
            accent: accent.unwrap_or(color(0x0a6cf5)),
            on_accent,
        }
    }
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, cx: &App) -> Button {
    let palette = palette(cx);
    let style = ButtonCustomVariant::new(cx)
        .color(palette.button)
        .foreground(cx.theme().foreground)
        .hover(palette.pressed)
        .active(palette.pressed);
    Button::new(id)
        .label(label)
        .custom(style)
        .bg(palette.button)
        .h(px(28.))
}

pub fn group(title: Option<&'static str>, rows: impl IntoIterator<Item = Div>, cx: &App) -> Div {
    let palette = palette(cx);
    let rows = rows.into_iter().enumerate().map(|(index, row)| {
        if index == 0 {
            row
        } else {
            row.border_t_1().border_color(palette.line)
        }
    });
    let title = title.map(|title| {
        div()
            .px(px(2.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(title)
    });
    div().flex().flex_col().gap_2().children(title).child(
        div()
            .px_3()
            .rounded(px(10.))
            .bg(palette.card)
            .children(rows),
    )
}

pub fn row(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    let detail = Some(detail.into()).filter(|detail| !detail.is_empty());
    div()
        .flex()
        .items_center()
        .gap_4()
        .min_h(px(46.))
        .py_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(title.into()))
                .children(
                    detail
                        .map(|detail| div().text_xs().text_color(palette(cx).muted).child(detail)),
                ),
        )
        .child(div().flex_none().child(control))
}
