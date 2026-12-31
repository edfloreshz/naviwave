use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use anyhow::Result;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    server::{Artist, ArtistInfo, Song},
    store,
};

const FOLDER: &str = "artists";
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);

pub trait Details: Serialize + DeserializeOwned {
    const NAME: &str;

    fn is_empty(&self) -> bool;
}

impl Details for ArtistInfo {
    const NAME: &str = "info";

    fn is_empty(&self) -> bool {
        self.biography.is_none() && self.similar.is_empty()
    }
}

impl Details for Vec<Arc<Song>> {
    const NAME: &str = "songs";

    fn is_empty(&self) -> bool {
        Vec::is_empty(self)
    }
}

#[derive(Serialize, Deserialize)]
pub struct Saved<T> {
    time: SystemTime,
    pub details: T,
}

impl<T: Details> Saved<T> {
    pub fn load(folder: &Path, artist: &Artist) -> Option<Self> {
        store::load(&folder.join(FOLDER), &name::<T>(artist))
    }

    pub fn is_fresh(&self) -> bool {
        let limit = if self.details.is_empty() { DAY } else { WEEK };
        self.time.elapsed().is_ok_and(|age| age < limit)
    }
}

pub fn save<T: Details>(folder: &Path, artist: &Artist, details: T) -> Result<()> {
    let time = SystemTime::now();
    let saved = Saved { time, details };
    store::save(&folder.join(FOLDER), &name::<T>(artist), &saved)
}

pub fn forget(folder: PathBuf) {
    store::remove(&folder.join(FOLDER)).ok();
}

fn name<T: Details>(artist: &Artist) -> String {
    let id: String = artist
        .id
        .bytes()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{id}-{}", T::NAME)
}
