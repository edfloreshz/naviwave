use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Levelling {
    #[default]
    Off,
    Song,
    Album,
}

impl Levelling {
    pub const ALL: [Self; 3] = [Self::Off, Self::Song, Self::Album];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Song => "By song",
            Self::Album => "By album",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Loudness {
    pub song: Option<Level>,
    pub album: Option<Level>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Level {
    decibels: f32,
    peak: f32,
}

impl Level {
    pub fn new(decibels: Option<f64>, peak: Option<f64>) -> Option<Self> {
        Some(Self {
            decibels: decibels? as f32,
            peak: peak.filter(|peak| *peak > 0.).unwrap_or(1.) as f32,
        })
    }

    fn gain(self) -> f32 {
        10f32.powf(self.decibels / 20.).min(1. / self.peak)
    }
}

impl Loudness {
    pub(super) fn gain(self, levelling: Levelling) -> f32 {
        let level = match levelling {
            Levelling::Off => None,
            Levelling::Song => self.song.or(self.album),
            Levelling::Album => self.album.or(self.song),
        };
        level.map_or(1., Level::gain)
    }
}
