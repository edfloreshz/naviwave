use gpui_kit::{
    component::input::{InputEvent, InputState},
    *,
};

use serde::{Deserialize, Serialize};

use super::Library;
use crate::features::{
    albums::{AlbumGrid, AlbumPage},
    artists::ArtistsPage,
    catalog::Filter,
    favourites::FavouritesPage,
    genres::GenresPage,
    playlists::PlaylistPage,
    search::SearchPage,
    selection::{Command, SongList as _},
    songs::SongsPage,
};
use crate::subsonic::AlbumOrder;

#[derive(Clone)]
pub enum Page {
    Artists(Entity<ArtistsPage>),
    Albums(Entity<AlbumGrid>),
    Album(Entity<AlbumPage>),
    Search(Entity<SearchPage>),
    Songs(Entity<SongsPage>, Section),
    Genres(Entity<GenresPage>),
    Favourites(Entity<FavouritesPage>),
    Playlist(Entity<PlaylistPage>),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Section {
    Albums(AlbumOrder),
    Artists,
    Songs,
    Genres,
    Favourites,
    Downloads,
}

impl Default for Section {
    fn default() -> Self {
        Self::Albums(AlbumOrder::default())
    }
}

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Self::Albums(order) => order.title(),
            Self::Artists => "Artists",
            Self::Songs => "Songs",
            Self::Genres => "Genres",
            Self::Favourites => "Favourites",
            Self::Downloads => "Downloads",
        }
    }
}

pub struct OpenPage {
    pub page: Page,
    pub filter: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl OpenPage {
    pub fn new(
        page: Page,
        mut subscriptions: Vec<Subscription>,
        window: &mut Window,
        cx: &mut Context<Library>,
    ) -> Self {
        let filter = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Filter")
                .clean_on_escape()
        });
        let filtered = page.clone();
        subscriptions.push(cx.subscribe_in(
            &filter,
            window,
            move |this, input, event, window, cx| match event {
                InputEvent::Change => {
                    let filter = Filter::new(&input.read(cx).value());
                    filtered.filter(filter, cx);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.focus.focus(window, cx),
                _ => {}
            },
        ));
        Self {
            page,
            filter,
            _subscriptions: subscriptions,
        }
    }
}

impl Page {
    pub fn id(&self) -> EntityId {
        match self {
            Self::Artists(page) => page.entity_id(),
            Self::Albums(page) => page.entity_id(),
            Self::Album(page) => page.entity_id(),
            Self::Search(page) => page.entity_id(),
            Self::Songs(page, _) => page.entity_id(),
            Self::Genres(page) => page.entity_id(),
            Self::Favourites(page) => page.entity_id(),
            Self::Playlist(page) => page.entity_id(),
        }
    }

    pub fn title(&self, cx: &App) -> SharedString {
        match self {
            Self::Artists(_) => Section::Artists.title().into(),
            Self::Albums(page) => page.read(cx).title().to_owned().into(),
            Self::Album(page) => page.read(cx).title().to_owned().into(),
            Self::Search(_) => "Search results".into(),
            Self::Songs(_, section) => section.title().into(),
            Self::Genres(_) => Section::Genres.title().into(),
            Self::Favourites(_) => Section::Favourites.title().into(),
            Self::Playlist(page) => page.read(cx).title(cx),
        }
    }

    pub fn artwork(&self, cx: &App) -> Option<String> {
        match self {
            Self::Artists(page) => page.read(cx).artwork().cloned(),
            Self::Albums(page) => page.read(cx).artwork().cloned(),
            Self::Album(page) => page.read(cx).artwork().cloned(),
            Self::Search(page) => page.read(cx).artwork().cloned(),
            Self::Songs(page, _) => page.read(cx).artwork().cloned(),
            Self::Genres(page) => page.read(cx).artwork().cloned(),
            Self::Favourites(page) => page.read(cx).artwork().cloned(),
            Self::Playlist(page) => page.read(cx).artwork(cx),
        }
    }

    pub fn has_cover(&self) -> bool {
        matches!(self, Self::Album(_) | Self::Playlist(_))
    }

