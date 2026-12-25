use std::{
    sync::{Arc, LazyLock},
    time::Duration,
};

use anyhow::{Context as _, Result, anyhow, bail};
use opensubsonic::data::{AlbumId3, Child};
use opensubsonic::{
    AlbumListOptions, AlbumListType, Auth, Client, Error, Search3Options, StreamOptions,
    SubsonicErrorCode,
};
use reqwest::Url;
use serde_json::Value;
use tokio::{
    runtime::{Builder, Runtime},
    sync::Semaphore,
    time::timeout,
};

use crate::{config::Account, player::Source, remote::RemoteFile};

pub const ALBUM_PAGE: usize = 200;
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

#[derive(Clone, Debug)]
pub struct Server {
    pub url: String,
    pub name: String,
}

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

#[derive(Clone)]
pub struct Subsonic {
    client: Client,
}

impl Server {
    pub fn from_url(url: &str) -> Self {
        Self {
            url: url.into(),
            name: "Your server".into(),
        }
    }

    pub fn host(&self) -> String {
        self.url
            .split_once("://")
            .map_or(self.url.as_str(), |(_, host)| host)
            .into()
    }

    pub fn is_insecure(&self) -> bool {
        let Ok(url) = Url::parse(&self.url) else {
            return false;
        };
        let host = url.host_str().unwrap_or_default();
        url.scheme() == "http" && !matches!(host, "localhost" | "127.0.0.1" | "[::1]")
    }
}

pub fn find_server(address: &str) -> impl Future<Output = Result<Server>> + use<> {
    let address = address.trim().to_owned();
    spawn(async move {
        if address.is_empty() {
            bail!("Enter your server's address.");
        }
        if address.contains("://") {
            return probe(&address).await;
        }
        match probe(&format!("https://{address}")).await {
            Ok(server) => Ok(server),
            Err(error) => probe(&format!("http://{address}")).await.or(Err(error)),
        }
    })
}

async fn probe(address: &str) -> Result<Server> {
    let invalid = "That doesn't look like a valid address.";
    let mut url = Url::parse(address).context(invalid)?;
    if !matches!(url.scheme(), "http" | "https") || !url.has_host() {
        bail!(invalid);
    }
    let path = url.path().trim_end_matches('/');
    let path = path.strip_suffix("/app").unwrap_or(path);
    let path = format!("{path}/rest/ping");
    url.set_path(&path);
    url.set_query(Some("v=1.16.1&c=naviui&f=json"));
    url.set_fragment(None);
    url.set_username("").ok();
    url.set_password(None).ok();

    let host = url.host_str().unwrap_or_default().to_owned();
    let unreachable = format!("Couldn't reach {host}. Check the address and your connection.");
    let response = HTTP
        .get(url)
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(|_| anyhow!(unreachable.clone()))?;
    let mut url = response.url().clone();
    let body = response.bytes().await.map_err(|_| anyhow!(unreachable))?;
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let missing = || anyhow!("There's no Navidrome or Subsonic server at {host}.");
    let info = body.get("subsonic-response").ok_or_else(missing)?;
    let path = url
        .path()
        .strip_suffix("/rest/ping")
        .ok_or_else(missing)?
        .to_owned();
    url.set_path(&path);
    url.set_query(None);

    let mut name = info["type"].as_str().unwrap_or("Subsonic").to_owned();
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    Ok(Server {
        url: url.as_str().trim_end_matches('/').into(),
        name,
    })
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

    pub fn search(&self, query: &str) -> impl Future<Output = Result<SearchResults>> + use<> {
        let client = self.client.clone();
        let query = query.to_owned();
        spawn(async move {
            let options = Search3Options::new()
                .artist_count(8)
                .album_count(16)
                .song_count(50);
            let results = request(client.search3(&query, &options)).await?;
            Ok(SearchResults {
                artists: results
                    .artist
                    .into_iter()
                    .map(|artist| Artist {
                        id: artist.id,
                        name: artist.name,
                    })
                    .collect(),
                albums: results.album.into_iter().map(Album::from).collect(),
                songs: results
                    .song
                    .into_iter()
                    .map(Song::from)
                    .map(Arc::new)
                    .collect(),
            })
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

fn spawn<T: Send + 'static>(
    future: impl Future<Output = Result<T>> + Send + 'static,
) -> impl Future<Output = Result<T>> {
    let task = RUNTIME.spawn(future);
    async move { task.await? }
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
