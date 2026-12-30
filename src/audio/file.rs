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
const CHECKS: [u64; 6] = [1, 2, 4, 8, 16, 32];

struct State {
    chunks: Vec<Option<Vec<u8>>>,
    length: Option<u64>,
    wanted: usize,
    failure: Option<String>,
}

impl State {
    fn set_length(&mut self, length: u64) {
        self.length = Some(length);
        self.chunks.resize(chunks_in(length), None);
    }

    fn next_missing(&self) -> Option<usize> {
        if self.length.is_none() {
            return Some(self.chunks.len());
        }
        (self.wanted..self.chunks.len()).find(|index| self.chunks[*index].is_none())
    }
}

struct Shared {
    state: Mutex<State>,
    ready: Condvar,
    wake: Notify,
}

impl Shared {
    fn new(chunks: Vec<Option<Vec<u8>>>, length: Option<u64>) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                chunks,
                length,
                wanted: 0,
                failure: None,
            }),
            ready: Condvar::new(),
            wake: Notify::new(),
        })
    }

    fn length(&self) -> Option<u64> {
        self.state.lock().unwrap().length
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
}

impl Handle {
    pub fn cancel(&self) {
        if let Some(task) = &self.task {
            task.abort();
        }
        self.shared.fail("cancelled".into());
    }

