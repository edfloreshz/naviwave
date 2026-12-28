use std::{ops::Range, rc::Rc, sync::Arc, time::Duration};

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem},
        scroll::ScrollableElement as _,
    },
    *,
};

use super::{Playlists, confirm_delete, rename};
use crate::{
    features::{
        artists::{OpenArtist, artist_handler, song_credits},
        catalog::Filter,
        covers::{Covers, cover},
        dragging::{Dragged, Music, draggable},
        menus::{Removal, song_menu},
        playback::{Playback, song_row},
        sorting::{Order, SortBy, SortOption, sort_button},
    },
    subsonic::{PlaylistChange, Song},
    ui::{MARGIN, SMALL_COVER, clock, drag_label, message},
};

const COVER: Pixels = px(180.);
const SORTS: &[SortOption] = &[
    (SortBy::Original, "Playlist order"),
    (SortBy::Title, "Title"),
    (SortBy::Artist, "Artist"),
    (SortBy::Album, "Album"),
    (SortBy::Year, "Year"),
    (SortBy::Added, "Date added"),
    (SortBy::Plays, "Play count"),
    (SortBy::Time, "Length"),
];

#[derive(Clone)]
pub struct DraggedSong {
    index: usize,
    song: Arc<Song>,
}

impl Dragged for DraggedSong {
    fn music(&self) -> Music {
        Music::Song(self.song.clone())
    }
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
    order: Order,
    filter: Filter,
    shown: Vec<usize>,
    scroll: UniformListScrollHandle,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<OpenArtist> for PlaylistPage {}

impl PlaylistPage {
    pub fn new(
        id: String,
        playlists: Entity<Playlists>,
        covers: Entity<Covers>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        let catalog = playback.read(cx).catalog().clone();
        let subscriptions = [
            cx.observe(&playlists, |this, _, cx| this.arrange(cx)),
            cx.observe(&catalog, |this, _, cx| this.arrange(cx)),
        ];
        let mut this = Self {
            id,
            playlists,
            covers,
            playback,
            order: Order::by(SortBy::Original),
            filter: Filter::default(),
            shown: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        this.arrange(cx);
        this
    }

    pub fn filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.arrange(cx);
    }

    fn arrange(&mut self, cx: &mut Context<Self>) {
        let songs = self.songs(cx).into_iter().enumerate();
        let catalog = self.playback.read(cx).catalog().read(cx);
        let shown = songs
            .filter(|(_, song)| self.filter.song(song))
            .map(|(index, song)| (index, catalog.song(&song.id).cloned().unwrap_or(song)))
            .collect();
        let shown = self.order.sort_songs(shown, |(_, song)| song);
        self.shown = shown.into_iter().map(|(index, _)| index).collect();
        cx.notify();
    }

    fn set_order(&mut self, order: Order, cx: &mut Context<Self>) {
        self.order = order;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.arrange(cx);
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
                        .child(div().text_color(muted).child(details)),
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
        if self.shown.is_empty() && !self.filter.is_empty() {
            return page.child(self.filter.no_match(cx));
        }
        page.child(
            div()
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list("songs", self.shown.len(), cx.processor(Self::rows))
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

    pub fn actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(playlist) = self.playlists.read(cx).get(&self.id).cloned() else {
            return Vec::new();
        };
        let empty = self.shown.is_empty();
        let more = playlist.editable.then(|| {
            let playlists = self.playlists.clone();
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
        let page = cx.entity();
        let sort = sort_button(SORTS, self.order, move |order, cx| {
            page.update(cx, |page, cx| page.set_order(order, cx));
        });
        let mut actions = vec![
            sort,
            Button::new("play-playlist")
                .icon(IconName::Play)
                .label("Play")
                .primary()
                .disabled(empty)
                .on_click(cx.listener(|this, _, _, cx| this.play(None, cx)))
                .into_any_element(),
            Button::new("shuffle-playlist")
                .icon(IconName::Shuffle)
                .ghost()
                .tooltip("Shuffle")
                .disabled(empty)
                .on_click(cx.listener(|this, _, _, cx| {
                    let songs = this.shown_songs(cx);
                    this.playback
                        .update(cx, |playback, cx| playback.shuffle_all(&songs, cx));
                }))
                .into_any_element(),
            Button::new("queue-playlist")
                .icon(IconName::ListPlus)
                .ghost()
                .tooltip("Add to queue")
                .disabled(empty)
                .on_click(cx.listener(|this, _, _, cx| {
                    let songs = this.shown_songs(cx);
                    this.playback
                        .update(cx, |playback, cx| playback.enqueue(&songs, cx));
                }))
                .into_any_element(),
        ];
        actions.extend(more.map(IntoElement::into_any_element));
        actions
    }

    fn songs(&self, cx: &App) -> Vec<Arc<Song>> {
        self.playlists
            .read(cx)
            .get(&self.id)
            .and_then(|playlist| playlist.songs.clone())
            .unwrap_or_default()
    }

    fn shown_songs(&self, cx: &App) -> Vec<Arc<Song>> {
        let songs = self.songs(cx);
        let shown = self.shown.iter();
        shown
            .filter_map(|index| songs.get(*index).cloned())
            .collect()
    }

    fn play(&self, start: Option<usize>, cx: &mut Context<Self>) {
        let songs = self.shown_songs(cx);
        self.playback
            .update(cx, |playback, cx| playback.play_all(&songs, start, cx));
    }

    fn rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(playlist) = self.playlists.read(cx).get(&self.id) else {
            return Vec::new();
        };
        let editable = playlist.editable;
        let start = range.start;
        let songs = playlist.songs.as_deref().unwrap_or_default();
        let shown = self.shown.get(range).unwrap_or_default();
        let songs: Vec<_> = shown
            .iter()
            .filter_map(|index| Some((*index, songs.get(*index)?.clone())))
            .collect();
        let movable = self.filter.is_empty() && self.order.by == SortBy::Original;
        let open_artist = artist_handler(cx);
        let target = cx.theme().primary;
        songs
            .into_iter()
            .enumerate()
            .map(|(offset, (index, song))| {
                let row = start + offset;
                let cover = cover(&self.covers, song.cover.as_deref(), SMALL_COVER, cx);
                let detail = song_credits(&song, &open_artist);
                let group = format!("song-{row}");
                let row = song_row(row, &song, cover, Some(detail), &self.playback, cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.play(Some(row), cx)));
                if !editable {
                    return draggable(row, Music::Song(song.clone()))
                        .context_menu(song_menu(song, self.playback.clone(), None))
                        .into_any_element();
                }
                let (page, removed) = (cx.entity(), song.clone());
                let remove: Rc<dyn Fn(&mut App)> = Rc::new(move |cx| {
                    page.update(cx, |page, cx| {
                        page.change(index, &removed, PlaylistChange::Remove(index), cx);
                    });
                });
                let removal: Removal = ("Remove from playlist", remove.clone());
                let menu = song_menu(song.clone(), self.playback.clone(), Some(removal));
                let dragged = DraggedSong {
                    index,
                    song: song.clone(),
                };
                let row = if movable {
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
                } else {
                    draggable(row, Music::Song(song.clone()))
                };
                row.child(
                    div()
                        .flex_none()
                        .opacity(0.)
                        .group_hover(group, |button| button.opacity(1.))
                        .child(
                            Button::new("remove")
                                .icon(IconName::X)
                                .ghost()
                                .small()
                                .tooltip("Remove from playlist")
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    remove(cx);
                                }),
                        ),
                )
                .context_menu(menu)
                .into_any_element()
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
