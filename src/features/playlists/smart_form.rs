use std::{cell::Cell, collections::BTreeSet, time::Duration};

use gpui_kit::{
    component::{
        ActiveTheme as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        dialog::{Confirm, DialogFooter},
        input::{Input, InputState},
        live_region::LiveRegion,
        menu::{DropdownMenu as _, PopupMenuItem},
        switch::Switch,
    },
    *,
};

use super::{
    Playlists,
    smart::{Added, Pick, Plays, Rules, SmartPlaylist, Stars},
};
use crate::{
    features::catalog::Filter,
    server::decade_of,
    ui::{MenuButton as _, clock, count},
};

const WIDTH: Pixels = px(440.);
const MENU_HEIGHT: Pixels = px(320.);

struct SmartForm {
    playlists: Entity<Playlists>,
    name: Entity<InputState>,
    rules: Rules,
    genres: Vec<Option<String>>,
    decades: Vec<Option<i32>>,
    found: Option<(usize, Duration)>,
}

pub fn new_smart(playlists: &Entity<Playlists>, window: &mut Window, cx: &mut App) {
    open(playlists, None, window, cx);
}

pub fn edit_smart(playlists: &Entity<Playlists>, id: &str, window: &mut Window, cx: &mut App) {
    if let Some(playlist) = playlists.read(cx).smart(id).cloned() {
        open(playlists, Some(playlist), window, cx);
    }
}

fn open(
    playlists: &Entity<Playlists>,
    edited: Option<SmartPlaylist>,
    window: &mut Window,
    cx: &mut App,
) {
    let (title, action) = match edited {
        Some(_) => ("Edit smart playlist", "Save"),
        None => ("New smart playlist", "Create"),
    };
    let form = cx.new(|cx| SmartForm::new(playlists.clone(), edited.as_ref(), window, cx));
    let opening = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if opening.replace(false) {
            let name = form.read(cx).name.clone();
            name.update(cx, |name, cx| name.focus(window, cx));
        }
        let (saved, edited) = (form.clone(), edited.clone());
        dialog
            .title(title)
            .w(WIDTH)
            .child(form.clone())
            .footer(
                DialogFooter::new()
                    .child(
                        Button::new("cancel")
                            .label("Cancel")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(Button::new("save").label(action).primary().on_click(
                        |_, window, cx| {
                            window.dispatch_action(Box::new(Confirm { secondary: false }), cx);
                        },
                    )),
            )
            .on_ok(move |_, _, cx| {
                saved.update(cx, |form, cx| form.save(edited.clone(), cx));
                true
            })
    });
}

impl SmartForm {
    fn new(
        playlists: Entity<Playlists>,
        edited: Option<&SmartPlaylist>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let rules = edited.map_or_else(
            || Rules {
                added: Added::Month,
                ..Default::default()
            },
            |edited| edited.rules.clone(),
        );
        let catalog = playlists.read(cx).catalog().read(cx);
        let genres = catalog.genres().unwrap_or_default().into_iter();
        let genres = genres.map(|genre| Some(genre.name));
        let songs = catalog.songs(&Filter::default()).unwrap_or_default();
        let years = songs.iter().filter_map(|song| song.year);
        let decades: BTreeSet<i32> = years.filter(|year| *year > 0).map(decade_of).collect();
        let decades = decades.into_iter().rev().map(Some);
        let (genres, decades) = (
            [None].into_iter().chain(genres).collect(),
            [None].into_iter().chain(decades).collect(),
        );
        let name = edited.map(|edited| edited.name.clone()).unwrap_or_default();
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(rules.describe())
                .default_value(name)
        });
        let mut this = Self {
            playlists,
            name,
            rules,
            genres,
            decades,
            found: None,
        };
        this.count(cx);
        this
    }

    fn count(&mut self, cx: &mut Context<Self>) {
        let songs = self.playlists.read(cx).matching(&self.rules, cx);
        self.found = songs.map(|songs| {
            let length = songs.iter().map(|song| song.duration).sum();
            (songs.len(), length)
        });
    }

    fn change(
        &mut self,
        change: impl FnOnce(&mut Rules),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        change(&mut self.rules);
        let suggestion = self.rules.describe();
        self.name.update(cx, |name, cx| {
            name.set_placeholder(suggestion, window, cx);
        });
        self.count(cx);
        cx.notify();
    }

    fn save(&self, edited: Option<SmartPlaylist>, cx: &mut Context<Self>) {
        let name = match self.name.read(cx).value().trim() {
            "" => self.rules.describe(),
            name => name.to_owned(),
        };
        let rules = self.rules.clone();
        let playlist = match edited {
            Some(edited) => SmartPlaylist {
                name,
                rules,
                ..edited
            },
            None => SmartPlaylist::new(name, rules),
        };
        self.playlists
            .update(cx, |playlists, cx| playlists.save_smart(playlist, cx));
    }

    fn choice<T: Clone + PartialEq + 'static>(
        &self,
        label: &'static str,
        chosen: &T,
        choices: &[T],
        name: impl Fn(&T) -> SharedString + 'static,
        choose: fn(&mut Rules, T),
        cx: &mut Context<Self>,
    ) -> Div {
        let form = cx.entity();
        let (selected, choices) = (chosen.clone(), choices.to_vec());
        let button = Button::new(label)
            .label(name(chosen))
            .accessibility_label(format!("{label}: {}", name(chosen)))
            .outline()
            .dropdown_caret(true)
            .opens_menu()
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let menu = menu.max_h(MENU_HEIGHT).scrollable(true);
                choices.iter().fold(menu, |menu, choice| {
                    let (form, picked) = (form.clone(), choice.clone());
                    menu.item(
                        PopupMenuItem::new(name(choice))
                            .checked(*choice == selected)
                            .on_click(move |_, window, cx| {
                                form.update(cx, |form, cx| {
                                    form.change(|rules| choose(rules, picked.clone()), window, cx);
                                });
                            }),
                    )
                })
            });
        row(label, button)
    }
}

