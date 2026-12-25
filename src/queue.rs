use std::sync::Arc;

use crate::subsonic::Song;

#[derive(Clone)]
pub struct Entry {
    pub id: u64,
    pub song: Arc<Song>,
}

#[derive(Default)]
pub struct Queue {
    entries: Vec<Entry>,
    current: Option<u64>,
    last_id: u64,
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

    pub fn following(&self) -> Option<&Entry> {
        self.entries.get(self.position()? + 1)
    }

    pub fn previous(&self) -> Option<&Entry> {
        self.entries.get(self.position()?.checked_sub(1)?)
    }

    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.entries.get(self.index_of(id)?)
    }

    pub fn select(&mut self, id: u64) {
        self.current = Some(id);
    }

    pub fn replace(&mut self, songs: &[Arc<Song>], start: usize) -> Option<u64> {
        self.entries.clear();
        self.current = None;
        self.append(songs);
        self.entries.get(start).map(|entry| entry.id)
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

    pub fn remove(&mut self, id: u64) {
        if self.current != Some(id) {
            self.entries.retain(|entry| entry.id != id);
        }
    }

    pub fn move_to(&mut self, id: u64, index: usize) {
        if let Some(from) = self.index_of(id)
            && index < self.entries.len()
        {
            let entry = self.entries.remove(from);
            self.entries.insert(index, entry);
        }
    }

    pub fn clear_upcoming(&mut self) {
        self.entries
            .truncate(self.position().map_or(0, |index| index + 1));
    }

    fn index_of(&self, id: u64) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id == id)
    }
}
