mod models;
mod server;

use std::{
    sync::{Arc, LazyLock},
    time::Duration,
};

use anyhow::{Context as _, Result, anyhow};
use opensubsonic::{
    AlbumListOptions, AlbumListType, Auth, Client, Error, Search3Options, StreamOptions,
    SubsonicErrorCode,
};
use tokio::{
    runtime::{Builder, Runtime},
    sync::Semaphore,
    task::JoinSet,
    time::timeout,
};

use crate::{
    audio::{RemoteFile, Source},
    config::Account,
};

pub use models::{Album, AlbumOrder, AlbumSource, Artist, Contents, Song};
pub use server::{Server, find_server};

pub const ALBUM_PAGE: usize = 200;
const CONTENTS_PAGE: usize = 500;
const COVER_SIZE: i32 = 400;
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
}

impl Subsonic {
    pub fn connect(
        account: &Account,
        password: &str,
    ) -> impl Future<Output = Result<Self>> + use<> {
        let auth = Auth::token(&account.username, password);
        let client = Client::new(&account.url, auth);
        spawn(async move {
            let client = client
                .map_err(describe)?
                .with_http_client(HTTP.clone())
                .with_client_name("naviui");
            request(client.ping()).await?;
            Ok(Self { client })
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
            Ok(Some(contents))
        })
    }

    pub fn cover(&self, id: &str) -> impl Future<Output = Result<Vec<u8>>> + use<> {
        let client = self.client.clone();
        let id = id.to_owned();
        spawn(async move {
            let _permit = COVER_REQUESTS.acquire().await?;
            let bytes = request(client.get_cover_art(&id, Some(COVER_SIZE))).await?;
            Ok(bytes.to_vec())
        })
    }

    pub fn open(&self, track: u64, song: &Song) -> impl Future<Output = Result<Source>> + use<> {
        let url = self
            .client
            .stream_url(&song.id, &StreamOptions::new().format("raw"));
        let extension = song.suffix.clone();
        spawn(async move {
            let file = RemoteFile::open(HTTP.clone(), url.map_err(describe)?).await?;
            Ok(Source {
                track,
                file,
                extension,
            })
        })
    }
}

async fn list_everything(client: &Client) -> Result<Contents> {
    let mut contents = Contents::default();
    let count = CONTENTS_PAGE as i32;
    for page in 0.. {
        let offset = page * count;
        let options = Search3Options::new()
            .artist_count(count)
            .artist_offset(offset)
            .album_count(count)
            .album_offset(offset)
            .song_count(count)
            .song_offset(offset);
        let found = request(client.search3("", &options)).await?;
        let complete = [found.artist.len(), found.album.len(), found.song.len()]
            .iter()
            .all(|found| *found < CONTENTS_PAGE);
        contents
            .artists
            .extend(found.artist.into_iter().map(Artist::from));
        contents
            .albums
            .extend(found.album.into_iter().map(Album::from));
        contents
            .songs
            .extend(found.song.into_iter().map(Song::from).map(Arc::new));
        if complete {
            break;
        }
    }
    Ok(contents)
}

async fn walk_albums(client: &Client) -> Result<Contents> {
    let mut contents = Contents::default();
    let artists = request(client.get_artists(None)).await?;
    contents.artists = artists
        .index
        .into_iter()
        .flat_map(|index| index.artist)
        .map(Artist::from)
        .collect();
    loop {
        let options = AlbumListOptions::new()
            .size(ALBUM_PAGE as i32)
            .offset(contents.albums.len() as i32);
        let order = AlbumListType::AlphabeticalByName;
        let albums = request(client.get_album_list2(order, &options)).await?;
        let complete = albums.len() < ALBUM_PAGE;
        contents.albums.extend(albums.into_iter().map(Album::from));
        if complete {
            break;
        }
    }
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
        .map_err(|_| anyhow!("The server took too long to answer."))?
        .map_err(describe)
}

fn describe(error: Error) -> anyhow::Error {
    match error.api_error_code() {
        Some(SubsonicErrorCode::WrongCredentials) => anyhow!("Wrong username or password."),
        Some(SubsonicErrorCode::TokenAuthNotSupported) => {
            anyhow!("This account doesn't support token sign-in, which naviui needs.")
        }
        _ if matches!(error, Error::Http(_)) => anyhow!("Couldn't reach the server."),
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
