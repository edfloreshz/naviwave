use gpui_kit::SharedString;

use crate::{
    browse::{AlbumPage, Grid},
    search::SearchPage,
};

pub enum Page {
    Albums(Grid),
    Album(AlbumPage),
    Search(SearchPage),
}

pub struct Pages {
    root: (u64, Page),
    stack: Vec<(u64, Page)>,
    last_id: u64,
}

impl Page {
    pub fn title(&self) -> SharedString {
        match self {
            Self::Albums(grid) => grid.source.title().to_owned().into(),
            Self::Album(page) => page.album.name.clone().into(),
            Self::Search(_) => "Search results".into(),
        }
    }
}

impl Pages {
    pub fn new(root: Page) -> Self {
        Self {
            root: (0, root),
            stack: Vec::new(),
            last_id: 0,
        }
    }

    pub fn reset(&mut self, root: Page) -> u64 {
        self.last_id += 1;
        self.root = (self.last_id, root);
        self.stack.clear();
        self.last_id
    }

    pub fn push(&mut self, page: Page) -> u64 {
        self.last_id += 1;
        self.stack.push((self.last_id, page));
        self.last_id
    }

    pub fn pop(&mut self) {
        self.stack.pop();
    }

    pub fn keep(&mut self, depth: usize) {
        self.stack.truncate(depth);
    }

    pub fn root(&self) -> &Page {
        &self.root.1
    }

    pub fn is_root(&self) -> bool {
        self.stack.is_empty()
    }

    pub fn current(&self) -> (u64, &Page) {
        let (id, page) = self.stack.last().unwrap_or(&self.root);
        (*id, page)
    }

    pub fn previous(&self) -> Option<&Page> {
        match self.stack.len() {
            0 => None,
            1 => Some(&self.root.1),
            depth => Some(&self.stack[depth - 2].1),
        }
    }

    pub fn grid(&mut self, id: u64) -> Option<&mut Grid> {
        match self.get(id)? {
            Page::Albums(grid) => Some(grid),
            _ => None,
        }
    }

    pub fn album(&mut self, id: u64) -> Option<&mut AlbumPage> {
        match self.get(id)? {
            Page::Album(page) => Some(page),
            _ => None,
        }
    }

    pub fn search(&mut self) -> Option<(u64, &mut SearchPage)> {
        match self.stack.first_mut()? {
            (id, Page::Search(page)) => Some((*id, page)),
            _ => None,
        }
    }

    fn get(&mut self, id: u64) -> Option<&mut Page> {
        std::iter::once(&mut self.root)
            .chain(&mut self.stack)
            .find(|(page, _)| *page == id)
            .map(|(_, page)| page)
    }
}
