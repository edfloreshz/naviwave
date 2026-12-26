use std::{sync::Arc, time::Duration};

use opensubsonic::data::{AlbumId3, Child};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum AlbumOrder {
    #[default]
    Name,
    Added,
    Played,
    MostPlayed,
}

#[derive(Clone, Debug)]
pub enum AlbumSource {
    Library(AlbumOrder),
    Artist(Artist),
}

#[derive(Clone, Debug)]
pub struct Artist {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct SearchResults {
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub songs: Vec<Arc<Song>>,
}

impl AlbumOrder {
    pub fn title(self) -> &'static str {
        match self {
            Self::Name => "Albums",
            Self::Added => "Recently added",
            Self::Played => "Recently played",
            Self::MostPlayed => "Most played",
        }
    }
}

impl AlbumSource {
    pub fn title(&self) -> &str {
        match self {
            Self::Library(order) => order.title(),
            Self::Artist(artist) => &artist.name,
        }
    }
}

impl SearchResults {
    pub fn is_empty(&self) -> bool {
        self.artists.is_empty() && self.albums.is_empty() && self.songs.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct Album {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub year: Option<i32>,
    pub cover: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub disc: i32,
    pub track: Option<i32>,
    pub duration: Duration,
    pub cover: Option<String>,
    pub suffix: Option<String>,
}

impl From<AlbumId3> for Album {
    fn from(album: AlbumId3) -> Self {
        Self {
            id: album.id,
            name: album.name,
            artist: album.display_artist.or(album.artist).unwrap_or_default(),
            year: album.year.filter(|year| *year > 0),
            cover: album.cover_art,
        }
    }
}

impl From<Child> for Song {
    fn from(song: Child) -> Self {
        Self {
            id: song.id,
            title: song.title,
            artist: song.artist.unwrap_or_default(),
            album: song.album.unwrap_or_default(),
            disc: song.disc_number.unwrap_or(1),
            track: song.track,
            duration: Duration::from_secs(song.duration.unwrap_or(0).max(0) as u64),
            cover: song.cover_art,
            suffix: song.suffix,
        }
    }
}
