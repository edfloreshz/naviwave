use std::time::Duration;

use serde::Deserialize;

use crate::{
    audio::{Level, Loudness},
    server::{
        Album, Artist, Song, SongFile,
        models::{date, milliseconds, positive},
    },
};

const TICKS_PER_SECOND: u64 = 10_000_000;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Page<T> {
    pub items: Vec<T>,
    #[serde(default)]
    pub total_record_count: usize,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Item {
    pub id: String,
    pub name: String,
    pub album: Option<String>,
    pub album_id: Option<String>,
    pub album_artist: Option<String>,
    pub album_artists: Vec<Named>,
    pub artists: Vec<String>,
    pub artist_items: Vec<Named>,
    pub index_number: Option<i32>,
    pub parent_index_number: Option<i32>,
    pub run_time_ticks: Option<u64>,
    pub production_year: Option<i32>,
    pub date_created: Option<String>,
    pub genres: Vec<String>,
    pub container: Option<String>,
    pub media_sources: Vec<MediaSource>,
    pub image_tags: Images,
    pub album_primary_image_tag: Option<String>,
    pub normalization_gain: Option<f64>,
    pub album_normalization_gain: Option<f64>,
    pub user_data: UserData,
    pub media_type: Option<String>,
    pub child_count: Option<usize>,
    pub overview: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Named {
    pub id: String,
    pub name: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Images {
    pub primary: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct UserData {
    pub play_count: i64,
    pub last_played_date: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct MediaSource {
    pub container: Option<String>,
    pub size: Option<i64>,
    pub path: Option<String>,
    pub bitrate: Option<i64>,
    pub media_streams: Vec<MediaStream>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct MediaStream {
    pub r#type: String,
    pub bit_depth: Option<i32>,
    pub bit_rate: Option<i64>,
    pub sample_rate: Option<i32>,
    pub channels: Option<i32>,
}

impl Item {
    pub fn played(&self) -> Option<i64> {
        let date = self.user_data.last_played_date.as_deref()?;
        milliseconds(date)
    }
}

fn credited(artists: Vec<Named>) -> Vec<Artist> {
    artists
        .into_iter()
        .map(Artist::from)
        .filter(|artist| !artist.id.is_empty() && !artist.name.is_empty())
        .collect()
}

impl From<Named> for Artist {
    fn from(artist: Named) -> Self {
        Self {
            id: artist.id,
            name: artist.name,
        }
    }
}

impl From<Item> for Artist {
    fn from(artist: Item) -> Self {
        Self {
            id: artist.id,
            name: artist.name,
        }
    }
}

impl From<Item> for Album {
    fn from(album: Item) -> Self {
        let played = album.played();
        let artist = album.album_artist.unwrap_or_default();
        Self {
            cover: album.image_tags.primary.map(|_| album.id.clone()),
            id: album.id,
            name: album.name,
            artist,
            artists: credited(album.album_artists),
            year: album.production_year.filter(|year| *year > 0),
            added: date(album.date_created),
            plays: album.user_data.play_count,
            rating: 0,
            played,
            genres: album.genres,
        }
    }
}

impl From<Item> for SongFile {
    fn from(song: Item) -> Self {
        let source = song.media_sources.into_iter().next().unwrap_or_default();
        let mut streams = source.media_streams.into_iter();
        let audio = streams.find(|stream| stream.r#type == "Audio");
        let audio = audio.unwrap_or_default();
        let rate = audio.bit_rate.or(source.bitrate);
        Self {
            format: source.container.or(song.container),
            kbps: positive(rate.map(|rate| rate / 1000)),
            sample_rate: positive(audio.sample_rate),
            bit_depth: positive(audio.bit_depth),
            channels: positive(audio.channels),
            size: positive(source.size),
            path: source.path,
        }
    }
}

impl From<Item> for Song {
    fn from(song: Item) -> Self {
        let album_cover = song
            .album_id
            .clone()
            .filter(|_| song.album_primary_image_tag.is_some());
        let lossless = song
            .media_sources
            .iter()
            .flat_map(|source| &source.media_streams)
            .any(|stream| stream.r#type == "Audio" && stream.bit_depth.is_some_and(|it| it > 0));
        let artist = if song.artists.is_empty() {
            song.album_artist.unwrap_or_default()
        } else {
            song.artists.join(", ")
        };
        Self {
            cover: album_cover.or_else(|| song.image_tags.primary.map(|_| song.id.clone())),
            id: song.id,
            title: song.name,
            artist,
            artists: credited(song.artist_items),
            album: song.album.unwrap_or_default(),
            album_id: song.album_id,
            disc: song.parent_index_number.unwrap_or(1),
            track: song.index_number,
            duration: Duration::from_secs(song.run_time_ticks.unwrap_or(0) / TICKS_PER_SECOND),
            suffix: song.container,
            lossless,
            loudness: Loudness {
                song: Level::new(song.normalization_gain, None),
                album: Level::new(song.album_normalization_gain, None),
            },
            year: song.production_year.filter(|year| *year > 0),
            added: date(song.date_created),
            plays: song.user_data.play_count,
            rating: 0,
            genres: song.genres,
        }
    }
}
