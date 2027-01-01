use std::ops::Range;

use gpui_kit::{
    component::{
        ActiveTheme as _, button::Button, menu::ContextMenuExt as _, scroll::ScrollableElement as _,
    },
    *,
};

use super::{
    artwork::play_cover,
    catalog::{Catalog, Filter, GenreSummary},
    covers::{Covers, cover},
    dragging::{Music, draggable},
    menus::music_menu,
    playback::Playback,
    sorting::{Order, OrderChanged, SortBy, SortOption, sort_button},
};
use crate::ui::{MARGIN, count, message, more_actions};

const SORTS: &[SortOption] = &[
    (SortBy::Title, "Name"),
    (SortBy::Albums, "Number of albums"),
];

pub struct OpenGenre(pub String);

pub struct GenresPage {
    catalog: Entity<Catalog>,
    covers: Entity<Covers>,
    playback: Entity<Playback>,
    order: Order,
    filter: Filter,
    genres: Option<Vec<GenreSummary>>,
    scroll: UniformListScrollHandle,
    _subscription: Subscription,
}

impl EventEmitter<OpenGenre> for GenresPage {}
impl EventEmitter<OrderChanged> for GenresPage {}

impl GenresPage {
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
            genres: None,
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
        let mut genres = self.genres.iter().flatten();
        genres.find_map(|genre| genre.cover.as_ref())
    }

    pub fn details(&self) -> Option<SharedString> {
        Some(count(self.genres.as_ref()?.len(), "genre").into())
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
        self.genres = self.catalog.read(cx).genres();
        if let Some(genres) = &mut self.genres {
            genres.retain(|summary| self.filter.name(&summary.name));
            match (self.order.by, self.order.descending) {
                (SortBy::Albums, true) => genres.sort_by_key(|it| std::cmp::Reverse(it.albums)),
                (SortBy::Albums, false) => genres.sort_by_key(|it| it.albums),
                (_, true) => genres.reverse(),
                (_, false) => {}
            }
        }
        cx.notify();
    }

    pub fn view(&mut self, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let view = div().flex().flex_col().size_full();
        let Some(genres) = &self.genres else {
            return view.child(match self.catalog.read(cx).error() {
                Some(error) => {
                    message(error).child(Button::new("retry-genres").label("Try again").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.catalog.update(cx, |catalog, cx| catalog.sync(cx));
                        }),
                    ))
                }
                None => message("Loading genres…").text_color(muted),
            });
        };
        if genres.is_empty() && !self.filter.is_empty() {
            return view.child(self.filter.no_match(cx));
        }
        if genres.is_empty() {
            let text = if self.catalog.read(cx).is_syncing() {
                "Loading genres…"
            } else {
                "None of the music on this server has a genre."
            };
            return view.child(message(text).text_color(muted));
        }
        view.child(
            div()
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list("genres", genres.len(), cx.processor(Self::rows))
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
    ) -> Vec<AnyElement> {
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().list_hover;
        let genres = self.genres.as_deref().unwrap_or_default();
        range
            .filter_map(|index| Some((index, genres.get(index)?)))
            .map(|(index, summary)| {
                let genre = summary.name.clone();
                let menu = music_menu(Music::Genre(genre.clone()), self.playback.clone());
                let played = genre.clone();
                let cover = cover(&self.covers, summary.cover.as_deref(), px(44.), cx);
                let cover = play_cover(
                    cover,
                    &genre,
                    cx.listener(move |this, _, _, cx| {
                        let songs = this.catalog.read(cx).genre_songs(&played);
                        if !songs.is_empty() {
                            this.playback
                                .update(cx, |playback, cx| playback.play_all(&songs, None, cx));
                        }
                    }),
                );
                let dragged = Music::Genre(genre.clone());
                let row = div()
                    .id(("genre", index))
                    .role(Role::ListItem)
                    .aria_label(format!("{}, {}", summary.name, summary.detail()));
                draggable(row, dragged, &self.playback)
                    .flex()
                    .items_center()
                    .gap_4()
                    .w_full()
                    .h(px(60.))
                    .px(MARGIN)
                    .cursor_pointer()
                    .hover(move |row| row.bg(hover))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(OpenGenre(genre.clone()))))
                    .child(cover)
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(summary.name.clone()),
                    )
                    .child(div().flex_none().text_color(muted).child(summary.detail()))
                    .child(more_actions())
                    .context_menu(menu)
                    .into_any_element()
            })
            .collect()
    }
}
