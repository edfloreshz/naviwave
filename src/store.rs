use std::{
    fs::{self, File},
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
};

use anyhow::{Result, anyhow};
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

type Work = Box<dyn FnOnce(&Path) -> Result<()> + Send>;

struct Job {
    path: PathBuf,
    work: Work,
    done: Vec<oneshot::Sender<Result<()>>>,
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

pub fn run_later(
    path: PathBuf,
    work: impl FnOnce(&Path) -> Result<()> + Send + 'static,
) -> impl Future<Output = Result<()>> + Send + 'static {
    let (done, finished) = oneshot::channel();
    let mut waiting = lock(&WAITING);
    let older = waiting.iter().position(|job| job.path == path);
    let mut waiters = older.map_or_else(Vec::new, |older| waiting.remove(older).done);
    waiters.push(done);
    waiting.push(Job {
        path,
        work: Box::new(work),
        done: waiters,
    });
    drop(waiting);
    WRITER.send(()).ok();
    async move { finished.await.unwrap_or(Ok(())) }
}

pub fn save_later<T: Serialize + Send + 'static>(
    folder: &Path,
    name: &str,
    contents: T,
) -> impl Future<Output = Result<()>> + Send + use<T> {
    let format = format_of(name);
    run_later(file_of(folder, name), move |path| {
        replace(path, &serde_json::to_vec(&(format, contents))?, false)?;
        Ok(())
    })
}

pub fn remove_later(path: PathBuf) -> impl Future<Output = Result<()>> + Send + 'static {
    run_later(path, |path| match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    })
}

pub fn settled() -> impl Future<Output = Result<()>> + Send + 'static {
    run_later(PathBuf::new(), |_| Ok(()))
}

pub fn flush() {
    let _writing = lock(&WRITING);
    let waiting = std::mem::take(&mut *lock(&WAITING));
    for mut job in waiting {
        let result = (job.work)(&job.path);
        let newest = job.done.pop();
        for older in job.done {
            let result = result
                .as_ref()
                .map(|_| ())
                .map_err(|error| anyhow!("{error:#}"));
            older.send(result).ok();
        }
        if let Some(newest) = newest {
            newest.send(result).ok();
        }
    }
}

pub fn replace(path: &Path, bytes: &[u8], durable: bool) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let partial = path.with_extension("partial");
    let mut file = File::create(&partial)?;
    file.write_all(bytes)?;
    if durable {
        file.sync_all()?;
    }
    drop(file);
    fs::rename(partial, path)
}

fn file_of(folder: &Path, name: &str) -> PathBuf {
    folder.join(name).with_extension("json")
}

pub fn load<T: DeserializeOwned>(folder: &Path, name: &str) -> Option<T> {
    let bytes = fs::read(file_of(folder, name)).ok()?;
    let (format, contents): (u32, T) = serde_json::from_slice(&bytes).ok()?;
    (format == format_of(name)).then_some(contents)
}

pub fn save<T: Serialize>(folder: &Path, name: &str, contents: &T) -> Result<()> {
    let bytes = serde_json::to_vec(&(format_of(name), contents))?;
    let path = file_of(folder, name);
    let _writing = lock(&WRITING);
    lock(&WAITING).retain(|job| job.path != path);
    replace(&path, &bytes, false)?;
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
    lock(&WAITING).retain(|job| !job.path.starts_with(folder));
    fs::remove_dir_all(folder)
}
