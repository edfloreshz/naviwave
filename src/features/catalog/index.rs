use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

use unicode_normalization::{UnicodeNormalization as _, char::is_combining_mark};

use super::Filter;
use crate::{
    server::{
        Album, AlbumOrder, AlbumPlays, AlbumSource, Artist, Contents, Period, Song, decade_of,
    },
    ui::count,
};

const ARTISTS: usize = 8;
const ALBUMS: usize = 16;
const SONGS: usize = 50;

#[derive(Default)]
pub struct SearchResults {
    pub artists: Vec<ArtistSummary>,
    pub albums: Vec<Album>,
    pub songs: Vec<Arc<Song>>,
    pub more: bool,
}

pub struct ArtistSummary {
    pub artist: Artist,
    pub albums: usize,
    pub picture: Option<String>,
    pub cover: Option<String>,
}

#[derive(Clone, Default)]
pub struct ArtistAlbums {
    pub own: Vec<Album>,
    pub appears_on: Vec<Album>,
}

pub struct GenreSummary {
    pub name: String,
    pub albums: usize,
    pub songs: usize,
    pub cover: Option<String>,
}

pub struct PeriodSummary {
    pub period: Period,
    pub albums: usize,
    pub songs: usize,
    pub cover: Option<String>,
}

pub struct Index {
    contents: Contents,
    artists: Vec<Key>,
    albums: Vec<Key>,
    songs: Vec<Key>,
    places: HashMap<String, usize>,
}

struct Key {
    text: String,
    name: usize,
}

struct Query {
    text: String,
    words: Vec<String>,
}

impl Index {
    pub fn new(mut contents: Contents) -> Self {
        let mut songs: Vec<_> = contents
            .songs
            .drain(..)
            .map(|song| (Key::new(&song.title, &[&song.artist, &song.album]), song))
            .collect();
        songs.sort_by(|(a, _), (b, _)| a.text.split_at(a.name).cmp(&b.text.split_at(b.name)));
        let (songs, sorted) = songs.into_iter().unzip();
        contents.songs = sorted;
        let places = contents.songs.iter().map(|song| song.id.clone());
        let places = places.zip(0..).collect();
        Self {
            artists: contents
                .artists
                .iter()
                .map(|artist| Key::new(&artist.name, &[]))
                .collect(),
            albums: contents
                .albums
                .iter()
                .map(|album| Key::new(&album.name, &[&album.artist]))
                .collect(),
            songs,
            places,
            contents,
        }
    }

    pub fn modified(&self) -> Option<i64> {
        self.contents.modified
    }

    pub fn contents(&self) -> &Contents {
        &self.contents
    }

    pub fn song(&self, id: &str) -> Option<&Arc<Song>> {
        self.contents.songs.get(*self.places.get(id)?)
    }

    pub fn rate(&mut self, id: &str, rating: u8) {
        if let Some(place) = self.places.get(id) {
            Arc::make_mut(&mut self.contents.songs[*place]).rating = rating;
            return;
        }
        let mut albums = self.contents.albums.iter_mut();
        if let Some(album) = albums.find(|album| album.id == id) {
            album.rating = rating;
        }
    }

    pub fn album_plays(&self) -> HashMap<String, i64> {
        let albums = self.contents.albums.iter();
        albums
            .map(|album| (album.id.clone(), album.plays))
            .collect()
    }

    pub fn update_plays(&mut self, updates: Vec<AlbumPlays>) {
        for update in updates {
            let mut albums = self.contents.albums.iter_mut();
            if let Some(album) = albums.find(|album| album.id == update.album) {
                album.plays = update.plays;
            }
            for (id, plays) in update.songs {
                if let Some(index) = self.places.get(&id) {
                    Arc::make_mut(&mut self.contents.songs[*index]).plays = plays;
                }
            }
        }
    }

    pub fn search(&self, query: &str) -> SearchResults {
        let query = Query::new(query);
        let mut artists = query.best(&self.artists, &self.contents.artists, ARTISTS + 1);
        let mut albums = query.best(&self.albums, &self.contents.albums, ALBUMS + 1);
        let mut songs = query.best(&self.songs, &self.contents.songs, SONGS + 1);
        let more = artists.len() > ARTISTS || albums.len() > ALBUMS || songs.len() > SONGS;
        artists.truncate(ARTISTS);
        albums.truncate(ALBUMS);
        songs.truncate(SONGS);
        SearchResults {
            artists: self.summaries(&artists),
            albums,
            songs,
            more,
        }
    }

