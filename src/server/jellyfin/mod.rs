mod library;
mod playlists;
mod wire;

use std::{path::Path, sync::Arc, sync::atomic::AtomicU32, time::Duration};

use anyhow::{Context as _, Result, anyhow};
use reqwest::{Method, StatusCode, Url, header::AUTHORIZATION, header::CONTENT_TYPE};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::sync::Mutex;

use super::{HTTP, Pending, Problem, Quality, Song, TIMEOUT, lost_connection, spawn};
use crate::{
    audio::{self, AudioFile, Source},
    config::{Account, device_id},
};

const PLAYABLE: &str = "mp3,flac,m4a|aac,m4a|alac,mp4|aac,mp4|alac,aac,ogg,webm|opus,wav";

#[derive(Clone)]
pub struct Jellyfin {
    inner: Arc<Inner>,
}

struct Inner {
    url: Url,
    username: String,
    password: String,
    device: String,
    session: Mutex<Option<Arc<Session>>>,
}

struct Session {
    token: String,
    user: String,
}

#[derive(Debug)]
struct Refused(StatusCode);

impl std::fmt::Display for Refused {
    fn fmt(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self.0 {
            StatusCode::FORBIDDEN => formatter.write_str("your account isn't allowed to do that"),
            status => write!(formatter, "the server answered with {status}"),
        }
    }
}

impl std::error::Error for Refused {}

fn is_missing(error: &anyhow::Error) -> bool {
    matches!(error.downcast_ref(), Some(Refused(StatusCode::NOT_FOUND)))
}

type Query<'a> = [(&'a str, &'a str)];

impl Jellyfin {
    pub fn new(account: &Account, password: &str) -> Result<Self> {
        let url = Url::parse(&account.url).context("that server address isn't valid")?;
        Ok(Self {
            inner: Arc::new(Inner {
                url,
                username: account.username.clone(),
                password: password.to_owned(),
                device: device_id(),
                session: Mutex::new(None),
            }),
        })
    }

    pub async fn sign_in(&self) -> Result<()> {
        self.session().await.map(drop)
    }

    pub fn download(
        &self,
        song: &Song,
        quality: Quality,
        file: &Path,
        percent: Arc<AtomicU32>,
    ) -> Pending<u64> {
        let server = self.clone();
        let song = song.clone();
        let file = file.to_owned();
        let estimate = quality.estimate(&song);
        spawn(async move {
            let url = server.stream_url(&song, quality).await?;
            audio::download(HTTP.clone(), url, &file, estimate, &percent)
                .await
                .map_err(lost_connection)
        })
    }

    pub fn open(&self, track: u64, song: &Song, quality: Quality) -> Pending<Source> {
        let server = self.clone();
        let song = song.clone();
        spawn(async move {
            let url = server.stream_url(&song, quality).await?;
            let file = AudioFile::open(HTTP.clone(), url)
                .await
                .map_err(lost_connection)?;
            Ok(Source {
                track,
                start: Duration::ZERO,
                blend: Duration::ZERO,
                loudness: song.loudness,
                file,
            })
        })
    }

    async fn stream_url(&self, song: &Song, quality: Quality) -> Result<Url> {
        let session = self.session().await?;
        let id = song.id.as_str();
        let flac = song.suffix.as_deref() == Some("flac");
        let play = format!("{:032x}", fastrand::u128(..));
        let mut query = vec![
            ("deviceId", self.inner.device.as_str()),
            ("playSessionId", &play),
            ("ApiKey", &session.token),
        ];
        let rate = quality.limit().map(|limit| (limit * 1000).to_string());
        let path = if let Some(rate) = &rate {
            query.extend([
                ("userId", session.user.as_str()),
                ("container", PLAYABLE),
                ("maxStreamingBitrate", rate),
                ("audioBitRate", rate),
                ("transcodingContainer", "mp3"),
                ("transcodingProtocol", "http"),
                ("audioCodec", "mp3"),
            ]);
            format!("Audio/{id}/universal")
        } else if quality == Quality::Lossless && song.lossless && !flac {
            query.extend([("audioCodec", "flac"), ("mediaSourceId", id)]);
            format!("Audio/{id}/stream.flac")
        } else {
            query.push(("static", "true"));
            format!("Audio/{id}/stream")
        };
        Ok(self.url(&path, &query))
    }

