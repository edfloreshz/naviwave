use anyhow::{Context as _, Result, anyhow};
use opensubsonic::{Auth, Client, Search3Options, StreamOptions};
use tokio::runtime::{Builder, Runtime};

use crate::{player::Source, remote::RemoteFile};

#[derive(Clone, Debug)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track: i32,
    pub duration: u64,
    pub suffix: Option<String>,
}

pub struct Subsonic {
    client: Client,
    http: reqwest::Client,
    runtime: Runtime,
}

impl Subsonic {
    pub fn from_env() -> Result<Self> {
        let var = |name: &str| std::env::var(name).with_context(|| format!("{name} is not set"));
        let auth = Auth::token(var("SUBSONIC_USER")?, var("SUBSONIC_PASSWORD")?);
        Ok(Self {
            client: Client::new(&var("SUBSONIC_URL")?, auth)?.with_client_name("naviui"),
            http: reqwest::Client::new(),
            runtime: Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()?,
        })
    }

    pub fn songs(&self) -> impl Future<Output = Result<Vec<Song>>> + use<> {
        let client = self.client.clone();
        let task = self.runtime.spawn(async move {
            let options = Search3Options::new()
                .artist_count(0)
                .album_count(0)
                .song_count(500);
            let mut songs: Vec<Song> = client
                .search3("", &options)
                .await
                .map_err(redact)?
                .song
                .into_iter()
                .map(|song| Song {
                    id: song.id,
                    title: song.title,
                    artist: song.artist.unwrap_or_default(),
                    album: song.album.unwrap_or_default(),
                    track: song.track.unwrap_or_default(),
                    duration: song.duration.unwrap_or_default().max(0) as u64,
                    suffix: song.suffix,
                })
                .collect();
            songs.sort_by(|a, b| (&a.album, a.track).cmp(&(&b.album, b.track)));
            Ok(songs)
        });
        async move { task.await? }
    }

    pub fn open(&self, track: u64, song: &Song) -> impl Future<Output = Result<Source>> + use<> {
        let url = self
            .client
            .stream_url(&song.id, &StreamOptions::new().format("raw"));
        let http = self.http.clone();
        let extension = song.suffix.clone();
        let task = self.runtime.spawn(async move {
            let file = RemoteFile::open(http, url?).await?;
            Ok(Source {
                track,
                file,
                extension,
            })
        });
        async move { task.await? }
    }
}

fn redact(error: impl std::fmt::Display) -> anyhow::Error {
    let message = error.to_string();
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
