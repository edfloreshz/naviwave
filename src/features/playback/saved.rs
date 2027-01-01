use std::{path::Path, time::Duration};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::queue::{Queue, Repeat};
use crate::store;

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub entry: u64,
    pub position: Duration,
    #[serde(default)]
    pub heard: Duration,
}

pub fn load(folder: &Path) -> Option<(Queue, Repeat, Duration, Duration)> {
    let (mut queue, repeat): (Queue, Repeat) = store::load(folder, store::QUEUE)?;
    let (position, heard) = store::load::<Option<Place>>(folder, store::PLACE)
        .flatten()
        .filter(|place| queue.get(place.entry).is_some())
        .map(|place| {
            queue.select(place.entry);
            (place.position, place.heard)
        })
        .unwrap_or_default();
    Some((queue, repeat, position, heard))
}

pub fn save(
    folder: &Path,
    queue: Option<(Queue, Repeat)>,
    place: Option<Place>,
) -> impl Future<Output = Result<()>> + Send + use<> {
    let queue = queue.map(|queue| store::save_later(folder, store::QUEUE, queue));
    let place = store::save_later(folder, store::PLACE, place);
    async move {
        if let Some(queue) = queue {
            queue.await?;
        }
        place.await
    }
}
