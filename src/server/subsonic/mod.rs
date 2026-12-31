mod playlists;

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, atomic::AtomicU32},
    time::Duration,
};

use anyhow::{Result, anyhow};
use opensubsonic::{
    AlbumListOptions, AlbumListType, Auth, Client, Error, Search3Options, SubsonicErrorCode,
    data::ArtistId3,
};
use tokio::time::timeout;

use super::{
    ALBUM_PAGE, Album, AlbumOrder, AlbumPlays, AlbumSource, Artist, ArtistInfo, CONTENTS_VERSION,
    COVER_REQUESTS, Contents, Favorite, HTTP, Lyrics, Pending, PlayQueue, Problem, Quality, Song,
    SongFile, Starred, TIMEOUT, lost_connection, spawn,
};
use crate::{
    audio::{self, AudioFile, Source},
    config::Account,
};

const CONTENTS_PAGE: usize = 500;
const PLAYS_PAGE: usize = 100;
const SIMILAR_ARTISTS: i32 = 30;
const ARTIST_PICTURE: &str = "ar-";
const STOCK_PICTURE_BYTES: usize = 546;

#[derive(Clone)]
pub struct Subsonic {
    client: Client,
    username: Arc<str>,
}

impl Subsonic {
    pub fn new(account: &Account, password: &str) -> Result<Self> {
        let auth = Auth::token(&account.username, password);
        let client = Client::new(&account.url, auth)
            .map_err(describe)?
            .with_http_client(HTTP.clone())
            .with_client_name("naviwave");
        Ok(Self {
            client,
            username: account.username.as_str().into(),
        })
    }

    pub async fn ping(&self) -> Result<()> {
        request(self.client.ping()).await
    }

    pub fn albums(&self, source: &AlbumSource, offset: usize) -> Pending<Vec<Album>> {
        let client = self.client.clone();
        let source = source.clone();
        spawn(async move {
            let albums = match source {
                AlbumSource::Library(order) => {
                    let options = AlbumListOptions::new()
                        .size(ALBUM_PAGE as i32)
                        .offset(offset as i32);
                    let order = match order {
                        AlbumOrder::Name => AlbumListType::AlphabeticalByName,
                        AlbumOrder::Added => AlbumListType::Newest,
                        AlbumOrder::Played => AlbumListType::Recent,
                        AlbumOrder::MostPlayed => AlbumListType::Frequent,
                        AlbumOrder::Random => AlbumListType::Random,
                    };
                    request(client.get_album_list2(order, &options)).await?
                }
                AlbumSource::Genre(genre) => {
                    let options = AlbumListOptions::new()
                        .size(ALBUM_PAGE as i32)
                        .offset(offset as i32)
                        .genre(genre);
                    request(client.get_album_list2(AlbumListType::ByGenre, &options)).await?
                }
                AlbumSource::Period(period) => {
                    let years = period.years();
                    let options = AlbumListOptions::new()
                        .size(ALBUM_PAGE as i32)
                        .offset(offset as i32)
                        .from_year(*years.start())
                        .to_year(*years.end());
                    request(client.get_album_list2(AlbumListType::ByYear, &options)).await?
                }
            };
            Ok(albums.into_iter().map(Album::from).collect())
        })
    }

    pub fn songs(&self, album: &str) -> Pending<Vec<Arc<Song>>> {
        let client = self.client.clone();
        let album = album.to_owned();
        spawn(async move {
            let album = request(client.get_album(&album)).await?;
            Ok(album
                .song
                .into_iter()
                .map(Song::from)
                .map(Arc::new)
                .collect())
        })
    }

    pub fn similar(&self, song: &str, count: usize) -> Pending<Vec<Arc<Song>>> {
        let client = self.client.clone();
        let song = song.to_owned();
        spawn(async move {
            let found = request(client.get_similar_songs(&song, Some(count as i32))).await?;
            Ok(found.into_iter().map(Song::from).map(Arc::new).collect())
        })
    }

    pub fn artist_albums(&self, artist: &Artist) -> Pending<Vec<Album>> {
        let client = self.client.clone();
        let id = artist.id.clone();
        spawn(async move {
            let albums = request(client.get_artist(&id)).await?.album;
            Ok(albums.into_iter().map(Album::from).collect())
        })
    }

