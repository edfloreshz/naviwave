mod button;
mod keys;

use serde::{Deserialize, Serialize};

use crate::server::{Album, Song};
use keys::Key;

pub use button::{SortOption, sort_button};

pub struct OrderChanged(pub Order);

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum SortBy {
    #[default]
    Title,
    Artist,
    Album,
    Time,
    Year,
    Added,
    Plays,
    Rating,
    Albums,
    Original,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Order {
    #[serde(alias = "column")]
    pub by: SortBy,
    pub descending: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Orders {
    #[serde(rename = "song_order")]
    pub songs: Order,
    #[serde(rename = "album_order")]
    pub albums: Order,
    #[serde(rename = "artist_order")]
    pub artists: Order,
    #[serde(rename = "artist_album_order")]
    pub artist_albums: Order,
    #[serde(rename = "genre_order")]
    pub genres: Order,
    #[serde(rename = "genre_album_order")]
    pub genre_albums: Order,
    #[serde(rename = "year_order")]
    pub years: Order,
    #[serde(rename = "year_album_order")]
    pub year_albums: Order,
    #[serde(rename = "favorite_order")]
    pub favorites: Order,
    #[serde(rename = "download_order")]
    pub downloads: Order,
}

impl Default for Orders {
    fn default() -> Self {
        Self {
            songs: Order::default(),
            albums: Order::default(),
            artists: Order::default(),
            artist_albums: Order::by(SortBy::Year),
            genres: Order::default(),
            genre_albums: Order::default(),
            years: Order {
                by: SortBy::Year,
                descending: true,
            },
            year_albums: Order::by(SortBy::Year),
            favorites: Order::by(SortBy::Original),
            downloads: Order::by(SortBy::Album),
        }
    }
}

impl SortBy {
    pub fn title(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::Album => "Album",
            Self::Time => "Time",
            Self::Year => "Year",
            Self::Added => "Added",
            Self::Plays => "Plays",
            Self::Rating => "Rating",
            Self::Albums => "Albums",
            Self::Original => "Original",
        }
    }
}

impl Order {
    pub fn by(by: SortBy) -> Self {
        Self {
            by,
            descending: matches!(
                by,
                SortBy::Added | SortBy::Plays | SortBy::Rating | SortBy::Albums
            ),
        }
    }

    pub fn choose(self, by: SortBy) -> Self {
        if self.by == by {
            Self {
                by,
                descending: !self.descending,
            }
        } else {
            Self::by(by)
        }
    }

    pub fn sort_songs<T>(self, songs: Vec<T>, song: impl Fn(&T) -> &Song) -> Vec<T> {
        self.sort(songs, |item| Key::song(self.by, song(item)))
    }

    pub fn sort_albums(self, albums: Vec<Album>) -> Vec<Album> {
        self.sort(albums, |album| Key::album(self.by, album))
    }

    fn sort<T>(self, items: Vec<T>, key: impl Fn(&T) -> Key) -> Vec<T> {
        if self.by == SortBy::Original {
            return items;
        }
        let mut items: Vec<_> = items.into_iter().map(|item| (key(&item), item)).collect();
        items.sort_by(|(a, _), (b, _)| a.compare(b, self.descending));
        items.into_iter().map(|(_, item)| item).collect()
    }
}
