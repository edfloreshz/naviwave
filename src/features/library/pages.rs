use gpui_kit::{
    component::input::{InputEvent, InputState},
    *,
};

use serde::{Deserialize, Serialize};

use super::Library;
use crate::features::{
    albums::{AlbumGrid, AlbumPage},
    artists::{ArtistPage, ArtistsPage},
    catalog::Filter,
    favorites::FavoritesPage,
    genres::GenresPage,
    playlists::PlaylistPage,
    search::SearchPage,
    selection::{Command, SongList as _},
    songs::SongsPage,
    years::YearsPage,
};
use crate::server::AlbumOrder;

#[derive(Clone)]
pub enum Page {
    Artists(Entity<ArtistsPage>),
    Artist(Entity<ArtistPage>),
    Albums(Entity<AlbumGrid>),
    Album(Entity<AlbumPage>),
    Search(Entity<SearchPage>),
    Songs(Entity<SongsPage>, Section),
    Genres(Entity<GenresPage>),
    Years(Entity<YearsPage>),
    Favorites(Entity<FavoritesPage>),
    Playlist(Entity<PlaylistPage>),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Section {
    Albums(AlbumOrder),
    Artists,
    Songs,
    Genres,
    Years,
    Favorites,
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
            Self::Years => "Years",
            Self::Favorites => "Favorites",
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
        subscriptions.push(page.observe(cx));
        subscriptions.push(cx.observe(&filter, |_, _, cx| cx.notify()));
        Self {
            page,
            filter,
            _subscriptions: subscriptions,
        }
    }
}

impl Page {
    fn observe(&self, cx: &mut Context<Library>) -> Subscription {
        match self {
            Self::Artists(page) => cx.observe(page, |_, _, cx| cx.notify()),
            Self::Artist(page) => cx.observe(page, |_, _, cx| cx.notify()),
            Self::Albums(page) => cx.observe(page, |_, _, cx| cx.notify()),
            Self::Album(page) => cx.observe(page, |_, _, cx| cx.notify()),
            Self::Search(page) => cx.observe(page, |_, _, cx| cx.notify()),
            Self::Songs(page, _) => cx.observe(page, |_, _, cx| cx.notify()),
            Self::Genres(page) => cx.observe(page, |_, _, cx| cx.notify()),
            Self::Years(page) => cx.observe(page, |_, _, cx| cx.notify()),
            Self::Favorites(page) => cx.observe(page, |_, _, cx| cx.notify()),
            Self::Playlist(page) => cx.observe(page, |_, _, cx| cx.notify()),
        }
    }

    pub fn id(&self) -> EntityId {
        match self {
            Self::Artists(page) => page.entity_id(),
            Self::Artist(page) => page.entity_id(),
            Self::Albums(page) => page.entity_id(),
            Self::Album(page) => page.entity_id(),
            Self::Search(page) => page.entity_id(),
            Self::Songs(page, _) => page.entity_id(),
            Self::Genres(page) => page.entity_id(),
            Self::Years(page) => page.entity_id(),
            Self::Favorites(page) => page.entity_id(),
            Self::Playlist(page) => page.entity_id(),
        }
    }

    pub fn title(&self, cx: &App) -> SharedString {
        match self {
            Self::Artists(_) => Section::Artists.title().into(),
            Self::Artist(page) => page.read(cx).title().to_owned().into(),
            Self::Albums(page) => page.read(cx).title().into(),
            Self::Album(page) => page.read(cx).title().to_owned().into(),
            Self::Search(_) => "Search results".into(),
            Self::Songs(_, section) => section.title().into(),
            Self::Genres(_) => Section::Genres.title().into(),
            Self::Years(_) => Section::Years.title().into(),
            Self::Favorites(_) => Section::Favorites.title().into(),
            Self::Playlist(page) => page.read(cx).title(cx),
        }
    }

    pub fn artwork(&self, cx: &App) -> Option<String> {
        match self {
            Self::Artists(page) => page.read(cx).artwork().cloned(),
            Self::Artist(page) => page.read(cx).artwork(cx),
            Self::Albums(page) => page.read(cx).artwork().cloned(),
            Self::Album(page) => page.read(cx).artwork().cloned(),
            Self::Search(page) => page.read(cx).artwork().cloned(),
            Self::Songs(page, _) => page.read(cx).artwork().cloned(),
            Self::Genres(page) => page.read(cx).artwork().cloned(),
            Self::Years(page) => page.read(cx).artwork().cloned(),
            Self::Favorites(page) => page.read(cx).artwork().cloned(),
            Self::Playlist(page) => page.read(cx).artwork(cx),
        }
    }

    pub fn has_cover(&self) -> bool {
        matches!(self, Self::Artist(_) | Self::Album(_) | Self::Playlist(_))
    }

