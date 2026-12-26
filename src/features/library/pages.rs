use gpui_kit::*;

use crate::features::{
    albums::{AlbumGrid, AlbumPage},
    search::SearchPage,
};

pub enum Page {
    Albums(Entity<AlbumGrid>),
    Album(Entity<AlbumPage>),
    Search(Entity<SearchPage>),
}

pub struct OpenPage {
    pub page: Page,
    pub _subscription: Option<Subscription>,
}

impl Page {
    pub fn id(&self) -> EntityId {
        match self {
            Self::Albums(page) => page.entity_id(),
            Self::Album(page) => page.entity_id(),
            Self::Search(page) => page.entity_id(),
        }
    }

    pub fn title(&self, cx: &App) -> SharedString {
        match self {
            Self::Albums(page) => page.read(cx).title().to_owned().into(),
            Self::Album(page) => page.read(cx).title().to_owned().into(),
            Self::Search(_) => "Search results".into(),
        }
    }

    pub fn view(&self, width: Pixels, cx: &mut App) -> Div {
        match self {
            Self::Albums(page) => page.update(cx, |page, cx| page.view(width, cx)),
            Self::Album(page) => page.update(cx, |page, cx| page.view(cx)),
            Self::Search(page) => page.update(cx, |page, cx| page.view(width, cx)),
        }
    }
}