impl Render for SmartForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rules = &self.rules;
        let added = self.choice(
            "Added",
            &rules.added,
            &Added::ALL,
            |added| added.name().into(),
            |rules, added| rules.added = added,
            cx,
        );
        let plays = self.choice(
            "Played",
            &rules.plays,
            &Plays::ALL,
            |plays| plays.name().into(),
            |rules, plays| rules.plays = plays,
            cx,
        );
        let rates = self.playlists.read(cx).catalog().read(cx).rates();
        let stars = rates.then(|| {
            self.choice(
                "Rated",
                &rules.stars,
                &Stars::ALL,
                |stars| stars.name().into(),
                |rules, stars| rules.stars = stars,
                cx,
            )
        });
        let genre = self.choice(
            "Genre",
            &rules.genre,
            &self.genres,
            |genre| genre.clone().map_or("Any genre".into(), Into::into),
            |rules, genre| rules.genre = genre,
            cx,
        );
        let decade = self.choice(
            "Released",
            &rules.decade,
            &self.decades,
            |decade| decade.map_or("Any time".into(), |decade| format!("{decade}s").into()),
            |rules, decade| rules.decade = decade,
            cx,
        );
        let favorites = Switch::new("favorites")
            .checked(rules.favorites)
            .accessibility_label("Only favorites")
            .on_click(cx.listener(|this, checked, window, cx| {
                this.change(|rules| rules.favorites = *checked, window, cx);
            }));
        let pick = self.choice(
            "Order",
            &rules.pick,
            &Pick::ALL,
            |pick| pick.name().into(),
            |rules, pick| rules.pick = pick,
            cx,
        );
        let limit = self.choice(
            "Limit",
            &rules.limit,
            &Rules::LIMITS,
            |limit| limit.map_or("No limit".into(), |limit| count(limit, "song").into()),
            |rules, limit| rules.limit = limit,
            cx,
        );
        let found = match self.found {
            Some((0, _)) => "No songs match right now.".to_owned(),
            Some((songs, length)) => format!("{} · {}", count(songs, "song"), clock(length)),
            None => "Your library is still loading.".to_owned(),
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(Input::new(&self.name).aria_label("Name"))
            .child(added)
            .child(plays)
            .children(stars)
            .child(genre)
            .child(decade)
            .child(row("Only favorites", favorites))
            .child(pick)
            .child(limit)
            .child(
                div()
                    .pt_1()
                    .text_color(cx.theme().muted_foreground)
                    .child(LiveRegion::new("found", found)),
            )
    }
}

fn row(label: &'static str, control: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .min_h(px(32.))
        .child(label)
        .child(control)
}
