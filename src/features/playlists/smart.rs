use std::{
    collections::HashSet,
    hash::{DefaultHasher, Hash as _, Hasher as _},
    sync::Arc,
};

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{
    features::{
        catalog::{Catalog, Filter, normalize},
        favorites::Favorites,
        sorting::{Order, SortBy},
    },
    server::{Playlist, Song},
    ui::count,
};

const DATE_LENGTH: usize = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Added {
    #[default]
    Anytime,
    Week,
    Month,
    ThreeMonths,
    Year,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Plays {
    #[default]
    Any,
    Never,
    AtLeast(i64),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Stars {
    #[default]
    Any,
    AtLeast(u8),
    Unrated,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Pick {
    #[default]
    Newest,
    MostPlayed,
    LeastPlayed,
    Title,
    Artist,
    Random,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub added: Added,
    pub plays: Plays,
    pub stars: Stars,
    pub genre: Option<String>,
    pub decade: Option<i32>,
    pub favorites: bool,
    pub pick: Pick,
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmartPlaylist {
    pub id: String,
    pub name: String,
    pub rules: Rules,
}

impl Added {
    pub const ALL: [Self; 5] = [
        Self::Anytime,
        Self::Week,
        Self::Month,
        Self::ThreeMonths,
        Self::Year,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Anytime => "Any time",
            Self::Week => "In the last week",
            Self::Month => "In the last month",
            Self::ThreeMonths => "In the last 3 months",
            Self::Year => "In the last year",
        }
    }

    fn since(self) -> Option<String> {
        let days = match self {
            Self::Anytime => return None,
            Self::Week => 7,
            Self::Month => 30,
            Self::ThreeMonths => 91,
            Self::Year => 365,
        };
        let since = Timestamp::now() - SignedDuration::from_hours(24 * days);
        Some(since.to_string()[..DATE_LENGTH].to_owned())
    }
}

impl Plays {
    pub const ALL: [Self; 6] = [
        Self::Any,
        Self::Never,
        Self::AtLeast(1),
        Self::AtLeast(5),
        Self::AtLeast(10),
        Self::AtLeast(25),
    ];

    pub fn name(self) -> String {
        match self {
            Self::Any => "Any number of times".to_owned(),
            Self::Never => "Never".to_owned(),
            Self::AtLeast(1) => "At least once".to_owned(),
            Self::AtLeast(plays) => format!("At least {plays} times"),
        }
    }

    fn matches(self, plays: i64) -> bool {
        match self {
            Self::Any => true,
            Self::Never => plays == 0,
            Self::AtLeast(least) => plays >= least,
        }
    }
}

impl Stars {
    pub const ALL: [Self; 7] = [
        Self::Any,
        Self::AtLeast(5),
        Self::AtLeast(4),
        Self::AtLeast(3),
        Self::AtLeast(2),
        Self::AtLeast(1),
        Self::Unrated,
    ];

    pub fn name(self) -> String {
        match self {
            Self::Any => "Any rating".to_owned(),
            Self::AtLeast(5) => "5 stars".to_owned(),
            Self::AtLeast(stars) => format!("At least {}", count(stars.into(), "star")),
            Self::Unrated => "Not rated".to_owned(),
        }
    }

    fn matches(self, rating: u8) -> bool {
        match self {
            Self::Any => true,
            Self::AtLeast(least) => rating >= least,
            Self::Unrated => rating == 0,
        }
    }
}

impl Pick {
    pub const ALL: [Self; 6] = [
        Self::Newest,
        Self::MostPlayed,
        Self::LeastPlayed,
        Self::Title,
        Self::Artist,
        Self::Random,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Newest => "Newest first",
            Self::MostPlayed => "Most played first",
            Self::LeastPlayed => "Least played first",
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::Random => "Random, new every day",
        }
    }

    fn sort(self, mut songs: Vec<Arc<Song>>) -> Vec<Arc<Song>> {
        let order = match self {
            Self::Newest => Order::by(SortBy::Added),
            Self::MostPlayed => Order::by(SortBy::Plays),
            Self::LeastPlayed => Order {
                by: SortBy::Plays,
                descending: false,
            },
            Self::Title => Order::by(SortBy::Title),
            Self::Artist => Order::by(SortBy::Artist),
            Self::Random => {
                let day = Timestamp::now().as_second() / (24 * 60 * 60);
                songs.sort_by_cached_key(|song| {
                    let mut hasher = DefaultHasher::new();
                    (day, &song.id).hash(&mut hasher);
                    hasher.finish()
                });
                return songs;
            }
        };
        order.sort_songs(songs, |song| song)
    }
}

impl Rules {
    pub const LIMITS: [Option<usize>; 5] = [None, Some(25), Some(50), Some(100), Some(250)];

    pub fn songs(&self, catalog: &Catalog, favorites: &Favorites) -> Option<Vec<Arc<Song>>> {
        let mut songs = catalog.songs(&Filter::default())?;
        let since = self.added.since();
        let genre = self.genre.as_deref().map(normalize);
        let starred = self.favorites.then(|| {
            let starred = favorites.starred().map(|starred| starred.songs.as_slice());
            let starred = starred.unwrap_or_default().iter();
            starred.map(|song| song.id.as_str()).collect::<HashSet<_>>()
        });
        songs.retain(|song| {
            let added = song.added.get(..DATE_LENGTH);
            since
                .as_deref()
                .is_none_or(|since| added.is_some_and(|added| added >= since))
                && self.plays.matches(song.plays)
                && self.stars.matches(song.rating)
                && genre
                    .as_ref()
                    .is_none_or(|genre| song.genres.iter().any(|it| normalize(it) == *genre))
                && self
                    .decade
                    .is_none_or(|decade| song.year.is_some_and(|year| decade_of(year) == decade))
                && starred
                    .as_ref()
                    .is_none_or(|starred| starred.contains(song.id.as_str()))
        });
        let mut songs = self.pick.sort(songs);
        songs.truncate(self.limit.unwrap_or(usize::MAX));
        Some(songs)
    }

    pub fn describe(&self) -> String {
        let plays = match self.plays {
            Plays::Any => None,
            Plays::Never => Some("never played".to_owned()),
            Plays::AtLeast(1) => Some("played".to_owned()),
            Plays::AtLeast(plays) => Some(format!("played {plays}+ times")),
        };
        let added = (self.added != Added::Anytime)
            .then(|| format!("added {}", self.added.name().to_lowercase()));
        let stars = match self.stars {
            Stars::Any => None,
            Stars::AtLeast(5) => Some("5 stars".to_owned()),
            Stars::AtLeast(stars) => Some(format!("{stars}+ stars")),
            Stars::Unrated => Some("not rated".to_owned()),
        };
        let parts = [
            self.genre.clone(),
            self.decade.map(|decade| format!("{decade}s")),
            self.favorites.then(|| "favorites".to_owned()),
            stars,
            plays,
            added,
        ];
        let text = parts.into_iter().flatten().collect::<Vec<_>>().join(", ");
        let mut letters = text.chars();
        match letters.next() {
            Some(first) => first.to_uppercase().chain(letters).collect(),
            None if self.pick == Pick::Random => "Random songs".to_owned(),
            None => "All songs".to_owned(),
        }
    }
}

impl SmartPlaylist {
    pub fn new(name: String, rules: Rules) -> Self {
        let id = format!("{}{:032x}", Playlist::SMART, fastrand::u128(..));
        Self { id, name, rules }
    }

    pub fn fill(&self, catalog: &Catalog, favorites: &Favorites) -> Playlist {
        let songs = self.rules.songs(catalog, favorites);
        Playlist {
            id: self.id.clone(),
            name: self.name.clone(),
            editable: false,
            count: songs.as_ref().map_or(0, Vec::len),
            changed: None,
            songs,
        }
    }
}

pub fn decade_of(year: i32) -> i32 {
    year.div_euclid(10) * 10
}
