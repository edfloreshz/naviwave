mod pages;
mod shortcuts;
mod sidebar;

use gpui_kit::{
    assets::IconName,
    component::{
        Sizable as _,
        button::{Button, ButtonVariants as _},
        input::{InputEvent, InputState},
    },
    *,
};

use super::{
    albums::{AlbumGrid, AlbumPage, OpenAlbum},
    artists::{ArtistsPage, OpenArtist},
    catalog::{Catalog, PlaysChanged, Rejected, SavedCatalog},
    covers::Covers,
    favourites::{Favourites, FavouritesPage},
    playback::{Playback, PlaysReported, QUEUE_WIDTH, Status, VolumeChanged},
    playlists::{PlaylistPage, Playlists, PlaylistsEvent},
    search::{SearchEvent, SearchPage},
    songs::{OrderChanged, SongOrder, SongsPage},
};
use crate::{
    audio::Player,
    config::{Account, Config},
    store,
    subsonic::{Album, AlbumOrder, AlbumSource, Artist, Server, Subsonic},
    ui::MARGIN,
};
use pages::{OpenPage, Page};
use sidebar::SIDEBAR_WIDTH;

pub use pages::Section;
pub use sidebar::SECTIONS;

pub enum LibraryEvent {
    SignOut,
    Rejected(SharedString),
    Volume(f32),
    SongOrder(SongOrder),
}

pub struct Library {
    subsonic: Subsonic,
    account: Account,
    host: SharedString,
    catalog: Entity<Catalog>,
    covers: Entity<Covers>,
    favourites: Entity<Favourites>,
    playback: Entity<Playback>,
    playlists: Entity<Playlists>,
    search: Entity<InputState>,
    song_order: SongOrder,
    section: Option<Section>,
    root: OpenPage,
    stack: Vec<OpenPage>,
    focus: FocusHandle,
    menu: Option<Status>,
    _subscriptions: [Subscription; 7],
}

impl EventEmitter<LibraryEvent> for Library {}

impl Library {
    pub fn new(
        subsonic: Subsonic,
        player: Player,
        account: Account,
        saved: Option<SavedCatalog>,
        config: &Config,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let folder = account.cache_folder();
        let catalog = cx.new(|cx| Catalog::new(subsonic.clone(), folder.clone(), saved, cx));
        let covers = cx.new(|cx| Covers::new(subsonic.clone(), folder.clone(), cx));
        let playback = cx.new(|cx| {
            Playback::new(
                subsonic.clone(),
                covers.clone(),
                folder,
                player,
                config.volume.unwrap_or(1.),
                window,
                cx,
            )
        });
        let favourites = playback.read(cx).favourites().clone();
        let playlists = playback.read(cx).playlists().clone();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let subscriptions = [
            cx.subscribe_in(&search, window, |this, _, event, window, cx| match event {
                InputEvent::Change => this.search_changed(cx),
                InputEvent::PressEnter { .. } => this.focus.focus(window, cx),
                _ => {}
            }),
            cx.subscribe_in(
                &playlists,
                window,
                |this, _, event, window, cx| match event {
                    PlaylistsEvent::Created(id) => this.show_playlist(id, window, cx),
                    PlaylistsEvent::Deleted(id) if this.shown_playlist(cx) == Some(id) => {
                        this.show(Section::Albums(AlbumOrder::default()), window, cx);
                    }
                    _ => {}
                },
            ),
            cx.on_focus_lost(window, |this, window, cx| this.focus.focus(window, cx)),
            cx.subscribe(&catalog, |this, _, Rejected(error), cx| {
                this.covers.update(cx, |covers, cx| covers.clear(cx));
                cx.emit(LibraryEvent::Rejected(error.clone()));
            }),
            cx.subscribe(&playback, |this, _, _: &PlaysReported, cx| {
                this.catalog.update(cx, |_, cx| cx.emit(PlaysChanged));
            }),
            cx.subscribe(&playback, |this, _, OpenArtist(artist), cx| {
                this.open_artist(artist.clone(), cx);
            }),
            cx.subscribe(&playback, |_, _, VolumeChanged(volume), cx| {
                cx.emit(LibraryEvent::Volume(*volume));
            }),
        ];
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let order = AlbumOrder::default();
        let root = album_grid(
            AlbumSource::Library(order),
            &subsonic,
            &catalog,
            &covers,
            &favourites,
            cx,
        );

        Self {
            subsonic,
            host: Server::from_url(&account.url).host().into(),
            account,
            catalog,
            covers,
            favourites,
            playback,
            playlists,
            search,
            song_order: config.song_order,
            section: Some(Section::Albums(order)),
            root,
            stack: Vec::new(),
            focus,
            menu: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn show_error(&mut self, error: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.playback
            .update(cx, |playback, cx| playback.show_error(error, cx));
    }

    fn sign_out(&mut self, cx: &mut Context<Self>) {
        self.covers.update(cx, |covers, cx| covers.clear(cx));
        self.playback.update(cx, |playback, cx| playback.forget(cx));
        self.favourites
            .update(cx, |favourites, _| favourites.forget());
        self.playlists.update(cx, |playlists, _| playlists.forget());
        if let Some(folder) = self.account.cache_folder() {
            cx.background_spawn(async move { store::remove(&folder) })
                .detach();
        }
        cx.emit(LibraryEvent::SignOut);
    }

    fn show(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_search(window, cx);
        if self.section != Some(section) || self.stack.is_empty() {
            self.section = Some(section);
            self.root = match section {
                Section::Albums(order) => album_grid(
                    AlbumSource::Library(order),
                    &self.subsonic,
                    &self.catalog,
                    &self.covers,
                    &self.favourites,
                    cx,
                ),
                Section::Artists => self.artists_page(cx),
                Section::Songs => self.songs_page(cx),
                Section::Favourites => self.favourites_page(cx),
            };
        }
        self.stack.clear();
        cx.notify();
    }

    fn show_playlist(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_search(window, cx);
        if self.shown_playlist(cx).is_none_or(|shown| shown != id) {
            self.section = None;
            let page = cx.new(|_| {
                PlaylistPage::new(
                    id.to_owned(),
                    self.playlists.clone(),
                    self.covers.clone(),
                    self.playback.clone(),
                )
            });
            let subscription = cx.subscribe(&page, |this, _, OpenArtist(artist), cx| {
                this.open_artist(artist.clone(), cx);
            });
            self.root = OpenPage {
                page: Page::Playlist(page),
                _subscriptions: vec![subscription],
            };
        }
        self.stack.clear();
        cx.notify();
    }

    fn shown_playlist<'a>(&self, cx: &'a App) -> Option<&'a String> {
        match &self.root.page {
            Page::Playlist(page) => Some(page.read(cx).id()),
            _ => None,
        }
    }

