use gpui_kit::{
    component::{
        ActiveTheme as _,
        button::{Button, ButtonCustomVariant, ButtonVariants as _},
    },
    *,
};

use crate::{
    accent,
    ui::{heading, label},
};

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
    let theme = cx.theme();
    let ink = theme.foreground;
    let (accent, on_accent) = accent::system_colors(cx).unwrap_or((ink, theme.background));
    Palette {
        window: theme.background,
        sidebar: theme.sidebar,
        hover: theme.list_hover,
        card: ink.opacity(0.05),
        button: ink.opacity(0.1),
        pressed: ink.opacity(0.16),
        line: theme.border,
        muted: theme.muted_foreground,
        accent,
        on_accent,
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
    let title = title.map(|title| heading(title).px(px(2.)).font_weight(FontWeight::SEMIBOLD));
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
    let title = title.into();
    let detail_id = SharedString::from(format!("{title}-detail"));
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
                .child(label(title.clone(), title).truncate())
                .children(detail.map(|detail| {
                    label(detail_id, detail)
                        .text_xs()
                        .text_color(palette(cx).muted)
                })),
        )
        .child(div().flex_none().child(control))
}
