use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui_kit::Window;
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
    pub fn new(window: &Window) -> Option<(Self, UnboundedReceiver<MediaControlEvent>)> {
        let mut media = MediaControls::new(PlatformConfig {
            display_name: "Naviwave",
            dbus_name: "naviwave",
            hwnd: native_window(window)?,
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
            let url = cover.as_deref().and_then(cover_url);
            self.media
                .set_metadata(MediaMetadata {
                    title: Some(&entry.song.title),
                    album: Some(&entry.song.album),
                    artist: Some(&entry.song.artist),
                    cover_url: url.as_deref(),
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

#[cfg(windows)]
fn native_window(window: &Window) -> Option<Option<*mut c_void>> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(Some(handle.hwnd.get() as *mut c_void)),
        _ => None,
    }
}

#[cfg(not(windows))]
fn native_window(_: &Window) -> Option<Option<*mut c_void>> {
    Some(None)
}

// souvlaki strips "file://" and hands the rest to Windows, which only takes native paths.
#[cfg(windows)]
fn cover_url(cover: &Path) -> Option<String> {
    Some(format!("file://{}", cover.display()))
}

#[cfg(not(windows))]
fn cover_url(cover: &Path) -> Option<String> {
    reqwest::Url::from_file_path(cover).ok().map(String::from)
}

impl Drop for Controls {
    fn drop(&mut self) {
        self.media.set_metadata(MediaMetadata::default()).ok();
        self.media.set_playback(MediaPlayback::Stopped).ok();
    }
}
