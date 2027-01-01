use std::{cell::OnceCell, collections::HashSet, rc::Rc, sync::Arc};

use gpui_kit::*;

use crate::server::Song;

type Key = (String, usize);
type FindSongs = dyn Fn(&App) -> Vec<Arc<Song>>;

#[derive(Default)]
pub struct Selection {
    keys: HashSet<Key>,
    anchor: Option<Key>,
    lead: Option<Key>,
}

impl Selection {
    fn only(&mut self, key: Key) {
        self.keys = HashSet::from([key.clone()]);
        self.anchor = Some(key.clone());
        self.lead = Some(key);
    }
}

#[derive(Clone, Copy)]
pub enum Command {
    Step { down: bool, extend: bool },
    All,
    Play,
}

#[derive(Clone)]
pub struct Picked {
    find: Rc<FindSongs>,
    found: Rc<OnceCell<Vec<Arc<Song>>>>,
}

impl Picked {
    pub fn songs(&self, cx: &App) -> &[Arc<Song>] {
        self.found.get_or_init(|| (self.find)(cx))
    }
}

pub trait SongList: Sized + 'static {
    fn selection(&self) -> &Selection;
    fn selection_mut(&mut self) -> &mut Selection;
    fn row_count(&self, cx: &App) -> usize;
    fn row_song<'a>(&'a self, row: usize, cx: &'a App) -> Option<(&'a Arc<Song>, usize)>;
    fn reveal(&self, row: usize);
    fn play_row(&mut self, row: usize, cx: &mut Context<Self>);

    fn key(&self, row: usize, cx: &App) -> Option<Key> {
        let (song, copy) = self.row_song(row, cx)?;
        Some((song.id.clone(), copy))
    }

    fn find_row(&self, key: &Key, cx: &App) -> Option<usize> {
        (0..self.row_count(cx)).find(|row| {
            self.row_song(*row, cx)
                .is_some_and(|(song, copy)| copy == key.1 && song.id == key.0)
        })
    }

    fn is_selected(&self, row: usize, cx: &App) -> bool {
        let keys = &self.selection().keys;
        !keys.is_empty() && self.key(row, cx).is_some_and(|key| keys.contains(&key))
    }

    fn targets(&self, row: usize, cx: &App) -> Vec<usize> {
        if !self.is_selected(row, cx) {
            return vec![row];
        }
        (0..self.row_count(cx))
            .filter(|row| self.is_selected(*row, cx))
            .collect()
    }

    fn target_songs(&self, row: usize, cx: &App) -> Vec<Arc<Song>> {
        self.targets(row, cx)
            .into_iter()
            .filter_map(|row| Some(self.row_song(row, cx)?.0.clone()))
            .collect()
    }

    fn picked(row: usize, cx: &Context<Self>) -> Picked {
        let list = cx.entity();
        Picked {
            find: Rc::new(move |cx| list.read(cx).target_songs(row, cx)),
            found: Rc::default(),
        }
    }

    fn clickable(element: Stateful<Div>, row: usize, cx: &Context<Self>) -> Stateful<Div> {
        let list = cx.entity();
        element
            .on_click(cx.listener(move |this, event, _, cx| this.click(row, event, cx)))
            .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                list.update(cx, |list, cx| list.play_row(row, cx));
            })
    }

    fn select_for_menu(&mut self, row: usize, cx: &mut Context<Self>) {
        if !self.is_selected(row, cx)
            && let Some(key) = self.key(row, cx)
        {
            self.selection_mut().only(key);
            cx.notify();
        }
    }

    fn click(&mut self, row: usize, event: &ClickEvent, cx: &mut Context<Self>) {
        let Some(key) = self.key(row, cx) else {
            return;
        };
        let clicks = match event {
            ClickEvent::Mouse(event) => event.down.click_count,
            ClickEvent::Touch(event) => event.tap_count,
            ClickEvent::Keyboard(_) => 1,
        };
        let modifiers = event.modifiers();
        let toggles = modifiers.secondary(cx);
        cx.notify();
        if modifiers.shift {
            self.extend_to(row, toggles, cx);
        } else if toggles {
            let selection = self.selection_mut();
            if !selection.keys.remove(&key) {
                selection.keys.insert(key.clone());
            }
            selection.anchor = Some(key.clone());
            selection.lead = Some(key);
        } else {
            let again = self.selection().lead.as_ref() == Some(&key);
            self.selection_mut().only(key);
            if clicks == 2 && again {
                self.play_row(row, cx);
            }
        }
    }

    fn extend_to(&mut self, row: usize, keep: bool, cx: &mut Context<Self>) {
        let anchor = self.selection().anchor.as_ref();
        let anchor = anchor.and_then(|key| self.find_row(key, cx)).unwrap_or(row);
        let range = anchor.min(row)..=anchor.max(row);
        let keys: Vec<_> = range.filter_map(|row| self.key(row, cx)).collect();
        let (anchor, lead) = (self.key(anchor, cx), self.key(row, cx));
        let selection = self.selection_mut();
        if !keep {
            selection.keys.clear();
        }
        selection.keys.extend(keys);
        selection.anchor = anchor;
        selection.lead = lead;
    }

    fn command(&mut self, command: Command, cx: &mut Context<Self>) -> bool {
        let count = self.row_count(cx);
        if count == 0 {
            return false;
        }
        let lead = self.selection().lead.as_ref();
        let lead = lead.and_then(|key| self.find_row(key, cx));
        match command {
            Command::Step { down, extend } => {
                let row = match lead {
                    Some(row) if down => (row + 1).min(count - 1),
                    Some(row) => row.saturating_sub(1),
                    None if down => 0,
                    None => count - 1,
                };
                if extend {
                    self.extend_to(row, false, cx);
                } else if let Some(key) = self.key(row, cx) {
                    self.selection_mut().only(key);
                }
                self.reveal(row);
            }
            Command::All => {
                let keys = (0..count).filter_map(|row| self.key(row, cx)).collect();
                self.selection_mut().keys = keys;
            }
            Command::Play => {
                let row = lead.filter(|row| self.is_selected(*row, cx));
                let row = row.or_else(|| (0..count).find(|row| self.is_selected(*row, cx)));
                let Some(row) = row else {
                    return false;
                };
                self.play_row(row, cx);
            }
        }
        cx.notify();
        true
    }
}
