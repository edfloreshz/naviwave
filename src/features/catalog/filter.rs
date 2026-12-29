use gpui_kit::{component::ActiveTheme as _, *};

use super::normalize;
use crate::{
    subsonic::{Album, Artist, Song},
    ui::message,
};

#[derive(Clone, Default)]
pub struct Filter {
    text: String,
    words: Vec<String>,
}

impl Filter {
    pub fn new(text: &str) -> Self {
        let text = text.trim();
        Self {
            words: normalize(text)
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
            text: text.to_owned(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    pub fn artist(&self, artist: &Artist) -> bool {
        self.matches(&[&artist.name])
    }

    pub fn name(&self, name: &str) -> bool {
        self.matches(&[name])
    }

    pub fn starts(&self, text: &str) -> bool {
        let text = normalize(text);
        let mut words = self.words.iter();
        words.all(|word| text.split(' ').any(|it| it.starts_with(word.as_str())))
    }

    pub fn album(&self, album: &Album) -> bool {
        self.matches(&[&album.name, &album.artist])
    }

    pub fn song(&self, song: &Song) -> bool {
        self.matches(&[&song.title, &song.artist, &song.album])
    }

    pub fn normalized(&self, text: &str) -> bool {
        self.words.iter().all(|word| text.contains(word.as_str()))
    }

    pub fn no_match(&self, cx: &App) -> Div {
        message(format!("Nothing here matches “{}”.", self.text))
            .text_color(cx.theme().muted_foreground)
    }

    fn matches(&self, details: &[&str]) -> bool {
        self.is_empty() || {
            let details: Vec<_> = details.iter().map(|text| normalize(text)).collect();
            self.normalized(&details.join(" "))
        }
    }
}