    pub fn length(&self) -> Option<u64> {
        self.shared.length()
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

struct Guard(Handle);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

pub struct AudioFile {
    shared: Arc<Shared>,
    guard: Arc<Guard>,
    position: u64,
    seekable: bool,
}

impl AudioFile {
    pub async fn open(client: Client, url: Url) -> Result<Self> {
        let reply = request(&client, &url, 0).await?;
        let chunks = vec![None; reply.total.map_or(0, chunks_in)];
        let shared = Shared::new(chunks, reply.total);
        let download = Download {
            client,
            url,
            shared: shared.clone(),
        };
        let task = tokio::spawn(download.run(reply)).abort_handle();
        Ok(Self::new(shared, Some(task)))
    }

    pub fn read(path: &Path) -> Result<Self> {
        let bytes = fs::read(path)?;
        let chunks = bytes.chunks(CHUNK).map(|chunk| Some(chunk.to_vec()));
        let shared = Shared::new(chunks.collect(), Some(bytes.len() as u64));
        Ok(Self::new(shared, None))
    }

    fn new(shared: Arc<Shared>, task: Option<AbortHandle>) -> Self {
        let handle = Handle {
            shared: shared.clone(),
            task,
        };
        Self {
            seekable: shared.length().is_some(),
            guard: Arc::new(Guard(handle)),
            shared,
            position: 0,
        }
    }

    pub fn reopen(&self) -> Self {
        Self {
            seekable: self.shared.length().is_some(),
            guard: self.guard.clone(),
            shared: self.shared.clone(),
            position: 0,
        }
    }

    pub fn handle(&self) -> Handle {
        self.guard.0.clone()
    }
}

impl Read for AudioFile {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let index = (self.position / CHUNK as u64) as usize;
        let offset = (self.position % CHUNK as u64) as usize;
        let ended = |state: &State| state.length.is_some_and(|length| self.position >= length);
        let missing = |state: &State| state.chunks.get(index).is_none_or(Option::is_none);

        let mut state = self.shared.state.lock().unwrap();
        if ended(&state) {
            return Ok(0);
        }
        if state.wanted != index {
            state.wanted = index;
            self.shared.wake.notify_one();
        }
        let state = self
            .shared
            .ready
            .wait_while(state, |state| {
                missing(state) && !ended(state) && state.failure.is_none()
            })
            .unwrap();
        if ended(&state) {
            return Ok(0);
        }
        let Some(Some(chunk)) = state.chunks.get(index) else {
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
            SeekFrom::End(offset) => self
                .shared
                .length()
                .ok_or(io::ErrorKind::Unsupported)?
                .checked_add_signed(offset),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
        };
        self.position = target.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}

impl MediaSource for AudioFile {
    fn is_seekable(&self) -> bool {
        self.seekable
    }

    fn byte_len(&self) -> Option<u64> {
        self.shared.length().filter(|_| self.seekable)
    }
}

struct Download {
    client: Client,
    url: Url,
    shared: Arc<Shared>,
}

impl Download {
    async fn run(self, reply: Reply) {
        tokio::join!(self.fetch(reply), self.find_length());
    }

    async fn find_length(&self) {
        for seconds in CHECKS {
            if self.shared.length().is_some() {
                return;
            }
            sleep(Duration::from_secs(seconds)).await;
            if self.shared.length().is_some() {
                return;
            }
            let Ok(reply) = request_range(&self.client, &self.url, "bytes=0-0").await else {
                continue;
            };
            let mut state = self.shared.state.lock().unwrap();
            if let Some(length) = reply.total.filter(|_| state.length.is_none())
                && state.chunks.len() <= chunks_in(length)
            {
                state.set_length(length);
                self.shared.wake.notify_one();
            }
        }
    }

    async fn fetch(&self, reply: Reply) {
        let mut reply = Some(reply);
        let mut attempts = 0;
        loop {
            let next = self.shared.state.lock().unwrap().next_missing();
            let Some(start) = next else {
                self.shared.wake.notified().await;
                continue;
            };
            let current = match reply.take() {
                Some(reply) => Ok(reply),
                None => request(&self.client, &self.url, (start * CHUNK) as u64).await,
            };
            let mut index = start;
            let result = match current {
                Ok(reply) => self.receive(reply, &mut index).await,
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

    async fn receive(&self, reply: Reply, index: &mut usize) -> Result<()> {
        let mut response = reply.response;
        let mut skip = (*index * CHUNK).saturating_sub(reply.start as usize);
        let mut buffer = Vec::with_capacity(CHUNK);
        while self.continues(*index) {
            let bytes = tokio::select! {
                _ = self.shared.wake.notified() => continue,
                bytes = timeout(STALL, response.chunk()) => bytes,
            };
            let bytes = bytes
                .context("connection stalled")?
                .map_err(reqwest::Error::without_url)?;
            let Some(bytes) = bytes else {
                ensure!(skip == 0, "connection closed early");
                return self.finish(buffer, index);
            };
            let skipped = bytes.len().min(skip);
            skip -= skipped;
            let mut bytes = &bytes[skipped..];
            while !bytes.is_empty() {
                let expected = self.chunk_length(*index);
                ensure!(
                    expected > buffer.len(),
                    "server sent more data than expected"
                );
                let count = bytes.len().min(expected - buffer.len());
                buffer.extend_from_slice(&bytes[..count]);
                bytes = &bytes[count..];
                if buffer.len() == expected {
                    let chunk = mem::replace(&mut buffer, Vec::with_capacity(CHUNK));
                    self.keep(chunk, *index);
                    *index += 1;
                }
            }
        }
        Ok(())
    }

    fn keep(&self, chunk: Vec<u8>, index: usize) {
        let mut state = self.shared.state.lock().unwrap();
        match state.chunks.get_mut(index) {
            Some(slot) => *slot = Some(chunk),
            None => state.chunks.push(Some(chunk)),
        }
        self.shared.ready.notify_all();
    }

    fn finish(&self, last: Vec<u8>, index: &mut usize) -> Result<()> {
        let mut state = self.shared.state.lock().unwrap();
        let length = (*index * CHUNK + last.len()) as u64;
        ensure!(
            state.length.is_none() && length > 0,
            "connection closed early"
        );
        if !last.is_empty() {
            state.chunks.push(Some(last));
            *index += 1;
        }
        state.set_length(length);
        self.shared.ready.notify_all();
        Ok(())
    }

    fn continues(&self, index: usize) -> bool {
        let state = self.shared.state.lock().unwrap();
        if state.length.is_none() {
            return true;
        }
        if state.chunks.get(index).is_none_or(Option::is_some) {
            return false;
        }
        let next = state.next_missing();
        next.is_some_and(|next| (index..=index + AHEAD).contains(&next))
    }

    fn chunk_length(&self, index: usize) -> usize {
        let start = (index * CHUNK) as u64;
        self.shared.length().map_or(CHUNK, |length| {
            length.saturating_sub(start).min(CHUNK as u64) as usize
        })
    }
}

fn chunks_in(length: u64) -> usize {
    (length as usize).div_ceil(CHUNK)
}

struct Unfinished<'a>(&'a Path);

impl Drop for Unfinished<'_> {
    fn drop(&mut self) {
        fs::remove_file(self.0).ok();
    }
}

pub async fn download(
    client: Client,
    url: Url,
    path: &Path,
    estimate: u64,
    percent: &AtomicU32,
) -> Result<u64> {
    let Reply {
        mut response,
        total,
        ..
    } = request(&client, &url, 0).await?;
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
        let done = (received * 100).checked_div(total.unwrap_or(estimate));
        percent.store(done.unwrap_or(0).min(99) as u32, Ordering::Relaxed);
    }
    ensure!(
        received > 0 && total.is_none_or(|total| total == received),
        "the file didn't arrive in full"
    );
    mem::forget(unfinished);
    Ok(received)
}

struct Reply {
    response: Response,
    start: u64,
    total: Option<u64>,
}

async fn request(client: &Client, url: &Url, start: u64) -> Result<Reply> {
    let reply = request_range(client, url, &format!("bytes={start}-")).await?;
    let start = if reply.total.is_some() { start } else { 0 };
    Ok(Reply { start, ..reply })
}

async fn request_range(client: &Client, url: &Url, range: &str) -> Result<Reply> {
    let response = client.get(url.clone()).header(RANGE, range).send();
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
    let total = match response.status() {
        StatusCode::PARTIAL_CONTENT => Some(length_of(&response)?),
        _ => None,
    };
    Ok(Reply {
        response,
        start: 0,
        total,
    })
}

fn length_of(response: &Response) -> Result<u64> {
    let range = response.headers().get(CONTENT_RANGE);
    range
        .and_then(|range| range.to_str().ok()?.rsplit('/').next()?.parse().ok())
        .context("server did not report the file size")
}
