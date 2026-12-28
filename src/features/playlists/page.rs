use std::{ops::Range, sync::Arc, time::Duration};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        menu::{DropdownMenu as _, PopupMenuItem},
        scroll::ScrollableElement as _,
    },
    *,
};

use super::{Playlists, confirm_delete, rename};
use crate::{
    features::{
        artists::{OpenArtist, artist_handler, song_credits},
        covers::{Covers, cover},
        playback::{Playback, song_row},
    },
    subsonic::{Playlist, PlaylistChange, Song},
    ui::{MARGIN, SMALL_COVER, clock, drag_label, message},
};

const COVER: Pixels = px(180.);

#[derive(Clone)]
struct DraggedSong {
    index: usize,
    song: Arc<Song>,
}

impl Render for DraggedSong {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        drag_label(self.song.title.clone(), cx)
    }
}

pub struct PlaylistPage {
    id: String,
    playlists: Entity<Playlists>,
    covers: Entity<Covers>,
    playback: Entity<Playback>,
    scroll: UniformListScrollHandle,
}

impl EventEmitter<OpenArtist> for PlaylistPage {}

impl PlaylistPage {
    pub fn new(
        id: String,
        playlists: Entity<Playlists>,
        covers: Entity<Covers>,
        playback: Entity<Playback>,
    ) -> Self {
        Self {
            id,
            playlists,
            covers,
            playback,
            scroll: UniformListScrollHandle::new(),
        }
    }

    pub fn id(&self) -> &String {
        &self.id
    }

    pub fn title(&self, cx: &App) -> SharedString {
        self.playlists
            .read(cx)
            .get(&self.id)
            .map_or("Playlist".into(), |playlist| playlist.name.clone().into())
    }