    pub fn artist_info(&self, artist: &Artist) -> Pending<ArtistInfo> {
        let client = self.client.clone();
        let id = artist.id.clone();
        spawn(async move {
            let count = Some(SIMILAR_ARTISTS);
            let found = request(client.get_artist_info2(&id, count, Some(false))).await?;
            let similar = found.similar_artist.into_iter().map(Artist::from);
            Ok(ArtistInfo::new(found.biography, similar.collect()))
        })
    }

    pub fn top_songs(&self, artist: &Artist, count: usize) -> Pending<Vec<Arc<Song>>> {
        let client = self.client.clone();
        let name = artist.name.clone();
        spawn(async move {
            let found = request(client.get_top_songs(&name, Some(count as i32))).await?;
            Ok(found.into_iter().map(Song::from).map(Arc::new).collect())
        })
    }

    pub fn play_queue(&self) -> Pending<Option<PlayQueue>> {
        let client = self.client.clone();
        spawn(async move {
            let found = match request(client.get_play_queue()).await {
                Ok(found) => found,
                Err(error) if Problem::is_unreachable(&error) => return Err(error),
                Err(_) => return Ok(None),
            };
            let current = found.current.and_then(|current| {
                let mut songs = found.entry.iter();
                songs.position(|song| song.id == current)
            });
            let position = found.position.unwrap_or_default().max(0) as u64;
            Ok(current.map(|current| PlayQueue {
                songs: found
                    .entry
                    .into_iter()
                    .map(Song::from)
                    .map(Arc::new)
                    .collect(),
                current,
                position: Duration::from_millis(position),
                app: found.changed_by,
            }))
        })
    }

    pub fn save_play_queue(&self, songs: &[Arc<Song>], position: Duration) -> Pending<()> {
        let client = self.client.clone();
        let songs: Vec<_> = songs.iter().map(|song| song.id.clone()).collect();
        let position = position.as_millis() as i64;
        spawn(async move {
            let songs: Vec<&str> = songs.iter().map(String::as_str).collect();
            let current = songs.first().copied();
            let position = current.map(|_| position);
            request(client.save_play_queue(&songs, current, position)).await
        })
    }

    pub fn song_file(&self, song: &Song) -> Pending<SongFile> {
        let client = self.client.clone();
        let id = song.id.clone();
        spawn(async move { Ok(request(client.get_song(&id)).await?.into()) })
    }

    pub fn contents(&self, known: Option<i64>) -> Pending<Option<Contents>> {
        let client = self.client.clone();
        spawn(async move {
            let modified = request(client.get_indexes(None, known))
                .await?
                .last_modified;
            if known.is_some() && modified == known {
                return Ok(None);
            }
            let mut contents = list_everything(&client).await?;
            if contents.songs.is_empty() {
                contents = walk_albums(&client).await?;
            }
            contents.modified = modified;
            contents.version = CONTENTS_VERSION;
            Ok(Some(contents))
        })
    }

    pub fn new_plays(&self, known: HashMap<String, i64>) -> Pending<Vec<AlbumPlays>> {
        let client = self.client.clone();
        spawn(async move {
            let mut changed = Vec::new();
            for page in 0.. {
                let options = AlbumListOptions::new()
                    .size(PLAYS_PAGE as i32)
                    .offset(page * PLAYS_PAGE as i32);
                let order = AlbumListType::Recent;
                let albums = request(client.get_album_list2(order, &options)).await?;
                let last = albums.len() < PLAYS_PAGE;
                let before = changed.len();
                changed.extend(albums.into_iter().filter_map(|album| {
                    let plays = album.play_count?;
                    (*known.get(&album.id)? != plays).then_some((album.id, plays))
                }));
                if last || changed.len() == before {
                    break;
                }
            }
            let mut updates = Vec::new();
            for (album, plays) in changed {
                let songs = request(client.get_album(&album)).await?.song;
                updates.push(AlbumPlays {
                    album,
                    plays,
                    songs: songs
                        .into_iter()
                        .map(|song| (song.id, song.play_count.unwrap_or_default()))
                        .collect(),
                });
            }
            Ok(updates)
        })
    }

