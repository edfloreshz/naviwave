use std::{
    fs::{self, File},
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
};

use anyhow::Result;
use serde::{Serialize, de::DeserializeOwned};
use tokio::sync::oneshot;

pub const LIBRARY: &str = "library";
pub const PLAYS: &str = "plays";
pub const QUEUE: &str = "queue";
pub const PLACE: &str = "place";
pub const SYNC: &str = "sync";
pub const FAVORITES: &str = "favorites";
pub const RATINGS: &str = "ratings";
pub const PLAYLISTS: &str = "playlists";
pub const UNSENT: &str = "unsent";
pub const SMART_PLAYLISTS: &str = "smart-playlists";
pub const DOWNLOADS: &str = "downloads";

const FORMAT: u32 = 2;
const LIBRARY_FORMAT: u32 = 3;
const DOWNLOADS_FORMAT: u32 = 1;
const SMART_PLAYLISTS_FORMAT: u32 = 1;

type Contents = Box<dyn FnOnce() -> Result<Vec<u8>> + Send>;

struct Job {
    path: PathBuf,
    contents: Contents,
    done: oneshot::Sender<Result<()>>,
}

static WRITING: Mutex<()> = Mutex::new(());
static WAITING: Mutex<Vec<Job>> = Mutex::new(Vec::new());
static WRITER: LazyLock<mpsc::Sender<()>> = LazyLock::new(|| {
    let (wake, woken) = mpsc::channel();
    thread::Builder::new()
        .name("writer".into())
        .spawn(move || {
            while woken.recv().is_ok() {
                flush();
            }
        })
        .expect("failed to spawn the writer thread");
    wake
});

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn write_later(
    path: PathBuf,
    contents: impl FnOnce() -> Result<Vec<u8>> + Send + 'static,
) -> impl Future<Output = Result<()>> + Send + 'static {
    let (done, saved) = oneshot::channel();
    let mut waiting = lock(&WAITING);
    waiting.retain(|job| job.path != path);
    waiting.push(Job {
        path,
        contents: Box::new(contents),
        done,
    });
    drop(waiting);
    WRITER.send(()).ok();
    async move { saved.await.unwrap_or(Ok(())) }
}

pub fn flush() {
    let _writing = lock(&WRITING);
    let waiting = std::mem::take(&mut *lock(&WAITING));
    for job in waiting {
        let result = (job.contents)().and_then(|bytes| Ok(replace(&job.path, &bytes)?));
        job.done.send(result).ok();
    }
}

fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let partial = path.with_extension("partial");
    let mut file = File::create(&partial)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(partial, path)
}

pub fn load<T: DeserializeOwned>(folder: &Path, name: &str) -> Option<T> {
    let bytes = fs::read(folder.join(name).with_extension("json")).ok()?;
    let (format, contents): (u32, T) = serde_json::from_slice(&bytes).ok()?;
    (format == format_of(name)).then_some(contents)
}

pub fn save<T: Serialize>(folder: &Path, name: &str, contents: &T) -> Result<()> {
    let bytes = serde_json::to_vec(&(format_of(name), contents))?;
    let _writing = lock(&WRITING);
    fs::create_dir_all(folder)?;
    let partial = folder.join(name).with_extension("partial");
    fs::write(&partial, bytes)?;
    fs::rename(partial, folder.join(name).with_extension("json"))?;
    Ok(())
}

fn format_of(name: &str) -> u32 {
    match name {
        LIBRARY => LIBRARY_FORMAT,
        DOWNLOADS => DOWNLOADS_FORMAT,
        SMART_PLAYLISTS => SMART_PLAYLISTS_FORMAT,
        _ => FORMAT,
    }
}

pub fn remove(folder: &Path) -> io::Result<()> {
    let _writing = lock(&WRITING);
    fs::remove_dir_all(folder)
}
