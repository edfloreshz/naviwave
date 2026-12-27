use std::ops::Range;

use gpui_kit::{
    component::{ActiveTheme as _, button::Button, scroll::ScrollableElement as _},
    *,
};

use super::OpenArtist;
use crate::{
    features::{
        catalog::{ArtistSummary, Catalog},
        covers::{Covers, cover},
    },
    ui::{MARGIN, heading, message},
};

pub struct ArtistsPage {
    catalog: Entity<Catalog>,
    covers: Entity<Covers>,
    artists: Option<Vec<ArtistSummary>>,
    scroll: UniformListScrollHandle,
    _subscription: Subscription,
}

impl EventEmitter<OpenArtist> for ArtistsPage {}

impl ArtistsPage {
    pub fn new(catalog: Entity<Catalog>, covers: Entity<Covers>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&catalog, |this, catalog, cx| {
            this.artists = catalog.read(cx).artists();
            cx.notify();
        });
        Self {
            artists: catalog.read(cx).artists(),
            catalog,
            covers,
            scroll: UniformListScrollHandle::new(),
            _subscription: subscription,
        }
    }

    pub fn view(&mut self, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let view = div()
            .flex()
            .flex_col()
            .size_full()
            .child(heading("Artists"));
        let Some(artists) = &self.artists else {
            return view.child(match self.catalog.read(cx).error() {
                Some(error) => {
                    message(error).child(Button::new("retry-artists").label("Try again").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.catalog.update(cx, |catalog, cx| catalog.sync(cx));
                        }),
                    ))
                }
                None => message("Loading artists…").text_color(muted),
            });
        };
        if artists.is_empty() {
            return view.child(message("No artists on this server yet.").text_color(muted));
        }
        view.child(
            div()
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list("artists", artists.len(), cx.processor(Self::rows))
                        .size_full()
                        .track_scroll(&self.scroll),
                )
                .vertical_scrollbar(&self.scroll),
        )
    }

    fn rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().list_hover;
        let artists = self.artists.as_deref().unwrap_or_default();
        range
            .filter_map(|index| Some((index, artists.get(index)?)))
            .map(|(index, summary)| {
                let artist = summary.artist.clone();
                let unit = if summary.albums == 1 {
                    "album"
                } else {
                    "albums"
                };
                div()
                    .id(("artist", index))
                    .flex()
                    .items_center()
                    .gap_4()
                    .w_full()
                    .h(px(60.))
                    .px(MARGIN)
                    .cursor_pointer()
                    .hover(move |row| row.bg(hover))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(OpenArtist(artist.clone()));
                    }))
                    .child(cover(&self.covers, summary.cover.as_deref(), px(44.), cx))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(summary.artist.name.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(muted)
                            .child(format!("{} {unit}", summary.albums)),
                    )
            })
            .collect()
    }
}
