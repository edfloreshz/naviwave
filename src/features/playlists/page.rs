use std::{collections::HashMap, ops::Range, rc::Rc, sync::Arc, time::Duration};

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

use super::{Playlists, confirm_delete, edit_smart, rename};
use crate::{
    features::{
        artists::{OpenArtist, artist_handler, song_credits},
        artwork::{cover_button, play_cover},
        catalog::Filter,
        covers::{Covers, RADIUS, cover},
        downloads::{Target, download_button},
        dragging::{Dragged, Music, draggable},
        menus::{Removal, song_menu},
        playback::{Playback, song_row},
        selection::{Picked, Selection, SongList},
        sorting::{Order, SortBy, SortOption, sort_button},
    },
    server::{PlaylistChange, Song},
    ui::{MenuButton as _, SMALL_COVER, clock, count, message},
};

const SORTS: &[SortOption] = &[
    (SortBy::Original, "Playlist order"),
    (SortBy::Title, "Title"),
    (SortBy::Artist, "Artist"),
    (SortBy::Album, "Album"),
    (SortBy::Year, "Year"),
    (SortBy::Added, "Date added"),
    (SortBy::Plays, "Play count"),
    (SortBy::Rating, "Rating"),
    (SortBy::Time, "Length"),
];

#[derive(Clone)]
pub struct DraggedSong {
    row: usize,
    picked: Picked,
}