    pub fn albums(&self, source: &AlbumSource) -> Option<Vec<Album>> {
        let mut albums: Vec<_> = self.contents.albums.iter().collect();
        match source {
            AlbumSource::Library(AlbumOrder::Name | AlbumOrder::Random) => {}
            AlbumSource::Period(period) => albums.retain(|album| period.contains(album.year)),
            AlbumSource::Library(AlbumOrder::Added) => {
                albums.sort_by(|a, b| b.added.cmp(&a.added));
            }
            AlbumSource::Library(AlbumOrder::Played | AlbumOrder::MostPlayed) => return None,
            AlbumSource::Genre(genre) => {
                let genre = normalize(genre);
                let songs = self.contents.songs.iter();
                let appears: HashSet<_> = songs
                    .filter(|song| has_genre(&song.genres, &genre))
                    .filter_map(|song| song.album_id.as_deref())
                    .collect();
                albums.retain(|album| {
                    appears.contains(album.id.as_str()) || has_genre(&album.genres, &genre)
                });
            }
        }
        Some(albums.into_iter().cloned().collect())
    }

    pub fn artist_albums(&self, artist: &Artist) -> ArtistAlbums {
        let credits = |artists: &[Artist]| artists.iter().any(|it| it.id == artist.id);
        let songs = self.contents.songs.iter();
        let appears: HashSet<_> = songs
            .filter(|song| credits(&song.artists))
            .filter_map(|song| song.album_id.as_deref())
            .collect();
        let mut albums = ArtistAlbums::default();
        for album in &self.contents.albums {
            if credits(&album.artists) {
                albums.own.push(album.clone());
            } else if appears.contains(album.id.as_str()) {
                albums.appears_on.push(album.clone());
            }
        }
        albums
    }

    pub fn most_played(&self, artist: &Artist, count: usize) -> Vec<Arc<Song>> {
        let songs = self.contents.songs.iter();
        let mut songs: Vec<_> = songs
            .filter(|song| song.plays > 0 && song.artists.iter().any(|it| it.id == artist.id))
            .cloned()
            .collect();
        songs.sort_by_key(|song| Reverse(song.plays));
        songs.truncate(count);
        songs
    }

