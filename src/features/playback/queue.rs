use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use serde::{Deserialize, Serialize};

use crate::subsonic::{Song, relocate};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    pub song: Arc<Song>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Queue {
    entries: Vec<Entry>,
    current: Option<u64>,
    last_id: u64,
    unshuffled: Option<Vec<u64>>,
}

impl Queue {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn current(&self) -> Option<&Entry> {
        self.entries.get(self.position()?)
    }

    pub fn position(&self) -> Option<usize> {
        self.index_of(self.current?)
    }

    pub fn following(&self, wrap: bool, available: impl Fn(&Entry) -> bool) -> Option<&Entry> {
        let (before, after) = self.entries.split_at(self.position()? + 1);
        let wrapped = before.iter().filter(|_| wrap);
        first_available(after.iter().chain(wrapped), available)
    }

    pub fn previous(&self, wrap: bool, available: impl Fn(&Entry) -> bool) -> Option<&Entry> {
        let (before, after) = self.entries.split_at(self.position()?);
        let wrapped = after.iter().rev().filter(|_| wrap);
        first_available(before.iter().rev().chain(wrapped), available)
    }

    pub fn has_upcoming(&self) -> bool {
        self.position()
            .is_some_and(|index| index + 1 < self.entries.len())
    }

    pub fn is_shuffled(&self) -> bool {
        self.unshuffled.is_some()
    }

    pub fn set_shuffled(&mut self, shuffled: bool) {
        if shuffled == self.is_shuffled() {
            return;
        }
        if let Some(order) = self.unshuffled.take() {
            let places: HashMap<_, _> = order.into_iter().zip(0..).collect();
            self.entries
                .sort_by_key(|entry| places.get(&entry.id).copied().unwrap_or(usize::MAX));
            return;
        }
        self.unshuffled = Some(self.entries.iter().map(|entry| entry.id).collect());
        let rest = match self.position() {
            Some(index) => {
                self.entries.swap(0, index);
                &mut self.entries[1..]
            }
            None => &mut self.entries[..],
        };
        fastrand::shuffle(rest);
    }

    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.entries.get(self.index_of(id)?)
    }

    pub fn select(&mut self, id: u64) {
        self.current = Some(id);
    }

    pub fn replace(&mut self, songs: &[Arc<Song>], start: Option<usize>) -> Option<u64> {
        let shuffled = self.unshuffled.take().is_some();
        self.entries.clear();
        self.append(songs);
        let start = start.unwrap_or_else(|| match shuffled {
            true => fastrand::usize(..songs.len().max(1)),
            false => 0,
        });
        self.current = self.entries.get(start).map(|entry| entry.id);
        self.set_shuffled(shuffled);
        self.current
    }

    pub fn insert_next(&mut self, songs: &[Arc<Song>]) {
        let start = self.entries.len();
        self.append(songs);
        let mut added = self.entries.split_off(start);
        let after = self.position().map_or(0, |index| index + 1);
        if let Some(order) = &mut self.unshuffled {
            let place = order.iter().position(|id| Some(*id) == self.current);
            let place = place.map_or(order.len(), |index| index + 1);
            order.splice(place..place, added.iter().map(|entry| entry.id));
        }
        self.entries.splice(after..after, added.drain(..));
    }

    pub fn append(&mut self, songs: &[Arc<Song>]) {
        for song in songs {
            self.last_id += 1;
            self.entries.push(Entry {
                id: self.last_id,
                song: song.clone(),
            });
        }
    }

    pub fn remove(&mut self, ids: &[u64]) {
        let ids: HashSet<u64> = ids.iter().copied().collect();
        let current = self.current;
        self.entries
            .retain(|entry| current == Some(entry.id) || !ids.contains(&entry.id));
    }

    pub fn move_to(&mut self, ids: &[u64], index: usize) {
        let ids: HashSet<u64> = ids.iter().copied().collect();
        let entries = self.entries.iter().enumerate();
        let from: Vec<usize> = entries
            .filter(|(_, entry)| ids.contains(&entry.id))
            .map(|(index, _)| index)
            .collect();
        relocate(&mut self.entries, &from, index);
    }

    pub fn clear_upcoming(&mut self) {
        self.entries
            .truncate(self.position().map_or(0, |index| index + 1));
    }

    fn index_of(&self, id: u64) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id == id)
    }
}

fn first_available<'a>(
    mut entries: impl Iterator<Item = &'a Entry> + Clone,
    available: impl Fn(&Entry) -> bool,
) -> Option<&'a Entry> {
    let nearest = entries.clone().next();
    entries.find(|entry| available(entry)).or(nearest)
}
