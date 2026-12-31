use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use anyhow::Result;
use jiff::Timestamp;
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

use super::{
    Jellyfin, is_missing,
    wire::{Item, Page},
};
use crate::server::{
    ALBUM_PAGE, Album, AlbumOrder, AlbumPlays, AlbumSource, Artist, ArtistInfo, CONTENTS_VERSION,
    COVER_REQUESTS, Contents, Favorite, Lyrics, Pending, PlayQueue, Song, SongFile, Starred,
    models::LyricLine, spawn,
};

const PAGE: usize = 500;
const RECENT_PAGE: usize = 100;
const IDS_PER_REQUEST: usize = 100;
const SONG_FIELDS: &str = "Genres,DateCreated,MediaSources";
const ALBUM_FIELDS: &str = "Genres,DateCreated";
const SIMILAR_ARTISTS: &str = "30";
const COUNT_BITS: u32 = 24;
const CLOCK_SLACK: i64 = 60;

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Words {
    metadata: WordsInfo,
    lyrics: Vec<Line>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct WordsInfo {
    offset: Option<i64>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Line {
    text: String,
    start: Option<i64>,
}

#[derive(Default)]
struct Tally {
    plays: i64,
    played: Option<i64>,
}

impl Jellyfin {
    pub fn albums(&self, source: &AlbumSource, offset: usize) -> Pending<Vec<Album>> {
        let server = self.clone();
        let source = source.clone();
        spawn(async move {
            let start = offset.to_string();
            let limit = ALBUM_PAGE.to_string();
            let years = match &source {
                AlbumSource::Period(period) => {
                    period.years().map(|year| year.to_string()).collect()
                }
                _ => Vec::new(),
            };
            let years = years.join(",");
            let mut query = vec![("sortBy", "SortName")];
            match &source {
                AlbumSource::Library(AlbumOrder::Played | AlbumOrder::MostPlayed) => {
                    let recent = matches!(source, AlbumSource::Library(AlbumOrder::Played));
                    return server.played_albums(recent, offset).await;
                }
                AlbumSource::Library(order) => {
                    match order {
                        AlbumOrder::Added => {
                            query = vec![("sortBy", "DateCreated"), ("sortOrder", "Descending")];
                        }
                        AlbumOrder::Random => query = vec![("sortBy", "Random")],
                        _ => {}
                    }
                    query.extend([("startIndex", start.as_str()), ("limit", &limit)]);
                }
                AlbumSource::Genre(genre) => query.extend([
                    ("genres", genre.as_str()),
                    ("startIndex", &start),
                    ("limit", &limit),
                ]),
                AlbumSource::Period(_) => query.extend([
                    ("years", years.as_str()),
                    ("startIndex", &start),
                    ("limit", &limit),
                ]),
            }
            let found = server.items("MusicAlbum", ALBUM_FIELDS, &query).await?;
            Ok(found.items.into_iter().map(Album::from).collect())
        })
    }

    pub fn songs(&self, album: &str) -> Pending<Vec<Arc<Song>>> {
        let server = self.clone();
        let album = album.to_owned();
        spawn(async move { server.album_songs(&album).await })
    }

    pub fn similar(&self, song: &str, count: usize) -> Pending<Vec<Arc<Song>>> {
        let server = self.clone();
        let path = format!("Items/{song}/InstantMix");
        spawn(async move {
            let user = server.session().await?.user.clone();
            let limit = count.to_string();
            let query = [
                ("userId", user.as_str()),
                ("limit", &limit),
                ("fields", SONG_FIELDS),
            ];
            let found: Page<Item> = server.get(&path, &query).await?;
            Ok(found
                .items
                .into_iter()
                .map(Song::from)
                .map(Arc::new)
                .collect())
        })
    }

    pub fn play_queue(&self) -> Pending<Option<PlayQueue>> {
        Box::pin(async { Ok(None) })
    }

    pub fn save_play_queue(&self, _: &[Arc<Song>], _: Duration) -> Pending<()> {
        Box::pin(async { Ok(()) })
    }

    pub fn artist_albums(&self, artist: &Artist) -> Pending<Vec<Album>> {
        let server = self.clone();
        let id = artist.id.clone();
        spawn(async move {
            let query = [("albumArtistIds", id.as_str())];
            let found = server.every("MusicAlbum", ALBUM_FIELDS, &query).await?;
            Ok(found.into_iter().map(Album::from).collect())
        })
    }

    pub fn artist_info(&self, artist: &Artist) -> Pending<ArtistInfo> {
        let server = self.clone();
        let item = format!("Items/{}", artist.id);
        let similar = format!("Artists/{}/Similar", artist.id);
        spawn(async move {
            let user = server.session().await?.user.clone();
            let user = ("userId", user.as_str());
            let artist: Item = server.get(&item, &[user]).await?;
            let query = [user, ("limit", SIMILAR_ARTISTS)];
            let similar: Result<Page<Item>> = server.get(&similar, &query).await;
            let similar = similar.map(|page| page.items).unwrap_or_default();
            let similar = similar.into_iter().map(Artist::from).collect();
            Ok(ArtistInfo::new(artist.overview, similar))
        })
    }

    pub fn top_songs(&self, _: &Artist, _: usize) -> Pending<Vec<Arc<Song>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    pub fn song_file(&self, song: &Song) -> Pending<SongFile> {
        let server = self.clone();
        let path = format!("Items/{}", song.id);
        spawn(async move {
            let user = server.session().await?.user.clone();
            let song: Item = server.get(&path, &[("userId", user.as_str())]).await?;
            Ok(song.into())
        })
    }

    pub fn contents(&self, known: Option<i64>) -> Pending<Option<Contents>> {
        let server = self.clone();
        spawn(async move {
            let now = Timestamp::now().as_second() - CLOCK_SLACK;
            let kinds = "Audio,MusicAlbum";
            let total = server.count(kinds, &[]).await?;
            let total = total as i64 & ((1 << COUNT_BITS) - 1);
            if let Some(known) = known
                && known & ((1 << COUNT_BITS) - 1) == total
            {
                let since = Timestamp::from_second(known >> COUNT_BITS)?.to_string();
                if server.count(kinds, &[("minDateLastSaved", &since)]).await? == 0 {
                    return Ok(None);
                }
            }

            let songs = server.every("Audio", SONG_FIELDS, &[]).await?;
            let mut tallies = HashMap::new();
            tally(&mut tallies, &songs);
            let songs: Vec<_> = songs.into_iter().map(Song::from).map(Arc::new).collect();
            let albums = server.every("MusicAlbum", ALBUM_FIELDS, &[]).await?;
            let albums = albums
                .into_iter()
                .map(|album| counted(album, &tallies))
                .collect();
            let user = server.session().await?.user.clone();
            let query = [("userId", user.as_str()), ("sortBy", "SortName")];
            let artists: Page<Item> = server.get("Artists/AlbumArtists", &query).await?;
            let pictured = artists.items.iter();
            let pictured = pictured.filter(|artist| artist.image_tags.primary.is_some());
            let pictures = pictured
                .map(|artist| (artist.id.clone(), artist.id.clone()))
                .collect();
            Ok(Some(Contents {
                modified: Some(now << COUNT_BITS | total),
                version: CONTENTS_VERSION,
                artists: artists.items.into_iter().map(Artist::from).collect(),
                pictures,
                albums,
                songs,
            }))
        })
    }

    pub fn new_plays(&self, known: HashMap<String, i64>) -> Pending<Vec<AlbumPlays>> {
        let server = self.clone();
        spawn(async move {
            let mut updates = Vec::new();
            let mut seen = HashSet::new();
            let limit = RECENT_PAGE.to_string();
            for page in 0.. {
                let start = (page * RECENT_PAGE).to_string();
                let query = [
                    ("filters", "IsPlayed"),
                    ("sortBy", "DatePlayed"),
                    ("sortOrder", "Descending"),
                    ("startIndex", start.as_str()),
                    ("limit", &limit),
                ];
                let found = server.items("Audio", "", &query).await?.items;
                let last = found.len() < RECENT_PAGE;
                let before = updates.len();
                for album in found.into_iter().filter_map(|song| song.album_id) {
                    let Some(plays) = known.get(&album) else {
                        continue;
                    };
                    if !seen.insert(album.clone()) {
                        continue;
                    }
                    let songs = server.album_songs(&album).await?;
                    let total = songs.iter().map(|song| song.plays).sum();
                    if total != *plays {
                        updates.push(AlbumPlays {
                            album,
                            plays: total,
                            songs: songs
                                .iter()
                                .map(|song| (song.id.clone(), song.plays))
                                .collect(),
                        });
                    }
                }
                if last || updates.len() == before {
                    break;
                }
            }
            Ok(updates)
        })
    }

    pub fn cover(&self, id: &str, size: i32) -> Pending<Vec<u8>> {
        let server = self.clone();
        let id = id.to_owned();
        spawn(async move {
            let _permit = COVER_REQUESTS.acquire().await?;
            let path = format!("Items/{id}/Images/Primary");
            let size = size.to_string();
            let query = [
                ("maxWidth", size.as_str()),
                ("maxHeight", &size),
                ("quality", "90"),
            ];
            server.call(Method::GET, &path, &query, None).await
        })
    }

    pub fn lyrics(&self, song: &Song) -> Pending<Option<Lyrics>> {
        let server = self.clone();
        let path = format!("Audio/{}/Lyrics", song.id);
        spawn(async move {
            let found: Words = match server.get(&path, &[]).await {
                Ok(found) => found,
                Err(error) if is_missing(&error) => return Ok(None),
                Err(error) => return Err(error),
            };
            let offset = found.metadata.offset.unwrap_or_default();
            let synced = found.lyrics.iter().all(|line| line.start.is_some());
            let lines = found.lyrics.into_iter().map(|line| LyricLine {
                start: line
                    .start
                    .filter(|_| synced)
                    .map(|start| Duration::from_micros((start - offset).max(0) as u64 / 10)),
                text: line.text.trim().to_owned(),
            });
            Ok(Lyrics::new(synced, lines.collect()))
        })
    }

    pub fn now_playing(&self, song: &str) -> Pending<()> {
        let server = self.clone();
        let body = json!({
            "ItemId": song,
            "PositionTicks": 0,
            "CanSeek": true,
            "PlayMethod": "DirectStream",
        });
        spawn(async move {
            let path = "Sessions/Playing/Progress";
            server.call(Method::POST, path, &[], Some(&body)).await?;
            Ok(())
        })
    }

    pub fn report_play(&self, song: &str, time: i64) -> Pending<()> {
        let server = self.clone();
        let path = format!("UserPlayedItems/{song}");
        spawn(async move {
            let time = Timestamp::from_millisecond(time)?.to_string();
            let query = [("datePlayed", time.as_str())];
            skip_missing(server.call(Method::POST, &path, &query, None).await)
        })
    }

    pub fn starred(&self) -> Pending<Starred> {
        let server = self.clone();
        spawn(async move {
            let favorite = [("filters", "IsFavorite"), ("sortBy", "SortName")];
            let songs = server.every("Audio", SONG_FIELDS, &favorite).await?;
            let albums = server.every("MusicAlbum", ALBUM_FIELDS, &favorite).await?;
            let user = server.session().await?.user.clone();
            let query = [
                ("userId", user.as_str()),
                ("isFavorite", "true"),
                ("sortBy", "SortName"),
            ];
            let artists: Page<Item> = server.get("Artists", &query).await?;
            Ok(Starred {
                artists: artists.items.into_iter().map(Artist::from).collect(),
                albums: albums.into_iter().map(Album::from).collect(),
                songs: songs.into_iter().map(Song::from).map(Arc::new).collect(),
            })
        })
    }

    pub fn set_rating(&self, _: &str, _: u8) -> Pending<()> {
        spawn(async { Ok(()) })
    }

    pub fn set_starred(&self, item: &Favorite, starred: bool) -> Pending<()> {
        let server = self.clone();
        let id = match item {
            Favorite::Artist(artist) => &artist.id,
            Favorite::Album(album) => &album.id,
            Favorite::Song(song) => &song.id,
        };
        let path = format!("UserFavoriteItems/{id}");
        let method = if starred {
            Method::POST
        } else {
            Method::DELETE
        };
        spawn(async move { skip_missing(server.call(method, &path, &[], None).await) })
    }

    async fn items(&self, kinds: &str, fields: &str, query: &[(&str, &str)]) -> Result<Page<Item>> {
        let user = self.session().await?.user.clone();
        let mut all = vec![
            ("userId", user.as_str()),
            ("includeItemTypes", kinds),
            ("recursive", "true"),
        ];
        if !fields.is_empty() {
            all.push(("fields", fields));
        }
        all.extend_from_slice(query);
        self.get("Items", &all).await
    }

    async fn count(&self, kinds: &str, query: &[(&str, &str)]) -> Result<usize> {
        let mut all = vec![("limit", "0")];
        all.extend_from_slice(query);
        Ok(self.items(kinds, "", &all).await?.total_record_count)
    }

    async fn every(&self, kinds: &str, fields: &str, query: &[(&str, &str)]) -> Result<Vec<Item>> {
        let mut found = Vec::new();
        let limit = PAGE.to_string();
        loop {
            let start = found.len().to_string();
            let mut all = vec![("startIndex", start.as_str()), ("limit", &limit)];
            if !query.iter().any(|(name, _)| *name == "sortBy") {
                all.push(("sortBy", "SortName"));
            }
            all.extend_from_slice(query);
            let page = self.items(kinds, fields, &all).await?.items;
            let complete = page.len() < PAGE;
            found.extend(page);
            if complete {
                return Ok(found);
            }
        }
    }

    async fn album_songs(&self, album: &str) -> Result<Vec<Arc<Song>>> {
        let query = [
            ("parentId", album),
            ("sortBy", "ParentIndexNumber,IndexNumber,SortName"),
        ];
        let found = self.items("Audio", SONG_FIELDS, &query).await?.items;
        Ok(found.into_iter().map(Song::from).map(Arc::new).collect())
    }

    async fn played_albums(&self, recent: bool, offset: usize) -> Result<Vec<Album>> {
        let played = self.every("Audio", "", &[("filters", "IsPlayed")]).await?;
        let mut tallies = HashMap::new();
        tally(&mut tallies, &played);
        let mut albums: Vec<_> = tallies.iter().collect();
        albums.sort_by_key(|(id, tally)| {
            let rank = if recent {
                tally.played.unwrap_or_default()
            } else {
                tally.plays
            };
            (Reverse(rank), Reverse(tally.played), *id)
        });
        let ids: Vec<&str> = albums
            .into_iter()
            .skip(offset)
            .take(ALBUM_PAGE)
            .map(|(id, _)| id.as_str())
            .collect();
        let mut found = HashMap::new();
        for chunk in ids.chunks(IDS_PER_REQUEST) {
            let chunk = chunk.join(",");
            let query = [("ids", chunk.as_str())];
            let page = self.items("MusicAlbum", ALBUM_FIELDS, &query).await?;
            for album in page.items {
                found.insert(album.id.clone(), counted(album, &tallies));
            }
        }
        Ok(ids.into_iter().filter_map(|id| found.remove(id)).collect())
    }
}

fn tally(tallies: &mut HashMap<String, Tally>, songs: &[Item]) {
    for song in songs {
        if let Some(album) = &song.album_id {
            let tally = tallies.entry(album.clone()).or_default();
            tally.plays += song.user_data.play_count;
            tally.played = tally.played.max(song.played());
        }
    }
}

fn counted(album: Item, tallies: &HashMap<String, Tally>) -> Album {
    let mut album = Album::from(album);
    if let Some(tally) = tallies.get(&album.id) {
        album.plays = tally.plays;
        album.played = tally.played;
    }
    album
}

fn skip_missing(result: Result<Vec<u8>>) -> Result<()> {
    match result {
        Err(error) if !is_missing(&error) => Err(error),
        _ => Ok(()),
    }
}