    pub fn genres(&self) -> Vec<GenreSummary> {
        #[derive(Default)]
        struct Found<'a> {
            name: &'a str,
            albums: HashSet<&'a str>,
            songs: usize,
        }
        let mut keys: HashMap<&str, String> = HashMap::new();
        let mut genres: BTreeMap<String, Found> = BTreeMap::new();
        let songs = self.contents.songs.iter();
        let songs = songs.map(|song| (&song.genres, song.album_id.as_deref(), 1));
        let albums = self.contents.albums.iter();
        let albums = albums.map(|album| (&album.genres, Some(album.id.as_str()), 0));
        for (names, album, songs) in songs.chain(albums) {
            for name in names {
                let key = keys.entry(name).or_insert_with(|| normalize(name));
                if !genres.contains_key(key) {
                    genres.insert(key.clone(), Found::default());
                }
                if let Some(found) = genres.get_mut(key) {
                    if found.name.is_empty() {
                        found.name = name;
                    }
                    found.albums.extend(album);
                    found.songs += songs;
                }
            }
        }
        let albums = self.contents.albums.iter();
        let albums: HashMap<_, _> = albums.map(|album| (album.id.as_str(), album)).collect();
        genres
            .into_values()
            .map(|found| {
                let albums = found.albums.iter().filter_map(|id| albums.get(id));
                let latest = albums
                    .filter(|album| album.cover.is_some())
                    .max_by_key(|album| (album.year, &album.id));
                GenreSummary {
                    name: found.name.to_owned(),
                    albums: found.albums.len(),
                    songs: found.songs,
                    cover: latest.and_then(|album| album.cover.clone()),
                }
            })
            .collect()
    }

    pub fn genre_songs(&self, genre: &str) -> Vec<Arc<Song>> {
        let genre = normalize(genre);
        let songs = self.contents.songs.iter();
        let mut songs: Vec<_> = songs
            .filter(|song| has_genre(&song.genres, &genre))
            .cloned()
            .collect();
        songs.sort_by(|a, b| {
            (&a.album, &a.album_id, a.disc, a.track).cmp(&(&b.album, &b.album_id, b.disc, b.track))
        });
        songs
    }

    pub fn years(&self) -> Vec<(PeriodSummary, Vec<PeriodSummary>)> {
        let mut songs: HashMap<&str, usize> = HashMap::new();
        for album in self
            .contents
            .songs
            .iter()
            .filter_map(|song| song.album_id.as_deref())
        {
            *songs.entry(album).or_default() += 1;
        }
        let mut years: BTreeMap<i32, PeriodSummary> = BTreeMap::new();
        for album in &self.contents.albums {
            let Some(year) = album.year else {
                continue;
            };
            let summary = years.entry(year).or_insert_with(|| PeriodSummary {
                period: Period::Year(year),
                albums: 0,
                songs: 0,
                cover: None,
            });
            summary.albums += 1;
            summary.songs += songs.get(album.id.as_str()).copied().unwrap_or_default();
            summary.cover = summary.cover.take().or_else(|| album.cover.clone());
        }
        let mut decades: BTreeMap<i32, Vec<PeriodSummary>> = BTreeMap::new();
        for (year, summary) in years {
            decades.entry(decade_of(year)).or_default().push(summary);
        }
        decades
            .into_iter()
            .map(|(decade, years)| {
                let summary = PeriodSummary {
                    period: Period::Decade(decade),
                    albums: years.iter().map(|year| year.albums).sum(),
                    songs: years.iter().map(|year| year.songs).sum(),
                    cover: years.iter().rev().find_map(|year| year.cover.clone()),
                };
                (summary, years)
            })
            .collect()
    }

    pub fn period_songs(&self, period: Period) -> Vec<Arc<Song>> {
        let mut albums: Vec<_> = self.contents.albums.iter().collect();
        albums.retain(|album| period.contains(album.year));
        albums.sort_by_key(|album| album.year);
        let places: HashMap<_, _> = albums
            .iter()
            .map(|album| album.id.as_str())
            .zip(0..)
            .collect();
        let songs = self.contents.songs.iter();
        let mut songs: Vec<(usize, _)> = songs
            .filter_map(|song| Some((*places.get(song.album_id.as_deref()?)?, song.clone())))
            .collect();
        songs.sort_by_key(|(place, song)| (*place, song.disc, song.track));
        songs.into_iter().map(|(_, song)| song).collect()
    }

    pub fn artists(&self) -> Vec<ArtistSummary> {
        let mut summaries = self.summaries(&self.contents.artists);
        summaries.retain(|summary| summary.albums > 0);
        summaries
    }

    pub fn summaries(&self, artists: &[Artist]) -> Vec<ArtistSummary> {
        let mut albums: HashMap<&str, Vec<&Album>> = HashMap::new();
        for album in &self.contents.albums {
            for artist in &album.artists {
                albums.entry(&artist.id).or_default().push(album);
            }
        }
        artists
            .iter()
            .map(|artist| {
                let albums = albums
                    .get(artist.id.as_str())
                    .map_or(&[][..], Vec::as_slice);
                let latest = albums
                    .iter()
                    .filter(|album| album.cover.is_some())
                    .max_by_key(|album| album.year);
                ArtistSummary {
                    artist: artist.clone(),
                    albums: albums.len(),
                    picture: self.picture(artist).cloned(),
                    cover: latest.and_then(|album| album.cover.clone()),
                }
            })
            .collect()
    }

    pub fn picture(&self, artist: &Artist) -> Option<&String> {
        self.contents.pictures.get(&artist.id)
    }

    pub fn album(&self, id: &str) -> Option<Album> {
        let mut albums = self.contents.albums.iter();
        albums.find(|album| album.id == id).cloned()
    }

    pub fn songs(&self, filter: &Filter) -> Vec<Arc<Song>> {
        self.songs
            .iter()
            .zip(&self.contents.songs)
            .filter(|(key, _)| filter.normalized(&key.text))
            .map(|(_, song)| song.clone())
            .collect()
    }

    pub fn artist_songs(&self, artist: &Artist) -> Vec<Arc<Song>> {
        let credits = |artists: &[Artist]| artists.iter().any(|it| it.id == artist.id);
        let albums = self.contents.albums.iter();
        let albums: HashMap<_, _> = albums
            .filter(|album| credits(&album.artists))
            .map(|album| (album.id.as_str(), album.year))
            .collect();
        let year = |song: &Song| albums.get(song.album_id.as_deref()?).copied();
        let songs = self.contents.songs.iter();
        let mut songs: Vec<_> = songs
            .filter(|song| match albums.is_empty() {
                true => credits(&song.artists),
                false => year(song).is_some(),
            })
            .cloned()
            .collect();
        songs.sort_by(|a, b| {
            let key = |song: &Song| year(song).flatten().or(song.year);
            (key(a), &a.album, &a.album_id, a.disc, a.track).cmp(&(
                key(b),
                &b.album,
                &b.album_id,
                b.disc,
                b.track,
            ))
        });
        songs
    }

    pub fn album_songs(&self, album: &str) -> Vec<Arc<Song>> {
        let mut songs: Vec<_> = self
            .contents
            .songs
            .iter()
            .filter(|song| song.album_id.as_deref() == Some(album))
            .cloned()
            .collect();
        songs.sort_by(|a, b| (a.disc, a.track, &a.title).cmp(&(b.disc, b.track, &b.title)));
        songs
    }
}

