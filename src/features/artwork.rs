use std::sync::Arc;

use gpui_kit::{
    assets::IconName,
    component::{Icon, Sizable as _, WindowExt as _, tooltip::Tooltip},
    prelude::FluentBuilder as _,
    *,
};

use super::covers::{Covers, RADIUS, tile};

const LARGEST: Pixels = px(720.);
const WINDOW_SHARE: f32 = 0.75;
const DIM: f32 = 0.7;
const PLAY_DIM: f32 = 0.5;

type Picture = Option<Arc<RenderImage>>;

pub fn play_cover(
    cover: Div,
    name: &str,
    play: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    cover.relative().child(
        div()
            .id("play-cover")
            .role(Role::Button)
            .aria_label(format!("Play {name}"))
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS)
            .bg(black().opacity(PLAY_DIM))
            .text_color(white())
            .cursor_pointer()
            .opacity(0.)
            .hover(|button| button.opacity(1.))
            .tooltip(|window, cx| Tooltip::new("Play").build(window, cx))
            .on_click(move |event, window, cx| {
                cx.stop_propagation();
                play(event, window, cx);
            })
            .child(Icon::new(IconName::Play).small()),
    )
}

pub fn cover_button(
    covers: &Entity<Covers>,
    ids: Vec<String>,
    size: Pixels,
    radius: Pixels,
    cx: &mut App,
) -> Stateful<Div> {
    let pictures = covers.update(cx, |covers, cx| {
        ids.iter().map(|id| covers.get(id, cx)).collect()
    });
    let covers = covers.clone();
    div()
        .id("page-cover")
        .flex_none()
        .child(artwork(pictures, size, radius, cx))
        .when(!ids.is_empty(), |button| {
            button
                .role(Role::Button)
                .aria_label("Show cover")
                .cursor_pointer()
                .tooltip(|window, cx| Tooltip::new("Show cover").build(window, cx))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(move |_, window, cx| show(&covers, ids.clone(), window, cx))
        })
}

fn show(covers: &Entity<Covers>, ids: Vec<String>, window: &mut Window, cx: &mut App) {
    let viewer = cx.new(|cx| Viewer::new(covers.clone(), ids, cx));
    window.open_dialog(cx, move |dialog, window, _| {
        dialog
            .centered()
            .close_button(false)
            .w(side(window))
            .p_0()
            .border_0()
            .rounded(RADIUS)
            .shadow(vec![backdrop()])
            .child(viewer.clone())
    });
}

fn backdrop() -> BoxShadow {
    BoxShadow {
        color: black().opacity(DIM),
        offset: Point::default(),
        blur_radius: Pixels::ZERO,
        spread_radius: px(10_000.),
        inset: false,
    }
}

fn side(window: &Window) -> Pixels {
    let size = window.viewport_size();
    let side = (size.width.min(size.height) * WINDOW_SHARE).min(LARGEST);
    (side / 2.).floor() * 2.
}

fn artwork(pictures: Vec<Picture>, size: Pixels, radius: Pixels, cx: &App) -> Div {
    if pictures.len() < 4 {
        let picture = pictures.into_iter().next().flatten();
        return tile(picture, size, Corners::all(radius), cx);
    }
    let square = Corners::all(Pixels::ZERO);
    let corners = [
        Corners {
            top_left: RADIUS,
            ..square
        },
        Corners {
            top_right: RADIUS,
            ..square
        },
        Corners {
            bottom_left: RADIUS,
            ..square
        },
        Corners {
            bottom_right: RADIUS,
            ..square
        },
    ];
    let mut tiles = pictures
        .into_iter()
        .zip(corners)
        .map(|(picture, corners)| tile(picture, size / 2., corners, cx));
    let top = div().flex().children(tiles.by_ref().take(2));
    div()
        .flex_none()
        .size(size)
        .child(top)
        .child(div().flex().children(tiles))
}

struct Viewer {
    covers: Entity<Covers>,
    ids: Vec<String>,
    large: Vec<Picture>,
    _subscriptions: [Subscription; 2],
}

impl Viewer {
    fn new(covers: Entity<Covers>, ids: Vec<String>, cx: &mut Context<Self>) -> Self {
        for (index, id) in ids.iter().enumerate() {
            let picture = covers.read(cx).large(id, cx);
            cx.spawn(async move |this, cx| {
                let picture = picture.await?;
                this.update(cx, |this, cx| {
                    this.large[index] = Some(picture);
                    cx.notify();
                })
            })
            .detach_and_log_err(cx);
        }
        let subscriptions = [
            cx.observe(&covers, |_, _, cx| cx.notify()),
            cx.on_release(|this, cx| {
                for picture in this.large.drain(..).flatten() {
                    cx.drop_image(picture, None);
                }
            }),
        ];
        Self {
            covers,
            large: vec![None; ids.len()],
            ids,
            _subscriptions: subscriptions,
        }
    }
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let small: Vec<Picture> = self.covers.update(cx, |covers, cx| {
            self.ids.iter().map(|id| covers.get(id, cx)).collect()
        });
        let large = self.large.iter().cloned();
        let pictures = large.zip(small).map(|(large, small)| large.or(small));
        div()
            .id("large-cover")
            .role(Role::Image)
            .aria_label("Cover")
            .cursor_pointer()
            .on_click(|_, window, cx| window.close_dialog(cx))
            .child(artwork(pictures.collect(), side(window), RADIUS, cx))
    }
}
