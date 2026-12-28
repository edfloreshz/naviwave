use std::time::Duration;

use gpui_kit::{component::ActiveTheme as _, *};

pub const MARGIN: Pixels = px(24.);
pub const SMALL_COVER: Pixels = px(32.);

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

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub fn day(date: &str) -> String {
    let parts: Vec<_> = date.split(['-', 'T']).take(3).collect();
    let month = |month: &str| MONTHS.get(month.parse::<usize>().ok()?.checked_sub(1)?);
    match parts[..] {
        [year, number, day] if let Some(month) = month(number) => {
            format!("{} {month} {year}", day.trim_start_matches('0'))
        }
        _ => String::new(),
    }
}

pub fn message(text: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_3()
        .child(text)
}

pub fn section(title: &'static str) -> Div {
    div().flex().flex_col().gap_3().child(
        div()
            .px(MARGIN)
            .font_weight(FontWeight::SEMIBOLD)
            .child(title),
    )
}

pub fn drag_label(title: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .px_3()
        .py_2()
        .rounded(px(6.))
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
        .text_color(cx.theme().foreground)
        .text_sm()
        .child(title.into())
}
