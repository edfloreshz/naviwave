mod models;
mod playlists;
mod problem;
mod quality;
mod server;

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, LazyLock, atomic::AtomicU32},
    time::Duration,
};

use anyhow::{Context as _, Result, anyhow};
use opensubsonic::{
    AlbumListOptions, AlbumListType, Auth, Client, Error, Search3Options, SubsonicErrorCode,
    data::ArtistId3,
};
use tokio::{
    runtime::{Builder, Runtime},
    sync::Semaphore,
    task::JoinSet,
    time::{error::Elapsed, timeout},
};

use crate::{
    audio::{self, AudioFile, Source},
    config::Account,
};

pub use models::{
    Album, AlbumOrder, AlbumPlays, AlbumSource, Artist, Contents, Favourite, Lyrics, Playlist,
    PlaylistChange, Song, Starred, relocate,
};
pub use problem::Problem;
pub use quality::Quality;
pub use server::{Server, find_server};

pub const ALBUM_PAGE: usize = 200;
pub const CONTENTS_VERSION: u32 = 3;
const CONTENTS_PAGE: usize = 500;
const PLAYS_PAGE: usize = 100;
pub const COVER_SIZE: i32 = 400;
pub const LARGE_COVER_SIZE: i32 = 1400;
const TIMEOUT: Duration = Duration::from_secs(15);

static COVER_REQUESTS: Semaphore = Semaphore::const_new(6);

static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("failed to start the network runtime")
});

static HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .build()
        .expect("failed to start the network client")
});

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

    pub fn connect(
        account: &Account,
        password: &str,
    ) -> impl Future<Output = Result<Self>> + use<> {
        let subsonic = Self::new(account, password);
        spawn(async move {
            let subsonic = subsonic?;
            request(subsonic.client.ping()).await?;
            Ok(subsonic)
        })
    }

    pub fn albums(
        &self,
        source: &AlbumSource,
        offset: usize,
    ) -> impl Future<Output = Result<Vec<Album>>> + use<> {
        let client = self.client.clone();
        let source = source.clone();
        spawn(async move {
            let albums = match source {
                AlbumSource::Artist(artist) => request(client.get_artist(&artist.id)).await?.album,
                AlbumSource::Library(order) => {
                    let options = AlbumListOptions::new()
                        .size(ALBUM_PAGE as i32)
                        .offset(offset as i32);
                    let order = match order {
                        AlbumOrder::Name => AlbumListType::AlphabeticalByName,
                        AlbumOrder::Added => AlbumListType::Newest,
                        AlbumOrder::Played => AlbumListType::Recent,
                        AlbumOrder::MostPlayed => AlbumListType::Frequent,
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
            };
            Ok(albums.into_iter().map(Album::from).collect())
        })
    }

    pub fn songs(&self, album: &str) -> impl Future<Output = Result<Vec<Arc<Song>>>> + use<> {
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

    pub fn contents(
        &self,
        known: Option<i64>,
    ) -> impl Future<Output = Result<Option<Contents>>> + use<> {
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

    pub fn new_plays(
        &self,
        known: HashMap<String, i64>,
    ) -> impl Future<Output = Result<Vec<AlbumPlays>>> + use<> {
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

    pub fn cover(&self, id: &str, size: i32) -> impl Future<Output = Result<Vec<u8>>> + use<> {
        let client = self.client.clone();
        let id = id.to_owned();
        spawn(async move {
            let _permit = COVER_REQUESTS.acquire().await?;
            let bytes = request(client.get_cover_art(&id, Some(size))).await?;
            Ok(bytes.to_vec())
        })
    }

    pub fn lyrics(&self, song: &Song) -> impl Future<Output = Result<Option<Lyrics>>> + use<> {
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

    pub fn now_playing(&self, song: &str) -> impl Future<Output = Result<()>> + use<> {
        let client = self.client.clone();
        let song = song.to_owned();
        spawn(async move { request(client.scrobble(&song, None, Some(false))).await })
    }

    pub fn report_play(&self, song: &str, time: i64) -> impl Future<Output = Result<()>> + use<> {
        let client = self.client.clone();
        let song = song.to_owned();
        spawn(async move {
            let report =
                async { skip_refusal(client.scrobble(&song, Some(time), Some(true)).await) };
            request(report).await
        })
    }

    pub fn starred(&self) -> impl Future<Output = Result<Starred>> + use<> {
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

    pub fn set_starred(
        &self,
        item: &Favourite,
        starred: bool,
    ) -> impl Future<Output = Result<()>> + use<> {
        let client = self.client.clone();
        let item = item.clone();
        spawn(async move {
            let (song, album, artist);
            let (songs, albums, artists): (&[&str], &[&str], &[&str]) = match &item {
                Favourite::Song(item) => {
                    song = [item.id.as_str()];
                    (&song, &[], &[])
                }
                Favourite::Album(item) => {
                    album = [item.id.as_str()];
                    (&[], &album, &[])
                }
                Favourite::Artist(item) => {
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
    ) -> impl Future<Output = Result<u64>> + use<> {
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

    pub fn open(
        &self,
        track: u64,
        song: &Song,
        quality: Quality,
    ) -> impl Future<Output = Result<Source>> + use<> {
        let loudness = song.loudness;
        let url = self.client.stream_url(&song.id, &quality.options(song));
        spawn(async move {
            let file = AudioFile::open(HTTP.clone(), url.map_err(describe)?)
                .await
                .map_err(lost_connection)?;
            Ok(Source {
                track,
                start: Duration::ZERO,
                loudness,
                file,
            })
        })
    }
}

fn lost_connection(error: anyhow::Error) -> anyhow::Error {
    let lost = match error.downcast_ref::<reqwest::Error>() {
        Some(error) => error
            .status()
            .is_none_or(|status| matches!(status.as_u16(), 429 | 502..=504)),
        None => error.is::<Elapsed>(),
    };
    if lost {
        Problem::Unreachable("Couldn't reach the server.").into()
    } else {
        error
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
    contents.artists = sorted(artists);
    contents.albums = all_albums(client).await?;
    Ok(contents)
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
    contents.artists = sorted(
        artists
            .index
            .into_iter()
            .flat_map(|index| index.artist)
            .collect(),
    );
    contents.albums = all_albums(client).await?;
    for album in &contents.albums {
        let songs = request(client.get_album(&album.id)).await?.song;
        contents
            .songs
            .extend(songs.into_iter().map(Song::from).map(Arc::new));
    }
    Ok(contents)
}

fn spawn<T: Send + 'static>(
    future: impl Future<Output = Result<T>> + Send + 'static,
) -> impl Future<Output = Result<T>> {
    let mut tasks = JoinSet::new();
    tasks.spawn_on(future, RUNTIME.handle());
    async move {
        let result = tasks.join_next().await;
        result.context("the request was cancelled")??
    }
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