    fn leave_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.focus.focus(window, cx);
    }

    fn artists_page(&self, cx: &mut Context<Self>) -> OpenPage {
        let page = cx.new(|cx| ArtistsPage::new(self.catalog.clone(), self.covers.clone(), cx));
        let subscription = cx.subscribe(&page, |this, _, OpenArtist(artist), cx| {
            this.open_artist(artist.clone(), cx);
        });
        OpenPage {
            page: Page::Artists(page),
            _subscriptions: vec![subscription],
        }
    }

    fn songs_page(&self, cx: &mut Context<Self>) -> OpenPage {
        let page = cx.new(|cx| {
            SongsPage::new(
                self.catalog.clone(),
                self.covers.clone(),
                self.playback.clone(),
                self.song_order,
                cx,
            )
        });
        let mut subscriptions = links(&page, cx);
        subscriptions.push(cx.subscribe(&page, |this, _, OrderChanged(order), cx| {
            this.song_order = *order;
            cx.emit(LibraryEvent::SongOrder(*order));
        }));
        OpenPage {
            page: Page::Songs(page),
            _subscriptions: subscriptions,
        }
    }

    fn favourites_page(&self, cx: &mut Context<Self>) -> OpenPage {
        let page = cx.new(|cx| {
            FavouritesPage::new(
                self.favourites.clone(),
                self.covers.clone(),
                self.playback.clone(),
                cx,
            )
        });
        OpenPage {
            page: Page::Favourites(page.clone()),
            _subscriptions: links(&page, cx),
        }
    }

    fn open_artist(&mut self, artist: Artist, cx: &mut Context<Self>) {
        if let Some(Page::Albums(page)) = self.stack.last().map(|open| &open.page)
            && page.read(cx).shows_artist(&artist)
        {
            return;
        }
        let source = AlbumSource::Artist(artist);
        let page = album_grid(
            source,
            &self.subsonic,
            &self.catalog,
            &self.covers,
            &self.favourites,
            cx,
        );
        self.stack.push(page);
        cx.notify();
    }

    fn open_album(&mut self, album: Album, cx: &mut Context<Self>) {
        let page = cx.new(|cx| {
            AlbumPage::new(
                album,
                self.subsonic.clone(),
                self.catalog.clone(),
                self.covers.clone(),
                self.playback.clone(),
                cx,
            )
        });
        let subscription = cx.subscribe(&page, |this, _, OpenArtist(artist), cx| {
            this.open_artist(artist.clone(), cx);
        });
        self.stack.push(OpenPage {
            page: Page::Album(page),
            _subscriptions: vec![subscription],
        });
        cx.notify();
    }

    fn search_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().trim().to_owned();
        let open = match self.stack.first().map(|open| &open.page) {
            Some(Page::Search(page)) => Some(page.clone()),
            _ => None,
        };
        cx.notify();
        if query.is_empty() {
            if open.is_some() {
                self.stack.clear();
            }
            return;
        }
        let page = match open {
            Some(page) => {
                self.stack.truncate(1);
                page
            }
            None => {
                self.stack.clear();
                self.open_search(cx)
            }
        };
        page.update(cx, |page, cx| page.search(query, cx));
    }

    fn open_search(&mut self, cx: &mut Context<Self>) -> Entity<SearchPage> {
        let page = cx.new(|cx| {
            SearchPage::new(
                self.catalog.clone(),
                self.covers.clone(),
                self.playback.clone(),
                cx,
            )
        });
        let subscription = cx.subscribe(&page, |this, _, event, cx| match event {
            SearchEvent::OpenAlbum(album) => this.open_album(album.clone(), cx),
            SearchEvent::OpenArtist(artist) => {
                this.open_artist(artist.clone(), cx);
            }
        });
        self.stack.push(OpenPage {
            page: Page::Search(page.clone()),
            _subscriptions: vec![subscription],
        });
        page
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        let searching =
            matches!(self.stack.last(), Some(open) if matches!(open.page, Page::Search(_)));
        if !searching {
            self.stack.pop();
            cx.notify();
        }
    }

    fn back_button(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (current, below) = self.stack.split_last()?;
        if matches!(current.page, Page::Search(_)) {
            return None;
        }
        let previous = below.last().unwrap_or(&self.root);
        Some(
            div().flex().px(MARGIN).pt_4().child(
                Button::new("back")
                    .icon(IconName::ArrowLeft)
                    .label(previous.page.title(cx))
                    .ghost()
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
            ),
        )
    }
}