    fn url(&self, path: &str, query: &Query) -> Url {
        let mut url = self.inner.url.clone();
        let base = url.path().trim_end_matches('/');
        let path = format!("{base}/{path}");
        url.set_path(&path);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        url
    }

    fn identity(&self) -> String {
        let system = if cfg!(target_os = "macos") {
            "macOS"
        } else if cfg!(target_os = "windows") {
            "Windows"
        } else {
            "Linux"
        };
        format!(
            "MediaBrowser Client=\"Naviwave\", Device=\"{system}\", DeviceId=\"{}\", Version=\"{}\"",
            self.inner.device,
            env!("CARGO_PKG_VERSION"),
        )
    }

    async fn session(&self) -> Result<Arc<Session>> {
        let mut session = self.inner.session.lock().await;
        if let Some(session) = session.as_ref() {
            return Ok(session.clone());
        }
        let body = json!({ "Username": self.inner.username, "Pw": self.inner.password });
        let url = self.url("Users/AuthenticateByName", &[]);
        let reply = send(Method::POST, url, self.identity(), Some(&body))
            .await
            .map_err(|error| match error.downcast_ref() {
                Some(Refused(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)) => {
                    Problem::Rejected("Wrong username or password.").into()
                }
                _ => error,
            })?;
        let reply: Value = serde_json::from_slice(&reply).unwrap_or_default();
        let text = |value: &Value| value.as_str().map(ToOwned::to_owned);
        let found = Arc::new(Session {
            token: text(&reply["AccessToken"]).context("the server didn't sign you in")?,
            user: text(&reply["User"]["Id"]).context("the server didn't sign you in")?,
        });
        *session = Some(found.clone());
        Ok(found)
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        query: &Query<'_>,
        body: Option<&Value>,
    ) -> Result<Vec<u8>> {
        let mut renewed = false;
        loop {
            let session = self.session().await?;
            let identity = format!("{}, Token=\"{}\"", self.identity(), session.token);
            let url = self.url(path, query);
            match send(method.clone(), url, identity, body).await {
                Err(error)
                    if matches!(
                        error.downcast_ref(),
                        Some(Refused(StatusCode::UNAUTHORIZED))
                    ) =>
                {
                    if renewed {
                        return Err(anyhow!("the server didn't accept your sign-in"));
                    }
                    renewed = true;
                    let mut current = self.inner.session.lock().await;
                    if current.as_ref().is_some_and(|it| it.token == session.token) {
                        *current = None;
                    }
                }
                result => return result,
            }
        }
    }

    async fn get<T: DeserializeOwned>(&self, path: &str, query: &Query<'_>) -> Result<T> {
        let reply = self.call(Method::GET, path, query, None).await?;
        serde_json::from_slice(&reply).context("the server sent an unexpected answer")
    }
}

async fn send(method: Method, url: Url, identity: String, body: Option<&Value>) -> Result<Vec<u8>> {
    let mut request = HTTP
        .request(method, url)
        .header(AUTHORIZATION, identity)
        .timeout(TIMEOUT);
    if let Some(body) = body {
        request = request
            .header(CONTENT_TYPE, "application/json")
            .body(body.to_string());
    }
    let unreachable = |error: reqwest::Error| {
        Problem::Unreachable(if error.is_timeout() {
            "The server took too long to answer."
        } else {
            "Couldn't reach the server."
        })
    };
    let response = request.send().await.map_err(unreachable)?;
    let status = response.status();
    if matches!(status.as_u16(), 429 | 502..=504) {
        return Err(Problem::Unreachable("Couldn't reach the server.").into());
    }
    if !status.is_success() {
        return Err(Refused(status).into());
    }
    Ok(response.bytes().await.map_err(unreachable)?.to_vec())
}
