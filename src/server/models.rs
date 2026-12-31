use std::{
    collections::{HashMap, HashSet},
    ops::RangeInclusive,
    sync::Arc,
    time::Duration,
};

use jiff::Timestamp;
use opensubsonic::data::{AlbumId3, ArtistId3, Child, ItemGenre, ReplayGain, StructuredLyrics};
use serde::{Deserialize, Serialize};

use crate::audio::{Level, Loudness};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum AlbumOrder {
    #[default]
    Name,
    Added,
    Played,
    MostPlayed,
    Random,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Period {
    Year(i32),
    Decade(i32),
}

#[derive(Clone, Debug)]
pub enum AlbumSource {
    Library(AlbumOrder),
    Genre(String),
    Period(Period),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Artist {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct ArtistInfo {
    pub biography: Option<String>,
    pub similar: Vec<Artist>,
}

impl ArtistInfo {
    pub(super) fn new(biography: Option<String>, similar: Vec<Artist>) -> Self {
        let named = |artist: &Artist| !artist.id.is_empty() && !artist.name.is_empty();
        Self {
            biography: biography.and_then(|text| plain_text(&text)),
            similar: similar.into_iter().filter(named).collect(),
        }
    }
}

fn plain_text(html: &str) -> Option<String> {
    let mut text = String::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        text.push_str(&rest[..start]);
        rest = &rest[start..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = rest[1..end].to_lowercase();
        if tag.starts_with("br") || tag == "/p" {
            text.push('\n');
        }
        rest = &rest[end + 1..];
        if tag.starts_with("a ")
            && let Some(close) = rest.find("</a>")
            && rest[..close].starts_with("Read more")
        {
            rest = rest[close + "</a>".len()..].trim_start_matches('.');
        }
    }
    text.push_str(rest);
    let text = [
        ("&nbsp;", " "),
        ("&quot;", "\""),
        ("&#34;", "\""),
        ("&#39;", "'"),
        ("&apos;", "'"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&amp;", "&"),
    ]
    .iter()
    .fold(text, |text, (code, plain)| text.replace(code, plain));
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let text = lines.collect::<Vec<_>>().join("\n\n");
    (!text.is_empty()).then_some(text)
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Contents {
    pub modified: Option<i64>,
    #[serde(default)]
    pub version: u32,
    pub artists: Vec<Artist>,
    #[serde(default)]
    pub pictures: HashMap<String, String>,
    pub albums: Vec<Album>,
    pub songs: Vec<Arc<Song>>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Starred {
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub songs: Vec<Arc<Song>>,
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Favorite {
    Artist(Artist),
    Album(Album),
    Song(Arc<Song>),
}

#[derive(Clone)]
pub enum Rated {
    Album(Album),
    Song(Arc<Song>),
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub editable: bool,
    pub count: usize,
    pub changed: Option<String>,
    pub songs: Option<Vec<Arc<Song>>>,
}

#[derive(Clone)]
pub enum PlaylistChange {
    Rename(String),
    Add(Vec<Arc<Song>>),
    Remove(Vec<usize>),
    Move { from: Vec<usize>, to: usize },
    Delete,
}

impl Rated {
    pub fn id(&self) -> &str {
        match self {
            Self::Album(album) => &album.id,
            Self::Song(song) => &song.id,
        }
    }
}

impl PlaylistChange {
    pub fn describe(&self) -> &'static str {
        match self {
            Self::Rename(_) => "rename the playlist",
            Self::Add(_) => "add to the playlist",
            Self::Remove(_) => "remove from the playlist",
            Self::Move { .. } => "reorder the playlist",
            Self::Delete => "delete the playlist",
        }
    }
}

pub fn relocate<T>(items: &mut Vec<T>, moved: &[usize], to: usize) {
    let moved: HashSet<usize> = moved.iter().copied().collect();
    let Some(first) = moved.iter().min().copied() else {
        return;
    };
    if to >= items.len() || moved.contains(&to) || moved.iter().any(|from| *from >= items.len()) {
        return;
    }
    let before = (0..to).filter(|index| !moved.contains(index)).count();
    let place = before + usize::from(first < to);
    let (mut taken, mut rest) = (Vec::new(), Vec::new());
    for (index, item) in items.drain(..).enumerate() {
        if moved.contains(&index) {
            taken.push(item);
        } else {
            rest.push(item);
        }
    }
    rest.splice(place..place, taken);
    *items = rest;
}

impl Song {
    pub fn leads_into(&self, next: &Self) -> bool {
        let follows = match (self.track, next.track) {
            (Some(track), Some(next_track)) if self.disc == next.disc => next_track == track + 1,
            (_, Some(next_track)) => next.disc == self.disc + 1 && next_track == 1,
            _ => false,
        };
        follows && self.album_id.is_some() && self.album_id == next.album_id
    }
}

impl Playlist {
    pub const SMART: &str = "smart-";

    pub fn is_smart(&self) -> bool {
        self.id.starts_with(Self::SMART)
    }

    pub fn missing(&self, songs: &[Arc<Song>]) -> Vec<Arc<Song>> {
        let known = self.songs.as_deref().unwrap_or_default();
        let known: HashSet<&str> = known.iter().map(|song| song.id.as_str()).collect();
        songs
            .iter()
            .filter(|song| !known.contains(song.id.as_str()))
            .cloned()
            .collect()
    }

    pub fn apply(&mut self, change: PlaylistChange) {
        if let PlaylistChange::Rename(name) = change {
            self.name = name;
            return;
        }
        let Some(songs) = &mut self.songs else {
            return;
        };
        match change {
            PlaylistChange::Add(added) => songs.extend(added),
            PlaylistChange::Remove(removed) => {
                let removed: HashSet<usize> = removed.into_iter().collect();
                let mut places = 0..;
                songs.retain(|_| places.next().is_none_or(|place| !removed.contains(&place)));
            }
            PlaylistChange::Move { from, to } => relocate(songs, &from, to),
            _ => {}
        }
        self.count = songs.len();
    }
}

impl Starred {
    pub fn contains(&self, item: &Favorite) -> bool {
        match item {
            Favorite::Artist(artist) => self.artists.iter().any(|it| it.id == artist.id),
            Favorite::Album(album) => self.albums.iter().any(|it| it.id == album.id),
            Favorite::Song(song) => self.songs.iter().any(|it| it.id == song.id),
        }
    }

    pub fn set(&mut self, item: &Favorite, starred: bool) {
        match item {
            Favorite::Artist(artist) => {
                self.artists.retain(|it| it.id != artist.id);
                if starred {
                    self.artists.insert(0, artist.clone());
                }
            }
            Favorite::Album(album) => {
                self.albums.retain(|it| it.id != album.id);
                if starred {
                    self.albums.insert(0, album.clone());
                }
            }
            Favorite::Song(song) => {
                self.songs.retain(|it| it.id != song.id);
                if starred {
                    self.songs.insert(0, song.clone());
                }
            }
        }
    }
}

impl AlbumOrder {
    pub fn title(self) -> &'static str {
        match self {
            Self::Name => "Albums",
            Self::Added => "Recently added",
            Self::Played => "Recently played",
            Self::MostPlayed => "Most played",
            Self::Random => "Random albums",
        }
    }
}

impl AlbumSource {
    pub fn title(&self) -> String {
        match self {
            Self::Library(order) => order.title().to_owned(),
            Self::Genre(genre) => genre.clone(),
            Self::Period(period) => period.title(),
        }
    }
}

pub fn decade_of(year: i32) -> i32 {
    year.div_euclid(10) * 10
}

impl Period {
    pub fn title(self) -> String {
        match self {
            Self::Year(year) => year.to_string(),
            Self::Decade(decade) => format!("{decade}s"),
        }
    }

    pub fn years(self) -> RangeInclusive<i32> {
        match self {
            Self::Year(year) => year..=year,
            Self::Decade(decade) => decade..=decade + 9,
        }
    }

    pub fn contains(self, year: Option<i32>) -> bool {
        year.is_some_and(|year| self.years().contains(&year))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Album {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub artists: Vec<Artist>,
    pub year: Option<i32>,
    pub added: String,
    #[serde(default)]
    pub plays: i64,
    #[serde(default)]
    pub rating: u8,
    #[serde(default)]
    pub played: Option<i64>,
    pub cover: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub artists: Vec<Artist>,
    pub album: String,
    pub album_id: Option<String>,
    pub disc: i32,
    pub track: Option<i32>,
    pub duration: Duration,
    pub cover: Option<String>,
    pub suffix: Option<String>,
    #[serde(default)]
    pub lossless: bool,
    #[serde(default)]
    pub loudness: Loudness,
    #[serde(default)]
    pub year: Option<i32>,
    #[serde(default)]
    pub added: String,
    #[serde(default)]
    pub plays: i64,
    #[serde(default)]
    pub rating: u8,
    #[serde(default)]
    pub genres: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Lyrics {
    pub synced: bool,
    pub lines: Vec<LyricLine>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LyricLine {
    pub start: Option<Duration>,
    pub text: String,
}

impl Lyrics {
    pub fn plain(text: &str) -> Option<Self> {
        let lines = text.trim().lines().map(|line| LyricLine {
            start: None,
            text: line.trim().to_owned(),
        });
        Self::new(false, lines.collect())
    }

    pub fn best(mut found: Vec<StructuredLyrics>) -> Option<Self> {
        found.retain(|lyrics| !lyrics.line.is_empty());
        let lyrics = found.into_iter().min_by_key(|lyrics| {
            let translated = lyrics.kind.as_ref().is_some_and(|kind| kind != "main");
            (translated, !lyrics.synced)
        })?;
        let offset = lyrics.offset.unwrap_or_default();
        let synced = lyrics.synced && lyrics.line.iter().all(|line| line.start.is_some());
        let lines = lyrics.line.into_iter().map(|line| LyricLine {
            start: line
                .start
                .filter(|_| synced)
                .map(|start| Duration::from_millis((start - offset).max(0.) as u64)),
            text: line.value.trim().to_owned(),
        });
        Self::new(synced, lines.collect())
    }

    pub(super) fn new(synced: bool, mut lines: Vec<LyricLine>) -> Option<Self> {
        lines.sort_by_key(|line| line.start);
        let written = lines.iter().any(|line| !line.text.is_empty());
        written.then_some(Self { synced, lines })
    }

    pub fn line_at(&self, position: Duration) -> Option<usize> {
        let passed = |line: &LyricLine| line.start.is_some_and(|start| start <= position);
        self.lines.partition_point(passed).checked_sub(1)
    }
}

#[derive(Clone, Default)]
pub struct SongFile {
    pub format: Option<String>,
    pub kbps: Option<u32>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u32>,
    pub channels: Option<u32>,
    pub size: Option<u64>,
    pub path: Option<String>,
}

pub struct AlbumPlays {
    pub album: String,
    pub plays: i64,
    pub songs: Vec<(String, i64)>,
}

impl From<ArtistId3> for Artist {
    fn from(artist: ArtistId3) -> Self {
        Self {
            id: artist.id,
            name: artist.name,
        }
    }
}

fn credited(artists: Option<Vec<ArtistId3>>, id: Option<String>, name: &str) -> Vec<Artist> {
    let artists: Vec<_> = artists
        .into_iter()
        .flatten()
        .map(Artist::from)
        .filter(|artist| !artist.id.is_empty() && !artist.name.is_empty())
        .collect();
    if !artists.is_empty() {
        return artists;
    }
    id.filter(|id| !id.is_empty() && !name.is_empty())
        .map(|id| Artist {
            id,
            name: name.to_owned(),
        })
        .into_iter()
        .collect()
}

fn genres(genres: Option<Vec<ItemGenre>>, genre: Option<String>) -> Vec<String> {
    let mut names: Vec<_> = genres
        .into_iter()
        .flatten()
        .map(|genre| genre.name)
        .collect();
    if names.is_empty() {
        names.extend(genre);
    }
    names.retain(|name| !name.trim().is_empty());
    names
}

pub(super) fn date(created: Option<String>) -> String {
    created.unwrap_or_default().trim_end_matches('Z').to_owned()
}

pub(super) fn milliseconds(date: &str) -> Option<i64> {
    let date: Timestamp = date.parse().ok()?;
    Some(date.as_millisecond())
}

impl From<AlbumId3> for Album {
    fn from(album: AlbumId3) -> Self {
        let artist = album.display_artist.or(album.artist).unwrap_or_default();
        Self {
            artists: credited(album.artists, album.artist_id, &artist),
            added: date(album.created),
            genres: genres(album.genres, album.genre),
            plays: album.play_count.unwrap_or_default(),
            rating: stars(album.user_rating),
            played: album.played.as_deref().and_then(milliseconds),
            id: album.id,
            name: album.name,
            artist,
            year: album.year.filter(|year| *year > 0),
            cover: album.cover_art,
        }
    }
}

fn stars(rating: Option<i32>) -> u8 {
    rating.unwrap_or_default().clamp(0, 5) as u8
}

fn loudness(gain: ReplayGain) -> Loudness {
    Loudness {
        song: Level::new(gain.track_gain, gain.track_peak),
        album: Level::new(gain.album_gain, gain.album_peak),
    }
}

pub(super) fn positive<T: TryInto<U>, U: Default + PartialOrd>(number: Option<T>) -> Option<U> {
    let number = number?.try_into().ok()?;
    (number > U::default()).then_some(number)
}

impl From<Child> for SongFile {
    fn from(song: Child) -> Self {
        Self {
            format: song.suffix,
            kbps: positive(song.bit_rate),
            sample_rate: positive(song.sampling_rate),
            bit_depth: positive(song.bit_depth),
            channels: positive(song.channel_count),
            size: positive(song.size),
            path: song.path,
        }
    }
}

impl From<Child> for Song {
    fn from(song: Child) -> Self {
        let artist = song.artist.unwrap_or_default();
        Self {
            artists: credited(song.artists, song.artist_id, &artist),
            id: song.id,
            title: song.title,
            artist,
            album: song.album.unwrap_or_default(),
            album_id: song.album_id,
            disc: song.disc_number.unwrap_or(1),
            track: song.track,
            duration: Duration::from_secs(song.duration.unwrap_or(0).max(0) as u64),
            cover: song.cover_art,
            suffix: song.suffix,
            loudness: song.replay_gain.map_or_else(Loudness::default, loudness),
            lossless: song.bit_depth.is_some_and(|depth| depth > 0),
            year: song.year.filter(|year| *year > 0),
            added: date(song.created),
            genres: genres(song.genres, song.genre),
            plays: song.play_count.unwrap_or_default(),
            rating: stars(song.user_rating),
        }
    }
}

#[derive(Clone)]
pub struct PlayQueue {
    pub songs: Vec<Arc<Song>>,
    pub current: usize,
    pub position: Duration,
    pub app: String,
}
