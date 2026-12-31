use std::{collections::VecDeque, f32::consts::FRAC_PI_2, time::Duration};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Crossfade {
    #[default]
    Off,
    Seconds2,
    Seconds4,
    Seconds6,
    Seconds8,
    Seconds12,
}

impl Crossfade {
    pub const ALL: [Self; 6] = [
        Self::Off,
        Self::Seconds2,
        Self::Seconds4,
        Self::Seconds6,
        Self::Seconds8,
        Self::Seconds12,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Seconds2 => "2 seconds",
            Self::Seconds4 => "4 seconds",
            Self::Seconds6 => "6 seconds",
            Self::Seconds8 => "8 seconds",
            Self::Seconds12 => "12 seconds",
        }
    }

    pub fn length(self) -> Duration {
        Duration::from_secs(match self {
            Self::Off => 0,
            Self::Seconds2 => 2,
            Self::Seconds4 => 4,
            Self::Seconds6 => 6,
            Self::Seconds8 => 8,
            Self::Seconds12 => 12,
        })
    }
}

pub(super) struct Fade {
    tail: VecDeque<f32>,
    length: usize,
}

impl Fade {
    pub fn new(tail: Vec<f32>) -> Option<Self> {
        (!tail.is_empty()).then(|| Self {
            length: tail.len(),
            tail: tail.into(),
        })
    }

    pub fn is_over(&self) -> bool {
        self.tail.is_empty()
    }

    pub fn mix(&mut self, samples: &mut [f32]) {
        for sample in samples {
            let progress = 1. - self.tail.len() as f32 / self.length as f32;
            let Some(tail) = self.tail.pop_front() else {
                return;
            };
            let (rising, falling) = (progress * FRAC_PI_2).sin_cos();
            *sample = *sample * rising + tail * falling;
        }
    }

    pub fn rest(mut self) -> Vec<f32> {
        let mut samples = vec![0.; self.tail.len()];
        self.mix(&mut samples);
        samples
    }
}
