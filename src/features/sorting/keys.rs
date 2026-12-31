use std::cmp::Ordering;

use super::SortBy;
use crate::{
    features::catalog::normalize,
    server::{Album, Song},
};

const DAY: usize = "2026-01-31".len();

#[derive(Default)]
pub struct Key {
    missing: bool,
    text: String,
    number: i64,
    place: Option<Place>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    album: String,
    album_id: Option<String>,
    disc: i32,
    track: Option<i32>,
}

impl Key {
    pub fn song(by: SortBy, song: &Song) -> Self {
        let key = match by {
            SortBy::Title => Self::text(normalize(&song.title)),
            SortBy::Artist => Self::text(name(&song.artist)),
            SortBy::Album => Self::text(normalize(&song.album)),
            SortBy::Time => Self::number(Some(song.duration.as_secs() as i64)),
            SortBy::Year => Self::number(song.year.map(i64::from)),
            SortBy::Added => Self::text(song.added.chars().take(DAY).collect()),
            SortBy::Plays => Self::number(Some(song.plays)),
            SortBy::Rating => Self::number(rated(song.rating)),
            SortBy::Albums | SortBy::Original => Self::default(),
        };
        let grouped = matches!(
            by,
            SortBy::Artist | SortBy::Album | SortBy::Year | SortBy::Added
        );
        Self {
            place: grouped.then(|| Place {
                album: normalize(&song.album),
                album_id: song.album_id.clone(),
                disc: song.disc,
                track: song.track,
            }),
            ..key
        }
    }

    pub fn album(by: SortBy, album: &Album) -> Self {
        match by {
            SortBy::Title | SortBy::Album => Self::text(name(&album.name)),
            SortBy::Artist => Self::text(name(&album.artist)),
            SortBy::Year => Self::number(album.year.map(i64::from)),
            SortBy::Added => Self::text(album.added.clone()),
            SortBy::Plays => Self::number(Some(album.plays)),
            SortBy::Rating => Self::number(rated(album.rating)),
            SortBy::Time | SortBy::Albums | SortBy::Original => Self::default(),
        }
    }

    pub fn compare(&self, other: &Self, descending: bool) -> Ordering {
        let order = (&self.text, self.number).cmp(&(&other.text, other.number));
        self.missing
            .cmp(&other.missing)
            .then(if descending { order.reverse() } else { order })
            .then_with(|| self.place.cmp(&other.place))
    }

    fn text(text: String) -> Self {
        Self {
            missing: text.is_empty(),
            text,
            ..Self::default()
        }
    }

    fn number(number: Option<i64>) -> Self {
        Self {
            missing: number.is_none(),
            number: number.unwrap_or_default(),
            ..Self::default()
        }
    }
}

fn rated(rating: u8) -> Option<i64> {
    (rating > 0).then_some(rating.into())
}

fn name(text: &str) -> String {
    let text = normalize(text);
    text.strip_prefix("the ").unwrap_or(&text).to_owned()
}
