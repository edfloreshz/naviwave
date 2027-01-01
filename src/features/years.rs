use std::ops::Range;

use gpui_kit::{
    component::{
        ActiveTheme as _, button::Button, menu::ContextMenuExt as _, scroll::ScrollableElement as _,
    },
    prelude::FluentBuilder as _,
    *,
};

use super::{
    artwork::play_cover,
    catalog::{Catalog, Filter, PeriodSummary},
    covers::{Covers, cover},
    dragging::{Music, draggable},
    menus::music_menu,
    playback::Playback,
    sorting::{Order, OrderChanged, SortBy, SortOption, sort_button},
};
use crate::{
    server::Period,
    ui::{MARGIN, count, message, more_actions},
};

const SORTS: &[SortOption] = &[(SortBy::Year, "Year")];
const INDENT: Pixels = px(28.);

pub struct OpenPeriod(pub Period);

pub struct YearsPage {
    catalog: Entity<Catalog>,
    covers: Entity<Covers>,
    playback: Entity<Playback>,
    order: Order,
    filter: Filter,
    periods: Option<Vec<PeriodSummary>>,
    scroll: UniformListScrollHandle,
    _subscription: Subscription,
}

impl EventEmitter<OpenPeriod> for YearsPage {}
impl EventEmitter<OrderChanged> for YearsPage {}

impl YearsPage {
    pub fn new(
        catalog: Entity<Catalog>,
        covers: Entity<Covers>,
        playback: Entity<Playback>,
        order: Order,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.observe(&catalog, |this, _, cx| this.arrange(cx));
        let mut this = Self {
            catalog,
            covers,
            playback,
            order,
            filter: Filter::default(),
            periods: None,
            scroll: UniformListScrollHandle::new(),
            _subscription: subscription,
        };
        this.arrange(cx);
        this
    }

    pub fn artwork(&self) -> Option<&String> {
        let mut periods = self.periods.iter().flatten();
        periods.find_map(|summary| summary.cover.as_ref())
    }

    pub fn details(&self) -> Option<SharedString> {
        let periods = self.periods.as_ref()?.iter();
        let years = periods.filter(|summary| matches!(summary.period, Period::Year(_)));
        Some(count(years.count(), "year").into())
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
        self.periods = self.catalog.read(cx).years().map(|mut decades| {
            if self.order.descending {
                decades.reverse();
            }
            let mut periods = Vec::new();
            for (decade, mut years) in decades {
                if !self.filter.name(&decade.period.title()) {
                    years.retain(|year| self.filter.name(&year.period.title()));
                }
                if years.is_empty() {
                    continue;
                }
                if self.order.descending {
                    years.reverse();
                }
                periods.push(decade);
                periods.extend(years);
            }
            periods
        });
        cx.notify();
    }

    pub fn view(&mut self, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let view = div().flex().flex_col().size_full();
        let Some(periods) = &self.periods else {
            return view.child(match self.catalog.read(cx).error() {
                Some(error) => {
                    message(error).child(Button::new("retry-years").label("Try again").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.catalog.update(cx, |catalog, cx| catalog.sync(cx));
                        }),
                    ))
                }
                None => message("Loading years…").text_color(muted),
            });
        };
        if periods.is_empty() && !self.filter.is_empty() {
            return view.child(self.filter.no_match(cx));
        }
        if periods.is_empty() {
            let text = if self.catalog.read(cx).is_syncing() {
                "Loading years…"
            } else {
                "None of the albums on this server has a year."
            };
            return view.child(message(text).text_color(muted));
        }
        view.child(
            div()
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list("years", periods.len(), cx.processor(Self::rows))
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
        let periods = self.periods.as_deref().unwrap_or_default();
        range
            .filter_map(|index| Some((index, periods.get(index)?)))
            .map(|(index, summary)| {
                let period = summary.period;
                let decade = matches!(period, Period::Decade(_));
                let menu = music_menu(Music::Period(period), self.playback.clone());
                let cover = cover(&self.covers, summary.cover.as_deref(), px(44.), cx);
                let cover = play_cover(
                    cover,
                    &period.title(),
                    cx.listener(move |this, _, _, cx| {
                        let songs = this.catalog.read(cx).period_songs(period);
                        if !songs.is_empty() {
                            this.playback
                                .update(cx, |playback, cx| playback.play_all(&songs, None, cx));
                        }
                    }),
                );
                let row = div()
                    .id(("period", index))
                    .role(Role::ListItem)
                    .aria_label(format!("{}, {}", period.title(), summary.detail()));
                draggable(row, Music::Period(period), &self.playback)
                    .flex()
                    .items_center()
                    .gap_4()
                    .w_full()
                    .h(px(60.))
                    .px(MARGIN)
                    .when(!decade, |row| row.pl(MARGIN + INDENT))
                    .cursor_pointer()
                    .hover(move |row| row.bg(hover))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(OpenPeriod(period))))
                    .child(cover)
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .when(decade, |title| title.font_weight(FontWeight::SEMIBOLD))
                            .child(period.title()),
                    )
                    .child(div().flex_none().text_color(muted).child(summary.detail()))
                    .child(more_actions())
                    .context_menu(menu)
                    .into_any_element()
            })
            .collect()
    }
}