fn has_genre(genres: &[String], genre: &str) -> bool {
    genres.iter().any(|it| normalize(it) == genre)
}

impl GenreSummary {
    pub fn detail(&self) -> String {
        format!(
            "{}, {}",
            count(self.albums, "album"),
            count(self.songs, "song")
        )
    }
}

impl PeriodSummary {
    pub fn detail(&self) -> String {
        format!(
            "{}, {}",
            count(self.albums, "album"),
            count(self.songs, "song")
        )
    }
}

impl ArtistSummary {
    pub fn detail(&self) -> String {
        count(self.albums, "album")
    }
}

impl SearchResults {
    pub fn is_empty(&self) -> bool {
        self.artists.is_empty() && self.albums.is_empty() && self.songs.is_empty()
    }
}

impl Key {
    fn new(name: &str, details: &[&str]) -> Self {
        let mut text = format!(" {}", normalize(name));
        let name = text.len();
        text.push(' ');
        for detail in details {
            text.push_str(&normalize(detail));
            text.push(' ');
        }
        Self { text, name }
    }
}

impl Query {
    fn new(query: &str) -> Self {
        let text = format!(" {}", normalize(query));
        let words = text
            .split_whitespace()
            .map(|word| format!(" {word}"))
            .collect();
        Self { text, words }
    }

    fn best<T: Clone>(&self, keys: &[Key], items: &[T], limit: usize) -> Vec<T> {
        let mut matches: Vec<_> = keys
            .iter()
            .enumerate()
            .filter_map(|(index, key)| Some((self.rank(key)?, &key.text, index)))
            .collect();
        matches.sort_unstable();
        matches
            .iter()
            .take(limit)
            .map(|(_, _, index)| items[*index].clone())
            .collect()
    }

    fn rank(&self, key: &Key) -> Option<u8> {
        let inside = |text: &str| self.words.iter().all(|word| text.contains(&word[1..]));
        let starting = |text: &str| self.words.iter().all(|word| text.contains(word.as_str()));
        if self.words.is_empty() || !inside(&key.text) {
            return None;
        }
        let name = &key.text[..key.name];
        Some(if name == self.text {
            0
        } else if name.starts_with(&self.text) {
            1
        } else if starting(name) {
            2
        } else if key.text.contains(&format!("{} ", self.text)) {
            3
        } else if key.text.contains(&self.text) {
            4
        } else if starting(&key.text) {
            5
        } else if inside(name) {
            6
        } else {
            7
        })
    }
}

pub fn best_named<T: Clone>(
    query: &str,
    items: &[T],
    name: impl Fn(&T) -> &str,
    limit: usize,
) -> Vec<T> {
    let keys: Vec<_> = items.iter().map(|item| Key::new(name(item), &[])).collect();
    Query::new(query).best(&keys, items, limit)
}

pub fn normalize(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    for character in text.nfkd() {
        match character {
            '\'' | '’' | '‘' | '`' => {}
            'ø' | 'Ø' => clean.push('o'),
            'ł' | 'Ł' => clean.push('l'),
            'đ' | 'Đ' => clean.push('d'),
            'æ' | 'Æ' => clean.push_str("ae"),
            'œ' | 'Œ' => clean.push_str("oe"),
            'ß' => clean.push_str("ss"),
            _ if is_combining_mark(character) => {}
            _ if character.is_alphanumeric() => clean.extend(character.to_lowercase()),
            _ if clean.is_empty() || clean.ends_with(' ') => {}
            _ => clean.push(' '),
        }
    }
    let clean = clean.trim_end();
    if clean.is_empty() {
        text.trim().to_lowercase()
    } else {
        clean.to_owned()
    }
}
