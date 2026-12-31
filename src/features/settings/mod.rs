mod panes;
mod style;
mod window;

use gpui_kit::{
    component::{Theme, ThemeMode},
    *,
};
use serde::{Deserialize, Serialize};

use super::library::Section;
use crate::{
    accent,
    audio::{Crossfade, Equalizer, Levelling, OutputDevice},
    server::Quality,
};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Limit {
    Megabytes250,
    Megabytes500,
    Gigabytes1,
    Gigabytes2,
    Gigabytes5,
    Gigabytes10,
    Gigabytes25,
    Gigabytes50,
    Unlimited,
}

impl Limit {
    const COVERS: [Self; 6] = [
        Self::Megabytes250,
        Self::Megabytes500,
        Self::Gigabytes1,
        Self::Gigabytes2,
        Self::Gigabytes5,
        Self::Unlimited,
    ];

    const DOWNLOADS: [Self; 6] = [
        Self::Gigabytes1,
        Self::Gigabytes5,
        Self::Gigabytes10,
        Self::Gigabytes25,
        Self::Gigabytes50,
        Self::Unlimited,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Megabytes250 => "250 MB",
            Self::Megabytes500 => "500 MB",
            Self::Gigabytes1 => "1 GB",
            Self::Gigabytes2 => "2 GB",
            Self::Gigabytes5 => "5 GB",
            Self::Gigabytes10 => "10 GB",
            Self::Gigabytes25 => "25 GB",
            Self::Gigabytes50 => "50 GB",
            Self::Unlimited => "No limit",
        }
    }

    pub fn bytes(self) -> Option<u64> {
        let megabytes = match self {
            Self::Megabytes250 => 250,
            Self::Megabytes500 => 500,
            Self::Gigabytes1 => 1_000,
            Self::Gigabytes2 => 2_000,
            Self::Gigabytes5 => 5_000,
            Self::Gigabytes10 => 10_000,
            Self::Gigabytes25 => 25_000,
            Self::Gigabytes50 => 50_000,
            Self::Unlimited => return None,
        };
        Some(megabytes * 1_000_000)
    }
}

pub use window::{SettingsEvent, SettingsView, SettingsWindow};

const HIGHLIGHT: f32 = 0.12;
const HOVER: f32 = 0.06;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Layout {
    #[default]
    #[serde(alias = "Classic")]
    Default,
    Compact,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub appearance: Appearance,
    pub layout: Layout,
    pub adaptive_accent: bool,
    pub start_page: Section,
    pub report_plays: bool,
    pub autoplay: bool,
    pub sync_queue: bool,
    pub levelling: Levelling,
    pub crossfade: Crossfade,
    pub equalizer: Equalizer,
    pub output: Option<OutputDevice>,
    pub streaming_quality: Quality,
    pub download_quality: Quality,
    pub cover_limit: Limit,
    pub download_limit: Limit,
    pub check_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            layout: Layout::default(),
            adaptive_accent: false,
            start_page: Section::default(),
            report_plays: true,
            autoplay: false,
            sync_queue: true,
            levelling: Levelling::default(),
            crossfade: Crossfade::default(),
            equalizer: Equalizer::default(),
            output: None,
            streaming_quality: Quality::default(),
            download_quality: Quality::default(),
            cover_limit: Limit::Megabytes500,
            download_limit: Limit::Unlimited,
            check_updates: true,
        }
    }
}

impl Layout {
    const ALL: [Self; 2] = [Self::Default, Self::Compact];

    fn name(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Compact => "Compact",
        }
    }
}

impl Appearance {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    fn name(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    pub fn apply(self, window: &mut Window, cx: &mut App) {
        cx.set_window_appearance(match self {
            Self::System => None,
            Self::Light => Some(WindowAppearance::Light),
            Self::Dark => Some(WindowAppearance::Dark),
        });
        match self {
            Self::System => Theme::sync_system_appearance(Some(window), cx),
            Self::Light => Theme::change(ThemeMode::Light, Some(window), cx),
            Self::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
        }
        Theme::update(cx, |theme| {
            theme.colors.sidebar_accent = theme.colors.foreground.opacity(HIGHLIGHT);
            theme.colors.list_hover = theme.colors.foreground.opacity(HOVER);
        });
        accent::apply(cx);
    }
}