    pub fn cover(&self, size: Pixels, cx: &mut App) -> Option<Stateful<Div>> {
        match self {
            Self::Album(page) => Some(page.update(cx, |page, cx| page.cover(size, cx))),
            Self::Playlist(page) => Some(page.update(cx, |page, cx| page.cover(size, cx))),
            _ => None,
        }
    }

    pub fn credits(&self, cx: &mut App) -> Option<Div> {
        match self {
            Self::Album(page) => Some(page.update(cx, |page, cx| page.credits(cx))),
            _ => None,
        }
    }

    pub fn details(&self, cx: &App) -> Option<SharedString> {
        match self {
            Self::Artists(page) => page.read(cx).details(),
            Self::Albums(page) => page.read(cx).details(),
            Self::Album(page) => page.read(cx).details(),
            Self::Search(page) => page.read(cx).details(),
            Self::Songs(page, _) => page.read(cx).details(),
            Self::Genres(page) => page.read(cx).details(),
            Self::Favourites(page) => page.read(cx).details(),
            Self::Playlist(page) => page.read(cx).details(cx),
        }
    }

    pub fn actions(&self, cx: &mut App) -> Vec<AnyElement> {
        match self {
            Self::Search(_) => Vec::new(),
            Self::Artists(page) => page.update(cx, |page, cx| page.actions(cx)),
            Self::Albums(page) => page.update(cx, |page, cx| page.actions(cx)),
            Self::Album(page) => page.update(cx, |page, cx| page.actions(cx)),
            Self::Songs(page, _) => page.update(cx, |page, cx| page.actions(cx)),
            Self::Genres(page) => page.update(cx, |page, cx| page.actions(cx)),
            Self::Favourites(page) => page.update(cx, |page, cx| page.actions(cx)),
            Self::Playlist(page) => page.update(cx, |page, cx| page.actions(cx)),
        }
    }

    pub fn filter(&self, filter: Filter, cx: &mut App) {
        match self {
            Self::Artists(page) => page.update(cx, |page, cx| page.filter(filter, cx)),
            Self::Albums(page) => page.update(cx, |page, cx| page.filter(filter, cx)),
            Self::Album(page) => page.update(cx, |page, cx| page.filter(filter, cx)),
            Self::Search(page) => page.update(cx, |page, cx| page.filter(filter, cx)),
            Self::Songs(page, _) => page.update(cx, |page, cx| page.filter(filter, cx)),
            Self::Genres(page) => page.update(cx, |page, cx| page.filter(filter, cx)),
            Self::Favourites(page) => page.update(cx, |page, cx| page.filter(filter, cx)),
            Self::Playlist(page) => page.update(cx, |page, cx| page.filter(filter, cx)),
        }
    }

    pub fn command(&self, command: Command, cx: &mut App) -> bool {
        match self {
            Self::Artists(_) | Self::Albums(_) | Self::Genres(_) => false,
            Self::Album(page) => page.update(cx, |page, cx| page.command(command, cx)),
            Self::Search(page) => page.update(cx, |page, cx| page.command(command, cx)),
            Self::Songs(page, _) => page.update(cx, |page, cx| page.command(command, cx)),
            Self::Favourites(page) => page.update(cx, |page, cx| page.command(command, cx)),
            Self::Playlist(page) => page.update(cx, |page, cx| page.command(command, cx)),
        }
    }

    pub fn view(&self, width: Pixels, cx: &mut App) -> Div {
        match self {
            Self::Artists(page) => page.update(cx, |page, cx| page.view(cx)),
            Self::Albums(page) => page.update(cx, |page, cx| page.view(width, cx)),
            Self::Album(page) => page.update(cx, |page, cx| page.view(cx)),
            Self::Search(page) => page.update(cx, |page, cx| page.view(width, cx)),
            Self::Songs(page, _) => page.update(cx, |page, cx| page.view(cx)),
            Self::Genres(page) => page.update(cx, |page, cx| page.view(cx)),
            Self::Favourites(page) => page.update(cx, |page, cx| page.view(width, cx)),
            Self::Playlist(page) => page.update(cx, |page, cx| page.view(cx)),
        }
    }
}
