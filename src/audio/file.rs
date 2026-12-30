use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write as _},
    mem,
    path::Path,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use anyhow::{Context as _, Result, bail, ensure};
use reqwest::{
    Client, Response, StatusCode, Url,
    header::{CONTENT_RANGE, CONTENT_TYPE, RANGE},
};
use symphonia::core::io::MediaSource;
use tokio::{
    sync::Notify,
    task::AbortHandle,
    time::{sleep, timeout},
};

const CHUNK: usize = 64 * 1024;
const AHEAD: usize = 4;
const STALL: Duration = Duration::from_secs(10);
const ATTEMPTS: u32 = 5;

struct State {
    chunks: Vec<Option<Vec<u8>>>,
    wanted: usize,
    failure: Option<String>,
}

struct Shared {
    state: Mutex<State>,
    ready: Condvar,
    wake: Notify,
}

impl Shared {
    fn new(chunks: Vec<Option<Vec<u8>>>) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                chunks,
                wanted: 0,
                failure: None,
            }),
            ready: Condvar::new(),
            wake: Notify::new(),
        })
    }

    fn fail(&self, message: String) {
        self.state.lock().unwrap().failure.get_or_insert(message);
        self.ready.notify_all();
    }
}

#[derive(Clone)]
pub struct Handle {
    shared: Arc<Shared>,
    task: Option<AbortHandle>,
    length: u64,
}

impl Handle {
    pub fn cancel(&self) {
        if let Some(task) = &self.task {
            task.abort();
        }
        self.shared.fail("cancelled".into());
    }

    pub fn length(&self) -> u64 {
        self.length
    }

    pub fn missing_before(&self, position: u64) -> u64 {
        let state = self.shared.state.lock().unwrap();
        let end = position.div_ceil(CHUNK as u64) as usize;
        let missing = state
            .chunks
            .iter()
            .take(end)
            .filter(|chunk| chunk.is_none());
        (missing.count() * CHUNK) as u64
    }

    pub fn peek(&self, position: u64, buffer: &mut [u8]) -> bool {
        let state = self.shared.state.lock().unwrap();
        let mut position = position as usize;
        let mut filled = 0;
        while filled < buffer.len() {
            let Some(Some(chunk)) = state.chunks.get(position / CHUNK) else {
                return false;
            };
            let bytes = &chunk[(position % CHUNK).min(chunk.len())..];
            let count = bytes.len().min(buffer.len() - filled);
            if count == 0 {
                return false;
            }
            buffer[filled..][..count].copy_from_slice(&bytes[..count]);
            filled += count;
            position += count;
        }
        true
    }
}

pub struct AudioFile {
    shared: Arc<Shared>,
    handle: Handle,
    position: u64,
    length: u64,
}

impl AudioFile {
    pub async fn open(client: Client, url: Url) -> Result<Self> {
        let response = request(&client, &url, 0).await?;
        let length = length_of(&response)?;
        let shared = Shared::new(vec![None; (length as usize).div_ceil(CHUNK)]);
        let download = Download {
            client,
            url,
            length,
            shared: shared.clone(),
        };
        let task = tokio::spawn(download.run(response)).abort_handle();
        Ok(Self::new(shared, Some(task), length))
    }

    pub fn read(path: &Path) -> Result<Self> {
        let bytes = fs::read(path)?;
        let chunks = bytes.chunks(CHUNK).map(|chunk| Some(chunk.to_vec()));
        let shared = Shared::new(chunks.collect());
        Ok(Self::new(shared, None, bytes.len() as u64))
    }

    fn new(shared: Arc<Shared>, task: Option<AbortHandle>, length: u64) -> Self {
        Self {
            handle: Handle {
                shared: shared.clone(),
                task,
                length,
            },
            shared,
            position: 0,
            length,
        }
    }

    pub fn handle(&self) -> Handle {
        self.handle.clone()
    }
}

impl Drop for AudioFile {
    fn drop(&mut self) {
        self.handle.cancel();
    }
}

impl Read for AudioFile {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.position >= self.length || buffer.is_empty() {
            return Ok(0);
        }
        let index = (self.position / CHUNK as u64) as usize;
        let offset = (self.position % CHUNK as u64) as usize;

        let mut state = self.shared.state.lock().unwrap();
        if state.wanted != index {
            state.wanted = index;
            self.shared.wake.notify_one();
        }
        let state = self
            .shared
            .ready
            .wait_while(state, |state| {
                state.chunks[index].is_none() && state.failure.is_none()
            })
            .unwrap();
        let Some(chunk) = &state.chunks[index] else {
            return Err(io::Error::other(state.failure.clone().unwrap_or_default()));
        };
        let count = buffer.len().min(chunk.len() - offset);
        buffer[..count].copy_from_slice(&chunk[offset..][..count]);
        self.position += count as u64;
        Ok(count)
    }
}

