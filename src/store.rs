use std::{
    fs, io,
    path::Path,
    sync::{Mutex, PoisonError},
};

use anyhow::Result;
use serde::{Serialize, de::DeserializeOwned};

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

static WRITING: Mutex<()> = Mutex::new(());

pub fn load<T: DeserializeOwned>(folder: &Path, name: &str) -> Option<T> {
    let bytes = fs::read(folder.join(name).with_extension("json")).ok()?;
    let (format, contents): (u32, T) = serde_json::from_slice(&bytes).ok()?;
    (format == format_of(name)).then_some(contents)
}

pub fn save<T: Serialize>(folder: &Path, name: &str, contents: &T) -> Result<()> {
    let bytes = serde_json::to_vec(&(format_of(name), contents))?;
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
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
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    fs::remove_dir_all(folder)
}
