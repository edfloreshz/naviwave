use opensubsonic::StreamOptions;
use serde::{Deserialize, Serialize};

use super::Song;

const LOSSLESS_KBPS: u64 = 900;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Quality {
    #[default]
    Original,
    Lossless,
    High,
    Medium,
    Low,
}

impl Quality {
    pub const STREAMING: [Self; 4] = [Self::Original, Self::High, Self::Medium, Self::Low];
    pub const DOWNLOADS: [Self; 5] = [
        Self::Original,
        Self::Lossless,
        Self::High,
        Self::Medium,
        Self::Low,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Lossless => "Lossless (FLAC)",
            Self::High => "High (256 kbps)",
            Self::Medium => "Medium (160 kbps)",
            Self::Low => "Low (96 kbps)",
        }
    }

    pub(super) fn limit(self) -> Option<i32> {
        match self {
            Self::Original | Self::Lossless => None,
            Self::High => Some(256),
            Self::Medium => Some(160),
            Self::Low => Some(96),
        }
    }

    pub(super) fn options(self, song: &Song) -> StreamOptions {
        let flac = song.suffix.as_deref() == Some("flac");
        match self.limit() {
            Some(limit) => StreamOptions::new().max_bit_rate(limit),
            None if self == Self::Lossless && song.lossless && !flac => {
                StreamOptions::new().format("flac")
            }
            None => StreamOptions::new().format("raw"),
        }
    }

    pub(super) fn estimate(self, song: &Song) -> u64 {
        let kbps = self.limit().map_or(LOSSLESS_KBPS, |limit| limit as u64);
        song.duration.as_secs() * kbps * 1000 / 8
    }
}
