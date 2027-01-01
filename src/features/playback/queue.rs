use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use serde::{Deserialize, Serialize};

use crate::server::{Song, relocate};

const HISTORY: usize = 500;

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
    #[serde(default)]
    pub autoplayed: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Queue {
    entries: Vec<Entry>,
    current: Option<u64>,
    last_id: u64,
    unshuffled: Option<Vec<u64>>,
    #[serde(default)]
    played: usize,
    #[serde(default)]
    context: usize,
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
        let looped = &before[self.context.min(before.len())..];
        let wrapped = looped.iter().filter(|_| wrap);
        first_available(after.iter().chain(wrapped), available)
    }

    pub fn previous(&self, wrap: bool, available: impl Fn(&Entry) -> bool) -> Option<&Entry> {
        let (before, after) = self.entries.split_at(self.history_len());
        let wrapped = after.iter().rev().filter(|_| wrap);
        first_available(before.iter().rev().chain(wrapped), available)
    }

    pub fn has_upcoming(&self) -> bool {
        self.upcoming_start() < self.entries.len()
    }

    pub fn upcoming(&self) -> &[Entry] {
        &self.entries[self.upcoming_start()..]
    }

    pub fn next_up(&self) -> Option<&Entry> {
        self.upcoming().first()
    }

    pub fn last_played(&self) -> Option<&Entry> {
        self.entries[..self.history_len()].last()
    }

    pub fn history_len(&self) -> usize {
        let played = || self.played.min(self.entries.len());
        self.position().unwrap_or_else(played)
    }

    pub fn finish(&mut self) {
        self.played = self.entries.len();
        self.current = None;
        self.trim_history();
    }

    pub fn is_shuffled(&self) -> bool {
        self.unshuffled.is_some()
    }

    pub fn set_shuffled(&mut self, shuffled: bool) {
        if shuffled == self.is_shuffled() {
            return;
        }
        let start = self.upcoming_start();
        if let Some(order) = self.unshuffled.take() {
            let places: HashMap<_, _> = order.into_iter().zip(0..).collect();
            self.entries[start..]
                .sort_by_key(|entry| places.get(&entry.id).copied().unwrap_or(usize::MAX));
            return;
        }
        self.unshuffled = Some(self.entries.iter().map(|entry| entry.id).collect());
        fastrand::shuffle(&mut self.entries[start..]);
    }

    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.entries.get(self.index_of(id)?)
    }

    pub fn select(&mut self, id: u64) {
        self.current = Some(id);
        self.trim_history();
    }

    pub fn replace(
        &mut self,
        songs: &[Arc<Song>],
        start: Option<usize>,
        looping: bool,
    ) -> Option<u64> {
        let shuffled = self.unshuffled.take().is_some();
        let kept = self.upcoming_start();
        self.entries.truncate(kept);
        (self.context, self.played) = (kept, kept);
        let start = start.unwrap_or_else(|| match shuffled {
            true => fastrand::usize(..songs.len().max(1)),
            false => 0,
        });
        let start = start.min(songs.len());
        if shuffled {
            self.append(songs);
            let order = self.entries.iter().map(|entry| entry.id).collect();
            let chosen = kept + start;
            self.current = self.entries.get(chosen).map(|entry| entry.id);
            if self.current.is_some() {
                self.entries.swap(kept, chosen);
                fastrand::shuffle(&mut self.entries[kept + 1..]);
            }
            self.unshuffled = Some(order);
        } else {
            let (before, after) = songs.split_at(start);
            self.append(after);
            self.current = self.entries.get(kept).map(|entry| entry.id);
            if looping {
                self.append(before);
            }
        }
        self.trim_history();
        self.current
    }

    pub fn restore(&mut self, songs: &[Arc<Song>], current: usize) -> Option<u64> {
        *self = Self {
            last_id: self.last_id,
            ..Self::default()
        };
        self.append(songs);
        self.current = self.entries.get(current).map(|entry| entry.id);
        self.current
    }

    pub fn insert_next(&mut self, songs: &[Arc<Song>]) {
        self.insert(songs, self.upcoming_start());
    }

    pub fn insert(&mut self, songs: &[Arc<Song>], index: usize) {
        let start = self.entries.len();
        self.append(songs);
        let mut added = self.entries.split_off(start);
        let index = index.clamp(self.upcoming_start(), self.entries.len());
        let before = index.checked_sub(1).map(|before| self.entries[before].id);
        if let Some(order) = &mut self.unshuffled {
            let place = order.iter().position(|id| Some(*id) == before);
            let place = place.map_or(order.len(), |index| index + 1);
            order.splice(place..place, added.iter().map(|entry| entry.id));
        }
        self.entries.splice(index..index, added.drain(..));
    }

    pub fn replay(&mut self, id: u64) -> Option<u64> {
        let song = self.get(id)?.song.clone();
        self.insert_next(&[song]);
        Some(self.next_up()?.id)
    }

    pub fn append(&mut self, songs: &[Arc<Song>]) {
        for song in songs {
            self.last_id += 1;
            self.entries.push(Entry {
                id: self.last_id,
                song: song.clone(),
                autoplayed: false,
            });
        }
    }

    pub fn autoplay(&mut self, songs: &[Arc<Song>]) {
        let start = self.entries.len();
        self.append(songs);
        for entry in &mut self.entries[start..] {
            entry.autoplayed = true;
        }
    }

    pub fn has_autoplayed_upcoming(&self) -> bool {
        let start = self.upcoming_start();
        self.entries[start..].iter().any(|entry| entry.autoplayed)
    }

    pub fn clear_autoplayed(&mut self) {
        let start = self.upcoming_start();
        let upcoming = self.entries.split_off(start);
        let kept = upcoming.into_iter().filter(|entry| !entry.autoplayed);
        self.entries.extend(kept);
    }

    pub fn remove(&mut self, ids: &[u64]) {
        let ids: HashSet<u64> = ids.iter().copied().collect();
        let start = self.upcoming_start();
        let upcoming = self.entries.split_off(start);
        let kept = upcoming
            .into_iter()
            .filter(|entry| !ids.contains(&entry.id));
        self.entries.extend(kept);
    }

    pub fn move_to(&mut self, ids: &[u64], index: usize) {
        let ids: HashSet<u64> = ids.iter().copied().collect();
        let start = self.upcoming_start();
        if index < start {
            return;
        }
        let entries = self.entries.iter().enumerate().skip(start);
        let from: Vec<usize> = entries
            .filter(|(_, entry)| ids.contains(&entry.id))
            .map(|(index, _)| index)
            .collect();
        relocate(&mut self.entries, &from, index);
    }

    pub fn clear_upcoming(&mut self) {
        self.entries.truncate(self.upcoming_start());
    }

    fn trim_history(&mut self) {
        let history = self.history_len();
        let mut excess = history.saturating_sub(HISTORY);
        if excess == 0 {
            return;
        }
        let (context, played) = (self.context, self.played);
        let mut removed = HashSet::new();
        let mut index = 0;
        self.entries.retain(|entry| {
            let (before, heard) = (index < context, index < played);
            let removable = index < history && (before || entry.autoplayed);
            index += 1;
            if excess == 0 || !removable {
                return true;
            }
            excess -= 1;
            self.context -= usize::from(before);
            self.played -= usize::from(heard);
            removed.insert(entry.id);
            false
        });
        if let Some(order) = &mut self.unshuffled {
            order.retain(|id| !removed.contains(id));
        }
    }

    fn upcoming_start(&self) -> usize {
        self.history_len() + usize::from(self.position().is_some())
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
