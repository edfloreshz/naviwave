use std::{path::Path, time::Duration};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::queue::{Queue, Repeat};
use crate::store;

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub entry: u64,
    pub position: Duration,
}

pub fn load(folder: &Path) -> Option<(Queue, Repeat, Duration)> {
    let (queue, repeat): (Queue, Repeat) = store::load(folder, store::QUEUE)?;
    let current = queue.current().map(|entry| entry.id);
    let position = store::load::<Option<Place>>(folder, store::PLACE)
        .flatten()
        .filter(|place| Some(place.entry) == current)
        .map_or(Duration::ZERO, |place| place.position);
    Some((queue, repeat, position))
}

pub fn save(folder: &Path, queue: Option<(Queue, Repeat)>, place: Option<Place>) -> Result<()> {
    if let Some(queue) = queue {
        store::save(folder, store::QUEUE, &queue)?;
    }
    store::save(folder, store::PLACE, &place)
}
