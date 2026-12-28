use gpui_kit::*;

use crate::features::{
    albums::{AlbumGrid, AlbumPage},
    artists::ArtistsPage,
    favourites::FavouritesPage,
    playlists::PlaylistPage,
    search::SearchPage,
    songs::SongsPage,
};
use crate::subsonic::AlbumOrder;

pub enum Page {
    Artists(Entity<ArtistsPage>),
    Albums(Entity<AlbumGrid>),
    Album(Entity<AlbumPage>),
    Search(Entity<SearchPage>),
    Songs(Entity<SongsPage>),
    Favourites(Entity<FavouritesPage>),
    Playlist(Entity<PlaylistPage>),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Section {
    Albums(AlbumOrder),
    Artists,
    Songs,
    Favourites,
}

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Self::Albums(order) => order.title(),
            Self::Artists => "Artists",
            Self::Songs => "Songs",
            Self::Favourites => "Favourites",
        }
    }
}

pub struct OpenPage {
    pub page: Page,
    pub _subscriptions: Vec<Subscription>,
}

impl Page {
    pub fn id(&self) -> EntityId {
        match self {
            Self::Artists(page) => page.entity_id(),
            Self::Albums(page) => page.entity_id(),
            Self::Album(page) => page.entity_id(),
            Self::Search(page) => page.entity_id(),
            Self::Songs(page) => page.entity_id(),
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
            Self::Songs(_) => Section::Songs.title().into(),
            Self::Favourites(_) => Section::Favourites.title().into(),
            Self::Playlist(page) => page.read(cx).title(cx),
        }
    }

    pub fn view(&self, width: Pixels, cx: &mut App) -> Div {
        match self {
            Self::Artists(page) => page.update(cx, |page, cx| page.view(cx)),
            Self::Albums(page) => page.update(cx, |page, cx| page.view(width, cx)),
            Self::Album(page) => page.update(cx, |page, cx| page.view(cx)),
            Self::Search(page) => page.update(cx, |page, cx| page.view(width, cx)),
            Self::Songs(page) => page.update(cx, |page, cx| page.view(cx)),
            Self::Favourites(page) => page.update(cx, |page, cx| page.view(width, cx)),
            Self::Playlist(page) => page.update(cx, |page, cx| page.view(cx)),
        }
    }
}