    pub fn cover(&self, id: &str, size: i32) -> Pending<Vec<u8>> {
        let client = self.client.clone();
        let id = id.to_owned();
        spawn(async move {
            let _permit = COVER_REQUESTS.acquire().await?;
            let bytes = request(client.get_cover_art(&id, Some(size))).await?;
            if id.starts_with(ARTIST_PICTURE) && bytes.len() == STOCK_PICTURE_BYTES {
                return Err(anyhow!("the server has no picture of this artist"));
            }
            Ok(bytes.to_vec())
        })
    }

    pub fn lyrics(&self, song: &Song) -> Pending<Option<Lyrics>> {
        let client = self.client.clone();
        let (id, artist, title) = (song.id.clone(), song.artist.clone(), song.title.clone());
        spawn(async move {
            if let Ok(found) = request(client.get_lyrics_by_song_id(&id, None)).await {
                return Ok(Lyrics::best(found.structured_lyrics));
            }
            let found = request(client.get_lyrics(Some(&artist), Some(&title))).await?;
            Ok(found.value.as_deref().and_then(Lyrics::plain))
        })
    }

    pub fn now_playing(&self, song: &str) -> Pending<()> {
        let client = self.client.clone();
        let song = song.to_owned();
        spawn(async move { request(client.scrobble(&song, None, Some(false))).await })
    }

    pub fn report_play(&self, song: &str, time: i64) -> Pending<()> {
        let client = self.client.clone();
        let song = song.to_owned();
        spawn(async move {
            let report =
                async { skip_refusal(client.scrobble(&song, Some(time), Some(true)).await) };
            request(report).await
        })
    }

    pub fn starred(&self) -> Pending<Starred> {
        let client = self.client.clone();
        spawn(async move {
            let mut found = request(client.get_starred2(None)).await?;
            found.artist.sort_by(|a, b| b.starred.cmp(&a.starred));
            found.album.sort_by(|a, b| b.starred.cmp(&a.starred));
            found.song.sort_by(|a, b| b.starred.cmp(&a.starred));
            Ok(Starred {
                artists: found.artist.into_iter().map(Artist::from).collect(),
                albums: found.album.into_iter().map(Album::from).collect(),
                songs: found
                    .song
                    .into_iter()
                    .map(Song::from)
                    .map(Arc::new)
                    .collect(),
            })
        })
    }

    pub fn set_rating(&self, id: &str, rating: u8) -> Pending<()> {
        let client = self.client.clone();
        let id = id.to_owned();
        spawn(async move {
            let change = async { skip_refusal(client.set_rating(&id, rating.into()).await) };
            request(change).await
        })
    }

    pub fn set_starred(&self, item: &Favorite, starred: bool) -> Pending<()> {
        let client = self.client.clone();
        let item = item.clone();
        spawn(async move {
            let (song, album, artist);
            let (songs, albums, artists): (&[&str], &[&str], &[&str]) = match &item {
                Favorite::Song(item) => {
                    song = [item.id.as_str()];
                    (&song, &[], &[])
                }
                Favorite::Album(item) => {
                    album = [item.id.as_str()];
                    (&[], &album, &[])
                }
                Favorite::Artist(item) => {
                    artist = [item.id.as_str()];
                    (&[], &[], &artist)
                }
            };
            let change = async {
                skip_refusal(if starred {
                    client.star(songs, albums, artists).await
                } else {
                    client.unstar(songs, albums, artists).await
                })
            };
            request(change).await
        })
    }

    pub fn download(
        &self,
        song: &Song,
        quality: Quality,
        file: &Path,
        percent: Arc<AtomicU32>,
    ) -> Pending<u64> {
        let url = self.client.stream_url(&song.id, &quality.options(song));
        let file = file.to_owned();
        let estimate = quality.estimate(song);
        spawn(async move {
            let url = url.map_err(describe)?;
            audio::download(HTTP.clone(), url, &file, estimate, &percent)
                .await
                .map_err(lost_connection)
        })
    }

    pub fn open(&self, track: u64, song: &Song, quality: Quality) -> Pending<Source> {
        let loudness = song.loudness;
        let url = self.client.stream_url(&song.id, &quality.options(song));
        spawn(async move {
            let file = AudioFile::open(HTTP.clone(), url.map_err(describe)?)
                .await
                .map_err(lost_connection)?;
            Ok(Source {
                track,
                start: Duration::ZERO,
                blend: Duration::ZERO,
                loudness,
                file,
            })
        })
    }
}

