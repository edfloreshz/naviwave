use std::{
    f64::consts::PI,
    sync::atomic::{AtomicU32, Ordering},
};

use serde::{Deserialize, Serialize};

pub const BANDS: usize = 10;
pub const BOOST_LIMIT: f32 = 12.;

const FREQUENCIES: [f64; BANDS] = [
    32., 64., 125., 250., 500., 1_000., 2_000., 4_000., 8_000., 16_000.,
];
const WIDTH: f64 = 1.41;
const HIGHEST: f64 = 0.45;
const STEP: f32 = 1.;
const PROBES: usize = 96;
const SILENCE: f64 = 1e-15;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Preset {
    #[default]
    Off,
    Custom,
    BassBoost,
    LessBass,
    TrebleBoost,
    Vocals,
    Loudness,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Equalizer {
    pub preset: Preset,
    pub custom: [f32; BANDS],
}

impl Preset {
    pub const ALL: [Self; 7] = [
        Self::Off,
        Self::BassBoost,
        Self::LessBass,
        Self::TrebleBoost,
        Self::Vocals,
        Self::Loudness,
        Self::Custom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Custom => "Custom",
            Self::BassBoost => "More bass",
            Self::LessBass => "Less bass",
            Self::TrebleBoost => "More treble",
            Self::Vocals => "Clearer voices",
            Self::Loudness => "Quiet listening",
        }
    }
}

impl Equalizer {
    pub fn labels() -> [&'static str; BANDS] {
        [
            "32", "64", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
        ]
    }

    pub fn bands(&self) -> [f32; BANDS] {
        match self.preset {
            Preset::Off => [0.; BANDS],
            Preset::Custom => self
                .custom
                .map(|band| band.clamp(-BOOST_LIMIT, BOOST_LIMIT)),
            Preset::BassBoost => [6., 5., 4., 2., 0., 0., 0., 0., 0., 0.],
            Preset::LessBass => [-6., -5., -4., -2., 0., 0., 0., 0., 0., 0.],
            Preset::TrebleBoost => [0., 0., 0., 0., 0., 0., 2., 4., 5., 6.],
            Preset::Vocals => [-3., -3., -2., 0., 2., 4., 4., 2., 0., -1.],
            Preset::Loudness => [6., 4., 1., 0., -1., -1., 0., 1., 4., 5.],
        }
    }

    pub fn set_band(&mut self, index: usize, value: f32) {
        self.custom = self.bands();
        self.custom[index] = value;
        self.preset = Preset::Custom;
    }

    pub(super) fn headroom(&self, rate: u32) -> f32 {
        let bands = self.bands();
        let filters: Vec<_> = (0..BANDS)
            .map(|index| Biquad::new(index, bands[index], rate))
            .collect();
        let (lowest, highest) = (20f64, HIGHEST * rate as f64);
        let loudest = (0..=PROBES)
            .map(|probe| lowest * (highest / lowest).powf(probe as f64 / PROBES as f64))
            .map(|frequency| {
                let filters = filters.iter();
                filters.map(|it| it.response(frequency, rate)).product()
            })
            .fold(1f64, f64::max);
        (1. / loudest) as f32
    }
}

#[derive(Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
}

impl Biquad {
    const FLAT: Self = Self {
        b: [1., 0., 0.],
        a: [0., 0.],
    };

    fn new(index: usize, decibels: f32, rate: u32) -> Self {
        let frequency = FREQUENCIES[index] / rate as f64;
        if decibels == 0. || frequency > HIGHEST {
            return Self::FLAT;
        }
        let gain = 10f64.powf(decibels as f64 / 40.);
        let (sin, cos) = (2. * PI * frequency).sin_cos();
        let alpha = sin / (2. * WIDTH);
        let scale = 1. + alpha / gain;
        Self {
            b: [1. + alpha * gain, -2. * cos, 1. - alpha * gain].map(|it| it / scale),
            a: [-2. * cos, 1. - alpha / gain].map(|it| it / scale),
        }
    }

    fn response(&self, frequency: f64, rate: u32) -> f64 {
        let angle = 2. * PI * frequency / rate as f64;
        let size = |terms: [f64; 3]| {
            let [zero, one, two] = terms;
            let real = zero + one * angle.cos() + two * (2. * angle).cos();
            let imaginary = one * angle.sin() + two * (2. * angle).sin();
            real.hypot(imaginary)
        };
        size(self.b) / size([1., self.a[0], self.a[1]])
    }
}

pub(super) struct Filters {
    rate: u32,
    bands: [f32; BANDS],
    filters: [Biquad; BANDS],
    memory: [[[f64; 2]; 2]; BANDS],
}

impl Filters {
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            bands: [0.; BANDS],
            filters: [Biquad::FLAT; BANDS],
            memory: Default::default(),
        }
    }

    pub fn follow(&mut self, targets: &[AtomicU32; BANDS]) {
        for (index, target) in targets.iter().enumerate() {
            let target = f32::from_bits(target.load(Ordering::Acquire));
            let band = &mut self.bands[index];
            if *band != target {
                *band += (target - *band).clamp(-STEP, STEP);
                self.filters[index] = Biquad::new(index, *band, self.rate);
            }
            let memory = &mut self.memory[index];
            if *band == 0. {
                *memory = Default::default();
            }
            for value in memory.iter_mut().flatten() {
                if value.abs() < SILENCE {
                    *value = 0.;
                }
            }
        }
    }

    pub fn apply(&mut self, frame: [f32; 2]) -> [f32; 2] {
        let mut frame = frame.map(f64::from);
        for index in 0..BANDS {
            if self.bands[index] == 0. {
                continue;
            }
            let Biquad { b, a } = self.filters[index];
            for (sample, memory) in frame.iter_mut().zip(&mut self.memory[index]) {
                let output = b[0] * *sample + memory[0];
                memory[0] = b[1] * *sample - a[0] * output + memory[1];
                memory[1] = b[2] * *sample - a[1] * output;
                *sample = output;
            }
        }
        frame.map(|sample| sample as f32)
    }
}