impl Dragged for DraggedSong {
    fn music(&self) -> Music {
        Music::Songs(self.picked.clone())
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
    copies: Vec<usize>,
    scroll: UniformListScrollHandle,
    selection: Selection,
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
            copies: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            selection: Selection::default(),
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
        let songs = self.songs(cx);
        let mut seen: HashMap<String, usize> = HashMap::new();
        self.copies = songs
            .iter()
            .map(|song| {
                let copies = seen.entry(song.id.clone()).or_default();
                *copies += 1;
                *copies
            })
            .collect();
        let songs = songs.into_iter().enumerate();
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

    pub fn artwork(&self, cx: &App) -> Option<String> {
        let songs = self.songs(cx);
        songs.iter().find_map(|song| song.cover.clone())
    }

    pub fn cover(&self, size: Pixels, cx: &mut App) -> Stateful<Div> {
        let mut found = Vec::new();
        let mut albums = Vec::new();
        for song in self.songs(cx) {
            let album = song.album_id.as_ref().unwrap_or(&song.album);
            if let Some(id) = &song.cover
                && !albums.contains(album)
            {
                albums.push(album.clone());
                found.push(id.clone());
            }
            if found.len() == 4 {
                break;
            }
        }
        if found.len() < 4 {
            found.truncate(1);
        }
        cover_button(&self.covers, found, size, RADIUS, cx)
    }

    pub fn details(&self, cx: &App) -> Option<SharedString> {
        let playlist = self.playlists.read(cx).get(&self.id)?;
        let Some(songs) = &playlist.songs else {
            return Some(count(playlist.count, "song").into());
        };
        let shown = self.shown.iter().filter_map(|index| songs.get(*index));
        let length: Duration = shown.map(|song| song.duration).sum();
        let songs = count(self.shown.len(), "song");
        Some(match self.shown.is_empty() {
            true => songs.into(),
            false => format!("{songs} · {}", clock(length)).into(),
        })
    }

    pub fn view(&mut self, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let page = div().flex().flex_col().size_full();
        let Some(playlist) = self.playlists.read(cx).get(&self.id).cloned() else {
            return page.child(message("This playlist no longer exists.").text_color(muted));
        };
        let songs = playlist.songs.as_deref().unwrap_or_default();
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
            } else if playlist.is_smart() {
                "No songs match right now. They appear here as soon as they do."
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
                        .pt_2()
                        .track_scroll(&self.scroll),
                )
                .vertical_scrollbar(&self.scroll),
        )
    }

    pub fn actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(playlist) = self.playlists.read(cx).get(&self.id).cloned() else {
            return Vec::new();
        };
        let empty = self.shown.is_empty();
        let more = (playlist.editable || playlist.is_smart()).then(|| {
            let playlists = self.playlists.clone();
            let playlist = playlist.clone();
            Button::new("playlist-more")
                .icon(IconName::Ellipsis)
                .ghost()
                .accessibility_label("More")
                .opens_menu()
                .dropdown_menu(move |menu, _, _| {
                    let (renamed, deleted) = (playlist.clone(), playlist.clone());
                    let (names, deletes) = (playlists.clone(), playlists.clone());
                    let edit = match renamed.is_smart() {
                        true => PopupMenuItem::new("Edit…").on_click(move |_, window, cx| {
                            edit_smart(&names, &renamed.id, window, cx);
                        }),
                        false => PopupMenuItem::new("Rename…").on_click(move |_, window, cx| {
                            rename(&names, &renamed, window, cx);
                        }),
                    };
                    menu.item(edit)
                        .item(PopupMenuItem::new("Delete…").danger().on_click(
                            move |_, window, cx| {
                                confirm_delete(&deletes, &deleted, window, cx);
                            },
                        ))
                })
        });
        let downloads = self.playback.read(cx).downloads();
        let download = playlist.songs.is_some().then(|| {
            download_button(
                &playlist.name,
                Target::Playlist(playlist.id.clone()),
                downloads,
                cx,
            )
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
        actions.extend(download.map(IntoElement::into_any_element));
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
                let play = cx.listener(move |this, _, _, cx| this.play_row(row, cx));
                let cover = play_cover(cover, play);
                let detail = song_credits(&song, &open_artist);
                let group = format!("song-{row}");
                let selected = self.is_selected(row, cx);
                let picked = Self::picked(row, cx);
                let place = row;
                let row = song_row(
                    place,
                    &song,
                    cover,
                    Some(detail),
                    selected,
                    &self.playback,
                    cx,
                )
                .on_click(cx.listener(move |this, event, _, cx| this.click(place, event, cx)));
                if !editable {
                    let menu = song_menu(place, cx.entity(), self.playback.clone(), None);
                    return draggable(row, Music::Songs(picked), &self.playback)
                        .context_menu(menu)
                        .into_any_element();
                }
                let (page, removed) = (cx.entity(), song.clone());
                let remove = move |cx: &mut App| {
                    page.update(cx, |page, cx| {
                        if page
                            .songs(cx)
                            .get(index)
                            .is_some_and(|it| it.id == removed.id)
                        {
                            page.change(PlaylistChange::Remove(vec![index]), cx);
                        }
                    });
                };
                let page = cx.entity();
                let remove_selected: Rc<dyn Fn(&mut App)> = Rc::new(move |cx| {
                    page.update(cx, |page, cx| {
                        let removed = page.target_places(place, cx);
                        page.change(PlaylistChange::Remove(removed), cx);
                    });
                });
                let removal: Removal = ("Remove from playlist", remove_selected);
                let menu = song_menu(place, cx.entity(), self.playback.clone(), Some(removal));
                let dragged = DraggedSong { row: place, picked };
                let row = if movable {
                    let page = cx.entity();
                    draggable(row, dragged, &self.playback)
                        .border_t_2()
                        .border_color(transparent_black())
                        .drag_over::<DraggedSong>(move |row, dragged, _, cx| {
                            let from = page.read(cx).target_places(dragged.row, cx);
                            if from.contains(&index) {
                                return row;
                            }
                            let row = row.border_color(target);
                            match from.iter().any(|from| *from < index) {
                                true => row.border_t_0().border_b_2(),
                                false => row,
                            }
                        })
                        .on_drop(cx.listener(move |this, dragged: &DraggedSong, _, cx| {
                            let songs = this.target_songs(dragged.row, cx);
                            let from = this.target_places(dragged.row, cx);
                            let same = songs.iter().map(|song| &song.id);
                            let same = same.eq(dragged.picked.songs(cx).iter().map(|it| &it.id));
                            if same && !from.contains(&index) {
                                this.change(PlaylistChange::Move { from, to: index }, cx);
                            }
                        }))
                } else {
                    draggable(row, Music::Songs(dragged.picked), &self.playback)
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

    fn target_places(&self, row: usize, cx: &App) -> Vec<usize> {
        let rows = self.targets(row, cx).into_iter();
        rows.filter_map(|row| self.shown.get(row).copied())
            .collect()
    }

    fn change(&self, change: PlaylistChange, cx: &mut Context<Self>) {
        self.playlists
            .update(cx, |playlists, cx| playlists.change(&self.id, change, cx));
    }
}

impl SongList for PlaylistPage {
    fn selection(&self) -> &Selection {
        &self.selection
    }

    fn selection_mut(&mut self) -> &mut Selection {
        &mut self.selection
    }

    fn row_count(&self, _: &App) -> usize {
        self.shown.len()
    }

    fn row_song<'a>(&'a self, row: usize, cx: &'a App) -> Option<(&'a Arc<Song>, usize)> {
        let place = *self.shown.get(row)?;
        let playlist = self.playlists.read(cx).get(&self.id)?;
        let song = playlist.songs.as_ref()?.get(place)?;
        Some((song, *self.copies.get(place)?))
    }

    fn reveal(&self, row: usize) {
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
    }

    fn play_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.play(Some(row), cx);
    }
}
