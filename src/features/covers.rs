use std::{collections::HashMap, sync::Arc};

use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme as _, Icon},
    prelude::FluentBuilder as _,
    *,
};

use crate::subsonic::Subsonic;

const LIMIT: usize = 160;

enum State {
    Loading,
    Ready(Arc<RenderImage>),
    Failed,
}

struct Cover {
    state: State,
    used: u64,
}

pub struct Covers {
    subsonic: Subsonic,
    covers: HashMap<String, Cover>,
    clock: u64,
}

impl Covers {
    pub fn new(subsonic: Subsonic) -> Self {
        Self {
            subsonic,
            covers: HashMap::new(),
            clock: 0,
        }
    }

    fn get(&mut self, id: &str, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        self.clock += 1;
        if let Some(cover) = self.covers.get_mut(id) {
            cover.used = self.clock;
            return match &cover.state {
                State::Ready(image) => Some(image.clone()),
                State::Loading | State::Failed => None,
            };
        }

        self.covers.insert(
            id.to_owned(),
            Cover {
                state: State::Loading,
                used: self.clock,
            },
        );
        let id = id.to_owned();
        let bytes = self.subsonic.cover(&id);
        let renderer = cx.svg_renderer();
        let image = cx.background_spawn(async move {
            let bytes = bytes.await?;
            Image::from_bytes(format_of(&bytes), bytes).to_image_data(renderer)
        });
        cx.spawn(async move |this, cx| {
            let image = image.await;
            this.update(cx, |this, cx| this.store(id, image.ok(), cx))
        })
        .detach();
        None
    }

    pub fn clear(&mut self, cx: &mut App) {
        for cover in self.covers.drain().map(|(_, cover)| cover) {
            if let State::Ready(image) = cover.state {
                cx.drop_image(image, None);
            }
        }
    }

    fn store(&mut self, id: String, image: Option<Arc<RenderImage>>, cx: &mut Context<Self>) {
        if let Some(cover) = self.covers.get_mut(&id) {
            cover.state = image.map_or(State::Failed, State::Ready);
        }
        while self.covers.len() > LIMIT {
            let oldest = self
                .covers
                .iter()
                .filter(|(_, cover)| !matches!(cover.state, State::Loading))
                .min_by_key(|(_, cover)| cover.used)
                .map(|(id, _)| id.clone());
            let Some(cover) = oldest.and_then(|id| self.covers.remove(&id)) else {
                break;
            };
            if let State::Ready(image) = cover.state {
                cx.drop_image(image, None);
            }
        }
        cx.notify();
    }
}

fn format_of(bytes: &[u8]) -> ImageFormat {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => ImageFormat::Png,
        [b'G', b'I', b'F', ..] => ImageFormat::Gif,
        [b'R', b'I', b'F', b'F', ..] => ImageFormat::Webp,
        _ => ImageFormat::Jpeg,
    }
}

pub fn cover(covers: &Entity<Covers>, id: Option<&str>, size: Pixels, cx: &mut App) -> Div {
    let image = id.and_then(|id| covers.update(cx, |covers, cx| covers.get(id, cx)));
    div()
        .flex_none()
        .size(size)
        .rounded(px(6.))
        .overflow_hidden()
        .bg(cx.theme().muted)
        .flex()
        .items_center()
        .justify_center()
        .when(image.is_none(), |cover| {
            cover.child(
                Icon::new(IconName::Music)
                    .size(size * 0.3)
                    .text_color(cx.theme().muted_foreground.opacity(0.5)),
            )
        })
        .when_some(image, |cover, image| {
            cover.child(
                img(ImageSource::Render(image))
                    .size_full()
                    .rounded(px(6.))
                    .object_fit(ObjectFit::Cover),
            )
        })
}