    pub fn view(&mut self, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let page = div().flex().flex_col().size_full();
        let Some(playlist) = self.playlists.read(cx).get(&self.id).cloned() else {
            return page.child(message("This playlist no longer exists.").text_color(muted));
        };
        let songs = playlist.songs.as_deref().unwrap_or_default();
        let count = playlist.count;
        let unit = if count == 1 { "song" } else { "songs" };
        let mut details = format!("{count} {unit}");
        if !songs.is_empty() {
            let length: Duration = songs.iter().map(|song| song.duration).sum();
            details = format!("{details} · {}", clock(length));
        }
        let page = page.child(
            div()
                .flex()
                .items_end()
                .gap_6()
                .px(MARGIN)
                .py_4()
                .child(self.artwork(songs, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .text_2xl()
                                .font_weight(FontWeight::SEMIBOLD)
                                .line_clamp(2)
                                .child(playlist.name.clone()),
                        )
                        .child(div().text_color(muted).child(details))
                        .child(self.buttons(&playlist, cx)),
                ),
        );
        if playlist.songs.is_none() {
            return page.child(match self.playlists.read(cx).error() {
                Some(error) => message(error).child(
                    Button::new("retry-playlist")
                        .label("Try again")
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.playlists.update(cx, |it, cx| it.refresh(cx));
                        })),
                ),
                None => message("Loading songs…").text_color(muted),
            });
        }
        if songs.is_empty() {
            let text = if playlist.editable {
                "Nothing here yet. Point at any song and use “Add to playlist”."
            } else {
                "Nothing here yet."
            };
            return page.child(message(text).text_color(muted));
        }
        page.child(
            div()
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list("songs", songs.len(), cx.processor(Self::rows))
                        .size_full()
                        .track_scroll(&self.scroll),
                )
                .vertical_scrollbar(&self.scroll),
        )
    }

    fn artwork(&self, songs: &[Arc<Song>], cx: &mut App) -> Div {
        let mut found: Vec<&str> = Vec::new();
        let mut albums: Vec<&str> = Vec::new();
        for song in songs {
            let album = song.album_id.as_deref().unwrap_or(&song.album);
            if let Some(id) = song.cover.as_deref()
                && !albums.contains(&album)
            {
                albums.push(album);
                found.push(id);
            }
            if found.len() == 4 {
                break;
            }
        }
        if found.len() < 4 {
            return cover(&self.covers, found.first().copied(), COVER, cx);
        }
        let tiles: Vec<_> = found
            .into_iter()
            .map(|id| cover(&self.covers, Some(id), COVER / 2., cx))
            .collect();
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .size(COVER)
            .children(tiles)
    }

    fn buttons(&self, playlist: &Playlist, cx: &mut Context<Self>) -> Div {
        let empty = playlist.songs.as_ref().is_none_or(Vec::is_empty);
        let more = playlist.editable.then(|| {
            let playlists = self.playlists.clone();
            let playlist = playlist.clone();
            Button::new("playlist-more")
                .icon(IconName::Ellipsis)
                .ghost()
                .accessibility_label("More")
                .dropdown_menu(move |menu, _, _| {
                    let (renamed, deleted) = (playlist.clone(), playlist.clone());
                    let (names, deletes) = (playlists.clone(), playlists.clone());
                    menu.item(
                        PopupMenuItem::new("Rename…").on_click(move |_, window, cx| {
                            rename(&names, &renamed, window, cx);
                        }),
                    )
                    .item(
                        PopupMenuItem::new("Delete…")
                            .danger()
                            .on_click(move |_, window, cx| {
                                confirm_delete(&deletes, &deleted, window, cx);
                            }),
                    )
                })
        });
        div()
            .flex()
            .gap_2()
            .mt_3()
            .child(
                Button::new("play-playlist")
                    .icon(IconName::Play)
                    .label("Play")
                    .primary()
                    .disabled(empty)
                    .on_click(cx.listener(|this, _, _, cx| this.play(None, cx))),
            )
            .child(
                Button::new("shuffle-playlist")
                    .icon(IconName::Shuffle)
                    .label("Shuffle")
                    .disabled(empty)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let songs = this.songs(cx);
                        this.playback
                            .update(cx, |playback, cx| playback.shuffle_all(&songs, cx));
                    })),
            )
            .child(
                Button::new("queue-playlist")
                    .icon(IconName::ListPlus)
                    .label("Add to queue")
                    .disabled(empty)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let songs = this.songs(cx);
                        this.playback
                            .update(cx, |playback, cx| playback.enqueue(&songs, cx));
                    })),
            )
            .children(more)
    }

    fn songs(&self, cx: &App) -> Vec<Arc<Song>> {
        self.playlists
            .read(cx)
            .get(&self.id)
            .and_then(|playlist| playlist.songs.clone())
            .unwrap_or_default()
    }

    fn play(&self, start: Option<usize>, cx: &mut Context<Self>) {
        let songs = self.songs(cx);
        self.playback
            .update(cx, |playback, cx| playback.play_all(&songs, start, cx));
    }

    fn rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let Some(playlist) = self.playlists.read(cx).get(&self.id) else {
            return Vec::new();
        };
        let editable = playlist.editable;
        let start = range.start;
        let songs = playlist.songs.as_deref().unwrap_or_default();
        let songs = songs.get(range).unwrap_or_default().to_vec();
        let open_artist = artist_handler(cx);
        let target = cx.theme().primary;
        songs
            .into_iter()
            .enumerate()
            .map(|(offset, song)| {
                let index = start + offset;
                let cover = cover(&self.covers, song.cover.as_deref(), SMALL_COVER, cx);
                let detail = song_credits(&song, &open_artist);
                let row = song_row(index, &song, cover, Some(detail), &self.playback, cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.play(Some(index), cx)));
                if !editable {
                    return row;
                }
                let dragged = DraggedSong {
                    index,
                    song: song.clone(),
                };
                row.border_t_2()
                    .border_color(transparent_black())
                    .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
                    .drag_over::<DraggedSong>(move |row, _, _, _| row.border_color(target))
                    .on_drop(cx.listener(move |this, dragged: &DraggedSong, _, cx| {
                        let from = dragged.index;
                        if from != index {
                            let change = PlaylistChange::Move { from, to: index };
                            this.change(from, &dragged.song, change, cx);
                        }
                    }))
                    .child(
                        div()
                            .flex_none()
                            .opacity(0.)
                            .group_hover(format!("song-{index}"), |button| button.opacity(1.))
                            .child(
                                Button::new("remove")
                                    .icon(IconName::X)
                                    .ghost()
                                    .small()
                                    .tooltip("Remove from playlist")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        let change = PlaylistChange::Remove(index);
                                        this.change(index, &song, change, cx);
                                    })),
                            ),
                    )
            })
            .collect()
    }

    fn change(
        &self,
        index: usize,
        song: &Arc<Song>,
        change: PlaylistChange,
        cx: &mut Context<Self>,
    ) {
        if self.songs(cx).get(index).is_some_and(|it| it.id == song.id) {
            self.playlists
                .update(cx, |playlists, cx| playlists.change(&self.id, change, cx));
        }
    }
}
