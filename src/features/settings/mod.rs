mod panes;
mod style;
mod window;

use gpui_kit::{
    component::{Theme, ThemeMode},
    *,
};
use serde::{Deserialize, Serialize};

use super::library::Section;
use crate::{accent, audio::Levelling, subsonic::Quality};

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

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub appearance: Appearance,
    pub layout: Layout,
    pub start_page: Section,
    pub report_plays: bool,
    pub levelling: Levelling,
    pub streaming_quality: Quality,
    pub download_quality: Quality,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            layout: Layout::default(),
            start_page: Section::default(),
            report_plays: true,
            levelling: Levelling::default(),
            streaming_quality: Quality::default(),
            download_quality: Quality::default(),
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