    pub fn cover(&self, size: Pixels, cx: &mut App) -> Option<Stateful<Div>> {
        match self {
            Self::Artist(page) => Some(page.update(cx, |page, cx| page.cover(size, cx))),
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

    pub fn rating(&self, cx: &App) -> Option<Div> {
        match self {
            Self::Album(page) => page.read(cx).rating(cx),
            _ => None,
        }
    }

    pub fn details(&self, cx: &App) -> Option<SharedString> {
        match self {
            Self::Artists(page) => page.read(cx).details(),
            Self::Artist(page) => page.read(cx).details(),
            Self::Albums(page) => page.read(cx).details(),
            Self::Album(page) => page.read(cx).details(),
            Self::Search(page) => page.read(cx).details(),
            Self::Songs(page, _) => page.read(cx).details(),
            Self::Genres(page) => page.read(cx).details(),
            Self::Years(page) => page.read(cx).details(),
            Self::Favorites(page) => page.read(cx).details(),
            Self::Playlist(page) => page.read(cx).details(cx),
        }
    }

    pub fn actions(&self, cx: &mut App) -> Vec<AnyElement> {
        match self {
            Self::Search(_) => Vec::new(),
            Self::Artists(page) => page.update(cx, |page, cx| page.actions(cx)),
            Self::Artist(page) => page.update(cx, |page, cx| page.actions(cx)),
            Self::Albums(page) => page.update(cx, |page, cx| page.actions(cx)),
            Self::Album(page) => page.update(cx, |page, cx| page.actions(cx)),
            Self::Songs(page, _) => page.update(cx, |page, cx| page.actions(cx)),
            Self::Genres(page) => page.update(cx, |page, cx| page.actions(cx)),
            Self::Years(page) => page.update(cx, |page, cx| page.actions(cx)),
            Self::Favorites(page) => page.update(cx, |page, cx| page.actions(cx)),
            Self::Playlist(page) => page.update(cx, |page, cx| page.actions(cx)),
        }
    }

    pub fn filter(&self, filter: Filter, cx: &mut App) {
        match self {
            Self::Artists(page) => page.update(cx, |page, cx| page.filter(filter, cx)),
            Self::Artist(page) => page.update(cx, |page, cx| page.filter(filter, cx)),
            Self::Albums(page) => page.update(cx, |page, cx| page.filter(filter, cx)),
            Self::Album(page) => page.update(cx, |page, cx| page.filter(filter, cx)),
            Self::Search(page) => page.update(cx, |page, cx| page.filter(filter, cx)),
            Self::Songs(page, _) => page.update(cx, |page, cx| page.filter(filter, cx)),
            Self::Genres(page) => page.update(cx, |page, cx| page.filter(filter, cx)),
            Self::Years(page) => page.update(cx, |page, cx| page.filter(filter, cx)),
            Self::Favorites(page) => page.update(cx, |page, cx| page.filter(filter, cx)),
            Self::Playlist(page) => page.update(cx, |page, cx| page.filter(filter, cx)),
        }
    }

    pub fn command(&self, command: Command, cx: &mut App) -> bool {
        match self {
            Self::Artists(_) | Self::Albums(_) | Self::Genres(_) | Self::Years(_) => false,
            Self::Artist(page) => page.update(cx, |page, cx| page.command(command, cx)),
            Self::Album(page) => page.update(cx, |page, cx| page.command(command, cx)),
            Self::Search(page) => page.update(cx, |page, cx| page.command(command, cx)),
            Self::Songs(page, _) => page.update(cx, |page, cx| page.command(command, cx)),
            Self::Favorites(page) => page.update(cx, |page, cx| page.command(command, cx)),
            Self::Playlist(page) => page.update(cx, |page, cx| page.command(command, cx)),
        }
    }

    pub fn view(&self, width: Pixels, cx: &mut App) -> Div {
        match self {
            Self::Artists(page) => page.update(cx, |page, cx| page.view(cx)),
            Self::Artist(page) => page.update(cx, |page, cx| page.view(width, cx)),
            Self::Albums(page) => page.update(cx, |page, cx| page.view(width, cx)),
            Self::Album(page) => page.update(cx, |page, cx| page.view(cx)),
            Self::Search(page) => page.update(cx, |page, cx| page.view(width, cx)),
            Self::Songs(page, _) => page.update(cx, |page, cx| page.view(cx)),
            Self::Genres(page) => page.update(cx, |page, cx| page.view(cx)),
            Self::Years(page) => page.update(cx, |page, cx| page.view(cx)),
            Self::Favorites(page) => page.update(cx, |page, cx| page.view(width, cx)),
            Self::Playlist(page) => page.update(cx, |page, cx| page.view(cx)),
        }
    }
}
