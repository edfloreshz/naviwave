use std::ops::Range;

use gpui_kit::{
    component::{ActiveTheme as _, Sizable as _, button::Button, scroll::ScrollableElement as _},
    prelude::FluentBuilder as _,
    *,
};

use super::OpenArtist;
use crate::{
    features::{
        artwork::play_cover,
        catalog::{ArtistSummary, Catalog, Filter},
        covers::{Covers, cover},
        dragging::{Music, draggable},
        favorites::star_button,
        playback::Playback,
        sorting::{Order, OrderChanged, SortBy, SortOption, sort_button},
    },
    server::Favorite,
    ui::{MARGIN, count, message},
};

const SORTS: &[SortOption] = &[
    (SortBy::Title, "Name"),
    (SortBy::Albums, "Number of albums"),
];

pub struct ArtistsPage {
    catalog: Entity<Catalog>,
    covers: Entity<Covers>,
    playback: Entity<Playback>,
    order: Order,
    filter: Filter,
    artists: Option<Vec<ArtistSummary>>,
    scroll: UniformListScrollHandle,
    _subscription: Subscription,
}

impl EventEmitter<OpenArtist> for ArtistsPage {}
impl EventEmitter<OrderChanged> for ArtistsPage {}

impl ArtistsPage {
    pub fn new(
        catalog: Entity<Catalog>,
        covers: Entity<Covers>,
        playback: Entity<Playback>,
        order: Order,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.observe(&catalog, |this, _, cx| this.arrange(cx));
        let mut this = Self {
            filter: Filter::default(),
            artists: None,
            playback,
            order,
            catalog,
            covers,
            scroll: UniformListScrollHandle::new(),
            _subscription: subscription,
        };
        this.arrange(cx);
        this
    }

    pub fn artwork(&self) -> Option<&String> {
        let mut artists = self.artists.iter().flatten();
        artists.find_map(|artist| artist.cover.as_ref())
    }

    pub fn details(&self) -> Option<SharedString> {
        Some(count(self.artists.as_ref()?.len(), "artist").into())
    }

    pub fn actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let page = cx.entity();
        vec![sort_button(SORTS, self.order, move |order, cx| {
            page.update(cx, |page, cx| page.set_order(order, cx));
        })]
    }

    fn set_order(&mut self, order: Order, cx: &mut Context<Self>) {
        self.order = order;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.emit(OrderChanged(order));
        self.arrange(cx);
    }

    pub fn filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.arrange(cx);
    }

    fn arrange(&mut self, cx: &mut Context<Self>) {
        self.artists = self.catalog.read(cx).artists();
        if let Some(artists) = &mut self.artists {
            artists.retain(|summary| self.filter.artist(&summary.artist));
            match (self.order.by, self.order.descending) {
                (SortBy::Albums, true) => artists.sort_by_key(|it| std::cmp::Reverse(it.albums)),
                (SortBy::Albums, false) => artists.sort_by_key(|it| it.albums),
                (_, true) => artists.reverse(),
                (_, false) => {}
            }
        }
        cx.notify();
    }

    pub fn view(&mut self, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let view = div().flex().flex_col().size_full();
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
        if artists.is_empty() && !self.filter.is_empty() {
            return view.child(self.filter.no_match(cx));
        }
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
        let favorites = self.playback.read(cx).favorites().clone();
        let artists = self.artists.as_deref().unwrap_or_default();
        range
            .filter_map(|index| Some((index, artists.get(index)?)))
            .map(|(index, summary)| {
                let artist = summary.artist.clone();
                let group = SharedString::from(format!("artist-{index}"));
                let favorite = Favorite::Artist(artist.clone());
                let starred = favorites.read(cx).contains(&favorite);
                let star = star_button(favorite, &favorites, cx).small();
                let dragged = Music::Artist(artist.clone());
                let played = artist.clone();
                let portrait = self.covers.update(cx, |covers, cx| {
                    covers.portrait(summary.picture.as_ref(), summary.cover.as_ref(), cx)
                });
                let cover = cover(&self.covers, portrait.as_deref(), px(44.), cx);
                let cover = play_cover(
                    cover,
                    &artist.name,
                    cx.listener(move |this, _, _, cx| {
                        let songs = this.catalog.read(cx).artist_songs(&played);
                        if !songs.is_empty() {
                            this.playback
                                .update(cx, |playback, cx| playback.play_all(&songs, None, cx));
                        }
                    }),
                );
                draggable(div().id(("artist", index)), dragged, &self.playback)
                    .role(Role::ListItem)
                    .aria_label(format!("{}, {}", summary.artist.name, summary.detail()))
                    .group(group.clone())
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
                    .child(cover)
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
                            .when(!starred, |button| {
                                button
                                    .opacity(0.)
                                    .group_hover(group, |button| button.opacity(1.))
                            })
                            .child(star),
                    )
                    .child(
                        div()
                            .flex_none()
                            .min_w(px(72.))
                            .text_right()
                            .text_color(muted)
                            .child(summary.detail()),
                    )
            })
            .collect()
    }
}
