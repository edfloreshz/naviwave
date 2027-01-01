mod discover;
mod jellyfin;
mod models;
mod problem;
mod quality;
mod release;
mod subsonic;

use std::{
    collections::HashMap,
    path::Path,
    pin::Pin,
    sync::{Arc, LazyLock, atomic::AtomicU32},
    time::Duration,
};

use anyhow::{Context as _, Result};
use tokio::{
    runtime::{Builder, Runtime},
    sync::Semaphore,
    task::JoinSet,
    time::error::Elapsed,
};

use crate::{
    audio::Source,
    config::{Account, Kind},
};

use jellyfin::Jellyfin;
use subsonic::Subsonic;

pub use discover::{Server, find_server, host_of};
pub use models::{
    Album, AlbumOrder, AlbumPlays, AlbumSource, Artist, ArtistInfo, Contents, Favorite, Lyrics,
    Period, PlayQueue, Playlist, PlaylistChange, Rated, Song, SongFile, Starred, decade_of,
    relocate,
};
pub use problem::{Problem, Tries};
pub use quality::Quality;
pub use release::{latest_version, numbers};

pub const ALBUM_PAGE: usize = 200;
pub const CONTENTS_VERSION: u32 = 5;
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

pub type Pending<T> = Pin<Box<dyn Future<Output = Result<T>> + Send>>;

#[derive(Clone)]
pub enum Backend {
    Subsonic(Box<Subsonic>),
    Jellyfin(Jellyfin),
}

macro_rules! forward {
    ($($name:ident($($argument:ident: $kind:ty),*) -> $output:ty;)*) => {
        impl Backend {
            $(
                pub fn $name(&self, $($argument: $kind),*) -> Pending<$output> {
                    match self {
                        Self::Subsonic(server) => server.$name($($argument),*),
                        Self::Jellyfin(server) => server.$name($($argument),*),
                    }
                }
            )*
        }
    };
}

forward! {
    albums(source: &AlbumSource, offset: usize) -> Vec<Album>;
    songs(album: &str) -> Vec<Arc<Song>>;
    similar(song: &str, count: usize) -> Vec<Arc<Song>>;
    artist_albums(artist: &Artist) -> Vec<Album>;
    artist_info(artist: &Artist) -> ArtistInfo;
    top_songs(artist: &Artist, count: usize) -> Vec<Arc<Song>>;
    song_file(song: &Song) -> SongFile;
    contents(known: Option<i64>) -> Option<Contents>;
    new_plays(known: HashMap<String, i64>) -> Vec<AlbumPlays>;
    cover(id: &str, size: i32) -> Vec<u8>;
    lyrics(song: &Song) -> Option<Lyrics>;
    now_playing(song: &str) -> ();
    report_play(song: &str, time: i64) -> ();
    starred() -> Starred;
    set_rating(id: &str, rating: u8) -> ();
    set_starred(item: &Favorite, starred: bool) -> ();
    download(song: &Song, quality: Quality, file: &Path, percent: Arc<AtomicU32>) -> u64;
    open(track: u64, song: &Song, quality: Quality) -> Source;
    play_queue() -> Option<PlayQueue>;
    save_play_queue(songs: &[Arc<Song>], position: Duration) -> ();
    playlists() -> Vec<Playlist>;
    playlist(id: &str) -> Playlist;
    create_playlist(name: &str, songs: &[Arc<Song>]) -> Playlist;
    change_playlist(id: &str, known: Option<&[Arc<Song>]>, change: &PlaylistChange) -> Option<Playlist>;
}

impl Backend {
    pub fn new(account: &Account, password: &str) -> Result<Self> {
        Ok(match account.kind {
            Kind::Subsonic => Self::Subsonic(Box::new(Subsonic::new(account, password)?)),
            Kind::Jellyfin => Self::Jellyfin(Jellyfin::new(account, password)?),
        })
    }

    pub fn syncs_queue(&self) -> bool {
        matches!(self, Self::Subsonic(_))
    }

    pub fn rates(&self) -> bool {
        matches!(self, Self::Subsonic(_))
    }

    pub fn connect(account: &Account, password: &str) -> Pending<Self> {
        let backend = Self::new(account, password);
        spawn(async move {
            let backend = backend?;
            match &backend {
                Self::Subsonic(server) => server.ping().await?,
                Self::Jellyfin(server) => server.sign_in().await?,
            }
            Ok(backend)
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

fn spawn<T: Send + 'static>(
    future: impl Future<Output = Result<T>> + Send + 'static,
) -> Pending<T> {
    let mut tasks = JoinSet::new();
    tasks.spawn_on(future, RUNTIME.handle());
    Box::pin(async move {
        let result = tasks.join_next().await;
        result.context("the request was cancelled")??
    })
}
