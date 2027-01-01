use std::{
    cell::Cell,
    rc::Rc,
    sync::{Arc, LazyLock},
    time::Duration,
};

use gpui_kit::{
    component::{ActiveTheme as _, button::Button},
    *,
};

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

pub fn seek_label(position: Duration, duration: Duration) -> String {
    format!("Position: {} of {}", clock(position), clock(duration))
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

pub fn grouped(count: usize) -> String {
    let digits = count.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

pub fn count(number: usize, thing: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{} {thing}{plural}", grouped(number))
}

pub fn count_so_far(number: usize, more: bool, thing: &str) -> String {
    if more && number > 0 {
        format!("{}+ {thing}s", grouped(number))
    } else {
        count(number, thing)
    }
}

pub fn file_size(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1_000_000.;
    if megabytes < 0.1 {
        "Less than 0.1 MB".to_owned()
    } else if megabytes >= 1000. {
        format!("{:.1} GB", megabytes / 1000.)
    } else {
        format!("{megabytes:.1} MB")
    }
}

pub trait MenuButton {
    fn opens_menu(self) -> Self;
}

impl MenuButton for Button {
    // Screen readers can only press a button that handles clicks. The press then opens the menu.
    fn opens_menu(self) -> Self {
        self.on_click(|_, _, _| {})
    }
}

// Screen readers can't right-click, so this unseen button opens its parent's context menu.
pub fn more_actions() -> Stateful<Div> {
    let place = Rc::new(Cell::new(Point::default()));
    let painted = place.clone();
    div()
        .id("more-actions")
        .role(Role::Button)
        .aria_label("More actions")
        .absolute()
        .top_0()
        .left_0()
        .size(px(20.))
        .child(
            canvas(
                move |bounds, _, _| painted.set(bounds.center()),
                |_, _, _, _| {},
            )
            .size_full(),
        )
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            let press = MouseDownEvent {
                button: MouseButton::Right,
                position: place.get(),
                click_count: 1,
                ..Default::default()
            };
            window.dispatch_event(PlatformInput::MouseDown(press), cx);
        })
}

pub fn heading(title: impl Into<SharedString>) -> Stateful<Div> {
    let title = title.into();
    div()
        .id(title.clone())
        .role(Role::Heading)
        .aria_label(title.clone())
        .child(title)
}

pub fn label(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    let text = text.into();
    div()
        .id(id)
        .role(Role::Label)
        .aria_value(text.clone())
        .child(text)
}

pub fn message(text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_3()
        .child(label("message", text))
}

pub fn section(title: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(heading(title).px(MARGIN).font_weight(FontWeight::SEMIBOLD))
}

static LIGHT_ICON: LazyLock<Arc<Image>> =
    LazyLock::new(|| png(include_bytes!("../assets/icon-light.png")));
static DARK_ICON: LazyLock<Arc<Image>> =
    LazyLock::new(|| png(include_bytes!("../assets/icon-dark.png")));

fn png(bytes: &[u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
}

pub fn app_icon(size: Pixels, cx: &App) -> Img {
    let icon = if cx.theme().is_dark() {
        &DARK_ICON
    } else {
        &LIGHT_ICON
    };
    img(ImageSource::Image(LazyLock::force(icon).clone())).size(size)
}