async fn list_everything(client: &Client) -> Result<Contents> {
    let mut contents = Contents::default();
    let mut artists = Vec::new();
    let count = CONTENTS_PAGE as i32;
    for page in 0.. {
        let offset = page * count;
        let options = Search3Options::new()
            .artist_count(count)
            .artist_offset(offset)
            .album_count(0)
            .song_count(count)
            .song_offset(offset);
        let found = request(client.search3("", &options)).await?;
        let complete = found.artist.len().max(found.song.len()) < CONTENTS_PAGE;
        artists.extend(found.artist);
        contents
            .songs
            .extend(found.song.into_iter().map(Song::from).map(Arc::new));
        if complete {
            break;
        }
    }
    contents.pictures = pictures(&artists);
    contents.artists = sorted(artists);
    contents.albums = all_albums(client).await?;
    Ok(contents)
}

fn pictures(artists: &[ArtistId3]) -> HashMap<String, String> {
    let pictures = artists.iter().filter_map(|artist| {
        let picture = artist.cover_art.clone().filter(|id| !id.is_empty())?;
        Some((artist.id.clone(), picture))
    });
    pictures.collect()
}

fn sorted(mut artists: Vec<ArtistId3>) -> Vec<Artist> {
    artists.sort_by_cached_key(|artist| {
        let name = artist.sort_name.as_ref().filter(|name| !name.is_empty());
        name.unwrap_or(&artist.name)
            .to_lowercase()
            .trim_start_matches(|character: char| !character.is_alphanumeric())
            .to_owned()
    });
    artists.into_iter().map(Artist::from).collect()
}

async fn all_albums(client: &Client) -> Result<Vec<Album>> {
    let mut albums = Vec::new();
    loop {
        let options = AlbumListOptions::new()
            .size(CONTENTS_PAGE as i32)
            .offset(albums.len() as i32);
        let order = AlbumListType::AlphabeticalByName;
        let found = request(client.get_album_list2(order, &options)).await?;
        let complete = found.len() < CONTENTS_PAGE;
        albums.extend(found.into_iter().map(Album::from));
        if complete {
            return Ok(albums);
        }
    }
}

async fn walk_albums(client: &Client) -> Result<Contents> {
    let mut contents = Contents::default();
    let artists = request(client.get_artists(None)).await?;
    let artists = artists.index.into_iter().flat_map(|index| index.artist);
    let artists: Vec<_> = artists.collect();
    contents.pictures = pictures(&artists);
    contents.artists = sorted(artists);
    contents.albums = all_albums(client).await?;
    for album in &contents.albums {
        let songs = request(client.get_album(&album.id)).await?.song;
        contents
            .songs
            .extend(songs.into_iter().map(Song::from).map(Arc::new));
    }
    Ok(contents)
}

async fn request<T>(call: impl Future<Output = Result<T, Error>>) -> Result<T> {
    timeout(TIMEOUT, call)
        .await
        .map_err(|_| Problem::Unreachable("The server took too long to answer."))?
        .map_err(describe)
}

fn skip_refusal(result: Result<(), Error>) -> Result<(), Error> {
    match result {
        Err(Error::Api(error)) if !is_credentials(error.error_code()) => Ok(()),
        result => result,
    }
}

fn is_credentials(code: Option<SubsonicErrorCode>) -> bool {
    matches!(
        code,
        Some(SubsonicErrorCode::WrongCredentials | SubsonicErrorCode::TokenAuthNotSupported)
    )
}

fn describe(error: Error) -> anyhow::Error {
    match error.api_error_code() {
        Some(SubsonicErrorCode::WrongCredentials) => {
            Problem::Rejected("Wrong username or password.").into()
        }
        Some(SubsonicErrorCode::TokenAuthNotSupported) => {
            Problem::Rejected("This account doesn't support token sign-in, which Naviwave needs.")
                .into()
        }
        _ if matches!(error, Error::Http(_)) => {
            Problem::Unreachable("Couldn't reach the server.").into()
        }
        _ => redact(&error.to_string()),
    }
}

fn redact(message: &str) -> anyhow::Error {
    let mut clean = String::new();
    let mut hidden = false;
    for character in message.chars() {
        if hidden && (character.is_whitespace() || character == ')') {
            hidden = false;
        }
        if !hidden {
            clean.push(character);
        }
        hidden |= character == '?';
    }
    anyhow!(clean)
}
