use std::{cmp::Ordering, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::{features::catalog::normalize, subsonic::Song};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum SongColumn {
    #[default]
    Title,
    Artist,
    Album,
    Time,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SongOrder {
    pub column: SongColumn,
    pub descending: bool,
}

impl SongColumn {
    pub fn title(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::Album => "Album",
            Self::Time => "Time",
        }
    }
}

impl SongOrder {
    pub fn choose(self, column: SongColumn) -> Self {
        Self {
            column,
            descending: self.column == column && !self.descending,
        }
    }

    pub fn sort(self, songs: Vec<Arc<Song>>) -> Vec<Arc<Song>> {
        if self == Self::default() {
            return songs;
        }
        let mut songs: Vec<_> = songs
            .into_iter()
            .map(|song| (self.key(&song), song))
            .collect();
        songs.sort_by(|((a, a_album), a_song), ((b, b_album), b_song)| {
            let order = match self.column {
                SongColumn::Time => a_song.duration.cmp(&b_song.duration),
                _ => a.cmp(b),
            };
            let order = if self.descending {
                order.reverse()
            } else {
                order
            };
            order.then_with(|| match self.column {
                SongColumn::Artist | SongColumn::Album => {
                    a_album.cmp(b_album).then_with(|| in_album(a_song, b_song))
                }
                SongColumn::Title | SongColumn::Time => Ordering::Equal,
            })
        });
        songs.into_iter().map(|(_, song)| song).collect()
    }

    fn key(self, song: &Song) -> (String, String) {
        match self.column {
            SongColumn::Title => (normalize(&song.title), String::new()),
            SongColumn::Artist => {
                let artist = normalize(&song.artist);
                let artist = artist.strip_prefix("the ").unwrap_or(&artist).to_owned();
                (artist, normalize(&song.album))
            }
            SongColumn::Album => (normalize(&song.album), String::new()),
            SongColumn::Time => Default::default(),
        }
    }
}

fn in_album(a: &Song, b: &Song) -> Ordering {
    (&a.album_id, a.disc, a.track).cmp(&(&b.album_id, b.disc, b.track))
}
