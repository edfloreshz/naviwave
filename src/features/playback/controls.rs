use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use reqwest::Url;
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::queue::Entry;

const DRIFT: Duration = Duration::from_secs(1);

pub struct Controls {
    media: MediaControls,
    shown: Option<Shown>,
    #[cfg(target_os = "macos")]
    shuffled: Option<bool>,
}

struct Shown {
    entry: u64,
    cover: Option<PathBuf>,
    playing: bool,
    position: Duration,
    at: Instant,
}

impl Shown {
    fn expected(&self) -> Duration {
        if self.playing {
            self.position + self.at.elapsed()
        } else {
            self.position
        }
    }
}

impl Controls {
    pub fn new() -> Option<(Self, UnboundedReceiver<MediaControlEvent>)> {
        if cfg!(windows) {
            return None;
        }
        let mut media = MediaControls::new(PlatformConfig {
            display_name: "Naviwave",
            dbus_name: "naviwave",
            hwnd: None,
        })
        .ok()?;
        let (sender, receiver) = unbounded_channel();
        media
            .attach(move |event| {
                sender.send(event).ok();
            })
            .ok()?;
        let controls = Self {
            media,
            shown: None,
            #[cfg(target_os = "macos")]
            shuffled: None,
        };
        Some((controls, receiver))
    }

    pub fn needs_cover(&self, entry: u64) -> bool {
        self.shown
            .as_ref()
            .is_none_or(|shown| shown.entry != entry || shown.cover.is_none())
    }

    pub fn clear(&mut self) {
        if self.shown.take().is_some() {
            self.media.set_metadata(MediaMetadata::default()).ok();
            self.media.set_playback(MediaPlayback::Stopped).ok();
        }
    }

    pub fn show(
        &mut self,
        entry: &Entry,
        cover: Option<PathBuf>,
        playing: bool,
        position: Duration,
    ) {
        let shown = self.shown.as_ref().filter(|shown| shown.entry == entry.id);
        let cover = cover.or_else(|| shown?.cover.clone());
        let described = shown.is_some_and(|shown| shown.cover == cover);
        if described
            && shown.is_some_and(|shown| {
                shown.playing == playing && shown.expected().abs_diff(position) < DRIFT
            })
        {
            return;
        }

        if !described {
            let url = cover
                .as_ref()
                .and_then(|cover| Url::from_file_path(cover).ok());
            self.media
                .set_metadata(MediaMetadata {
                    title: Some(&entry.song.title),
                    album: Some(&entry.song.album),
                    artist: Some(&entry.song.artist),
                    cover_url: url.as_ref().map(Url::as_str),
                    duration: Some(entry.song.duration),
                })
                .ok();
        }
        let progress = Some(MediaPosition(position));
        self.media
            .set_playback(if playing {
                MediaPlayback::Playing { progress }
            } else {
                MediaPlayback::Paused { progress }
            })
            .ok();
        self.shown = Some(Shown {
            entry: entry.id,
            cover,
            playing,
            position,
            at: Instant::now(),
        });
    }

    #[cfg(target_os = "macos")]
    pub fn show_shuffle(&mut self, shuffled: bool) {
        if self.shuffled != Some(shuffled) {
            self.media.set_shuffle(Some(shuffled)).ok();
            self.shuffled = Some(shuffled);
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub fn show_shuffle(&mut self, _: bool) {}
}

impl Drop for Controls {
    fn drop(&mut self) {
        self.media.set_metadata(MediaMetadata::default()).ok();
        self.media.set_playback(MediaPlayback::Stopped).ok();
    }
}