impl Render for Library {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_menu(cx);
        let show_queue = self.playback.read(cx).shows_queue();
        let mut width = window.viewport_size().width - SIDEBAR_WIDTH;
        if show_queue {
            width -= QUEUE_WIDTH;
        }
        let page = &self.stack.last().unwrap_or(&self.root).page;
        let page_id = page.id();
        let page = page.view(width, cx);
        let queue = show_queue.then(|| {
            self.playback
                .update(cx, |playback, cx| playback.queue_panel(cx))
        });
        let bar = self.playback.update(cx, |playback, cx| playback.bar(cx));
        self.with_shortcuts(div(), cx)
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(cx))
                    .child(
                        div()
                            .id(("page", page_id))
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .children(self.back_button(cx))
                            .child(div().flex_1().min_h_0().child(page)),
                    )
                    .children(queue),
            )
            .child(bar)
    }
}

fn album_grid(
    source: AlbumSource,
    subsonic: &Subsonic,
    catalog: &Entity<Catalog>,
    covers: &Entity<Covers>,
    favourites: &Entity<Favourites>,
    cx: &mut Context<Library>,
) -> OpenPage {
    let page = cx.new(|cx| {
        AlbumGrid::new(
            source,
            subsonic.clone(),
            catalog.clone(),
            covers.clone(),
            favourites.clone(),
            cx,
        )
    });
    OpenPage {
        page: Page::Albums(page.clone()),
        _subscriptions: links(&page, cx),
    }
}

fn links<T>(page: &Entity<T>, cx: &mut Context<Library>) -> Vec<Subscription>
where
    T: EventEmitter<OpenAlbum> + EventEmitter<OpenArtist>,
{
    vec![
        cx.subscribe(page, |this, _, OpenAlbum(album), cx| {
            this.open_album(album.clone(), cx);
        }),
        cx.subscribe(page, |this, _, OpenArtist(artist), cx| {
            this.open_artist(artist.clone(), cx);
        }),
    ]
}
