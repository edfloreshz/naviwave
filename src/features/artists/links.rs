use std::rc::Rc;

use gpui_kit::{prelude::FluentBuilder as _, *};

use super::OpenArtist;
use crate::server::{Artist, Song};

const LATER_SHRINKS_FIRST: f32 = 1e5;

pub type ArtistHandler = Rc<dyn Fn(&Artist, &mut Window, &mut App)>;

pub fn artist_handler<T: EventEmitter<OpenArtist>>(cx: &mut Context<T>) -> ArtistHandler {
    Rc::new(cx.listener(|_, artist: &Artist, _, cx| cx.emit(OpenArtist(artist.clone()))))
}

pub fn artist_links(display: &str, artists: &[Artist], open: &ArtistHandler) -> Div {
    div().flex().min_w_0().overflow_hidden().children(
        pieces(display, artists)
            .into_iter()
            .enumerate()
            .map(|(index, (text, artist))| {
                let open = open.clone();
                let mut piece = div();
                piece.style().flex_shrink = Some(LATER_SHRINKS_FIRST.powi(index.min(6) as i32));
                piece
                    .id(("artist-link", index))
                    .min_w_0()
                    .truncate()
                    .child(text.clone())
                    .when_some(artist, |link, artist| {
                        link.role(Role::Link)
                            .aria_label(text)
                            .cursor_pointer()
                            .hover(|link| link.underline())
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                open(&artist, window, cx);
                            })
                    })
            }),
    )
}

pub fn song_credits(song: &Song, open: &ArtistHandler) -> Div {
    let mut album = div().truncate().child(format!(" — {}", song.album));
    album.style().flex_shrink = Some(LATER_SHRINKS_FIRST);
    div()
        .flex()
        .min_w_0()
        .overflow_hidden()
        .child(artist_links(&song.artist, &song.artists, open))
        .child(album)
}

fn pieces(display: &str, artists: &[Artist]) -> Vec<(String, Option<Artist>)> {
    if let [artist] = artists {
        return vec![(display.to_owned(), Some(artist.clone()))];
    }
    let mut pieces = Vec::new();
    let mut rest = display;
    for artist in artists {
        let Some((before, after)) = rest.split_once(&artist.name) else {
            return listed(artists);
        };
        if !before.is_empty() {
            pieces.push((before.to_owned(), None));
        }
        pieces.push((artist.name.clone(), Some(artist.clone())));
        rest = after;
    }
    if !rest.is_empty() {
        pieces.push((rest.to_owned(), None));
    }
    pieces
}

fn listed(artists: &[Artist]) -> Vec<(String, Option<Artist>)> {
    let mut pieces = Vec::new();
    for artist in artists {
        if !pieces.is_empty() {
            pieces.push((", ".to_owned(), None));
        }
        pieces.push((artist.name.clone(), Some(artist.clone())));
    }
    pieces
}