impl Seek for AudioFile {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        let target = match position {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::End(offset) => self.length.checked_add_signed(offset),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
        };
        self.position = target.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}

impl MediaSource for AudioFile {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.length)
    }
}

struct Download {
    client: Client,
    url: Url,
    length: u64,
    shared: Arc<Shared>,
}

impl Download {
    async fn run(self, response: Response) {
        let mut response = Some(response);
        let mut attempts = 0;
        loop {
            let Some(start) = self.next_missing() else {
                self.shared.wake.notified().await;
                continue;
            };
            let current = match response.take() {
                Some(response) => Ok(response),
                None => request(&self.client, &self.url, (start * CHUNK) as u64).await,
            };
            let mut index = start;
            let result = match current {
                Ok(response) => self.receive(response, &mut index).await,
                Err(error) => Err(error),
            };
            if index > start {
                attempts = 0;
            }
            if let Err(error) = result {
                attempts += 1;
                if attempts >= ATTEMPTS {
                    self.shared.fail(format!("{error:#}"));
                    return;
                }
                sleep(Duration::from_millis(250) * attempts).await;
            }
        }
    }

    async fn receive(&self, mut response: Response, index: &mut usize) -> Result<()> {
        let mut buffer = Vec::with_capacity(CHUNK);
        while self.continues(*index) {
            let bytes = tokio::select! {
                _ = self.shared.wake.notified() => continue,
                bytes = timeout(STALL, response.chunk()) => bytes,
            };
            let bytes = bytes
                .context("connection stalled")?
                .map_err(reqwest::Error::without_url)?
                .context("connection closed early")?;
            let mut bytes = &bytes[..];
            while !bytes.is_empty() {
                let expected = self.chunk_length(*index);
                ensure!(expected > 0, "server sent more data than expected");
                let count = bytes.len().min(expected - buffer.len());
                buffer.extend_from_slice(&bytes[..count]);
                bytes = &bytes[count..];
                if buffer.len() == expected {
                    let chunk = std::mem::replace(&mut buffer, Vec::with_capacity(CHUNK));
                    self.shared.state.lock().unwrap().chunks[*index] = Some(chunk);
                    self.shared.ready.notify_all();
                    *index += 1;
                }
            }
        }
        Ok(())
    }

    fn next_missing(&self) -> Option<usize> {
        let state = self.shared.state.lock().unwrap();
        (state.wanted..state.chunks.len()).find(|index| state.chunks[*index].is_none())
    }

    fn continues(&self, index: usize) -> bool {
        let state = self.shared.state.lock().unwrap();
        if state.chunks.get(index).is_none_or(Option::is_some) {
            return false;
        }
        let next = (state.wanted..state.chunks.len()).find(|index| state.chunks[*index].is_none());
        next.is_some_and(|next| (index..=index + AHEAD).contains(&next))
    }

    fn chunk_length(&self, index: usize) -> usize {
        let start = (index * CHUNK) as u64;
        self.length.saturating_sub(start).min(CHUNK as u64) as usize
    }
}

struct Unfinished<'a>(&'a Path);

impl Drop for Unfinished<'_> {
    fn drop(&mut self) {
        fs::remove_file(self.0).ok();
    }
}

pub async fn download(client: Client, url: Url, path: &Path, percent: &AtomicU32) -> Result<u64> {
    let mut response = request(&client, &url, 0).await?;
    let length = length_of(&response)?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let unfinished = Unfinished(path);
    let mut file = File::create(path)?;
    let mut received = 0;
    while let Some(bytes) = timeout(STALL, response.chunk())
        .await
        .context("connection stalled")?
        .map_err(reqwest::Error::without_url)?
    {
        file.write_all(&bytes)?;
        received += bytes.len() as u64;
        let done = (received * 100).checked_div(length).unwrap_or(0).min(100);
        percent.store(done as u32, Ordering::Relaxed);
    }
    ensure!(received == length, "the file didn't arrive in full");
    mem::forget(unfinished);
    Ok(length)
}

fn length_of(response: &Response) -> Result<u64> {
    let range = response.headers().get(CONTENT_RANGE);
    range
        .and_then(|range| range.to_str().ok()?.rsplit('/').next()?.parse().ok())
        .context("server did not report the file size")
}

async fn request(client: &Client, url: &Url, start: u64) -> Result<Response> {
    let response = client
        .get(url.clone())
        .header(RANGE, format!("bytes={start}-"))
        .send();
    let response = timeout(STALL, response)
        .await
        .context("server did not respond")?
        .and_then(Response::error_for_status)
        .map_err(reqwest::Error::without_url)?;
    let kind = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|kind| kind.to_str().ok())
        .unwrap_or_default();
    if kind.contains("json") || kind.contains("xml") {
        bail!("server refused to stream this track");
    }
    ensure!(
        response.status() == StatusCode::PARTIAL_CONTENT,
        "server does not support partial downloads"
    );
    Ok(response)
}
