mod content;
mod drop_menu;
mod header;
mod pages;
mod resize;
mod shortcuts;
mod sidebar;
mod sidebar_group;

use gpui_kit::{
    component::{
        ActiveTheme as _,
        input::{InputEvent, InputState},
        window_paddings,
    },
    *,
};

use super::{
    albums::{AlbumGrid, AlbumPage, OpenAlbum},
    artists::{ArtistPage, ArtistsPage, OpenArtist},
    catalog::{Catalog, Filter, PlaysChanged, Rejected, Synced},
    covers::Covers,
    downloads::covers_in,
    favorites::{Favorites, FavoritesPage},
    genres::{GenresPage, OpenGenre},
    playback::{AlbumStarted, GoToAlbum, Playback, PlaysReported, Status, VolumeChanged},
    playlists::{PlaylistPage, Playlists, PlaylistsEvent},
    search::{SearchEvent, SearchPage},
    settings::{Limit, Settings, SettingsEvent, SettingsView, SettingsWindow},
    songs::SongsPage,
    sorting::{Order, OrderChanged, Orders},
    tint::glow,
    updates::Updates,
    years::{OpenPeriod, YearsPage},
};
use crate::{
    accent,
    audio::Player,
    config::{Account, Config},
    glass,
    server::{Album, AlbumOrder, AlbumSource, Artist, Backend},
};
use content::{Content, follow};
use pages::{OpenPage, Page};
use resize::{Edge, Resize};

pub use pages::Section;
pub use resize::Panes;
pub use sidebar::SECTIONS;

pub enum LibraryEvent {
    Switch(Account),
    AddServer,
    SignOut(Account),
    Rejected(SharedString),
    Volume(f32),
    Orders(Orders),
    Panes(Panes),
}

pub struct Library {
    backend: Backend,
    account: Account,
    accounts: Vec<Account>,
    hidden: bool,
    catalog: Entity<Catalog>,
    covers: Entity<Covers>,
    favorites: Entity<Favorites>,
    playback: Entity<Playback>,
    playlists: Entity<Playlists>,
    updates: Entity<Updates>,
    search: Entity<InputState>,
    orders: Orders,
    panes: Panes,
    resizing: Option<Resize>,
    settings: Entity<Settings>,
    settings_window: SettingsWindow,
    cover_limit: Limit,
    section: Option<Section>,
    root: OpenPage,
    stack: Vec<OpenPage>,
    tint: Option<Hsla>,
    focus: FocusHandle,
    menu: Option<Status>,
    content: Entity<Content>,
    _subscriptions: [Subscription; 17],
}

impl EventEmitter<LibraryEvent> for Library {}

impl Library {
    pub fn new(
        catalog: Entity<Catalog>,
        player: Player,
        account: Account,
        settings: Entity<Settings>,
        config: &Config,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let folder = account.cache_folder();
        let backend = catalog.read(cx).backend().clone();
        let kept = account.downloads_folder().map(|folder| covers_in(&folder));
        let cover_limit = settings.read(cx).cover_limit;
        let covers =
            cx.new(|cx| Covers::new(backend.clone(), folder, kept, cover_limit.bytes(), cx));
        player.set_volume(config.volume.unwrap_or(1.));
        let playback = cx.new(|cx| {
            Playback::new(
                catalog.clone(),
                covers.clone(),
                &account,
                player,
                settings.clone(),
                window,
                cx,
            )
        });
        let favorites = playback.read(cx).favorites().clone();
        let playlists = playback.read(cx).playlists().clone();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let updates = Updates::shared(cx);
        let subscriptions = [
            cx.subscribe_in(&search, window, |this, _, event, window, cx| match event {
                InputEvent::Change => this.search_changed(window, cx),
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
            cx.on_focus_lost(window, |this, window, cx| {
                if !this.hidden {
                    this.focus.focus(window, cx);
                }
            }),
            cx.subscribe(&catalog, |this, _, Rejected(error), cx| {
                this.covers.update(cx, |covers, cx| covers.clear(cx));
                cx.emit(LibraryEvent::Rejected(error.clone()));
            }),
            cx.subscribe(&catalog, |this, _, _: &Synced, cx| this.prefetch_covers(cx)),
            cx.subscribe(&playback, |this, _, _: &PlaysReported, cx| {
                this.catalog.update(cx, |catalog, cx| {
                    catalog.count_plays(cx);
                    cx.emit(PlaysChanged);
                });
            }),
            cx.subscribe_in(
                &playback,
                window,
                |this, _, OpenArtist(artist), window, cx| {
                    this.open_artist(artist.clone(), window, cx);
                },
            ),
            cx.subscribe_in(&playback, window, |this, _, GoToAlbum(id), window, cx| {
                this.collapse_lyrics(cx);
                if let Some(album) = this.catalog.read(cx).album(id)
                    && !matches!(
                        &this.current().page,
                        Page::Album(page) if page.read(cx).shows(&album)
                    )
                {
                    this.open_album(album, window, cx);
                }
            }),
            cx.subscribe(&playback, |this, _, AlbumStarted(album), cx| {
                this.catalog
                    .update(cx, |catalog, cx| catalog.start_album(album.clone(), cx));
            }),
            cx.subscribe(&playback, |_, _, VolumeChanged(volume), cx| {
                cx.emit(LibraryEvent::Volume(*volume));
            }),
            cx.observe(&settings, |this, settings, cx| {
                let limit = settings.read(cx).cover_limit;
                if std::mem::replace(&mut this.cover_limit, limit) != limit {
                    this.prefetch_covers(cx);
                }
                cx.notify();
            }),
            cx.observe(&updates, |_, _, cx| cx.notify()),
            cx.observe(&playback, |_, _, cx| cx.notify()),
            cx.observe(&favorites, |_, _, cx| cx.notify()),
            cx.observe(&covers, |this, _, cx| this.follow_artwork(cx)),
            cx.observe_self(|this, cx| {
                this.update_menu(cx);
                this.follow_artwork(cx);
            }),
            cx.on_release(|this, cx| {
                this.settings_window.close(cx);
                this.playback
                    .update(cx, |playback, cx| playback.close_mini_player(cx));
                accent::follow(None, cx);
            }),
        ];
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let order = AlbumOrder::default();
        let root = album_grid(
            AlbumSource::Library(order),
            &covers,
            &playback,
            config.orders,
            window,
            cx,
        );

        let library = cx.entity();
        let downloads = playback.read(cx).downloads().clone();
        let percents = downloads.read(cx).percents().clone();
        let content = cx.new(|cx| {
            let followed = vec![
                follow(&catalog, cx),
                follow(&covers, cx),
                follow(&playlists, cx),
                follow(&downloads, cx),
                follow(&percents, cx),
                follow(&search, cx),
            ];
            Content::new(&library, followed, cx)
        });

        let mut this = Self {
            backend,
            account,
            accounts: config.accounts.clone(),
            hidden: false,
            catalog,
            covers,
            favorites,
            playback,
            playlists,
            updates,
            search,
            orders: config.orders,
            panes: config.panes,
            resizing: None,
            settings,
            settings_window: SettingsWindow::default(),
            cover_limit,
            section: Some(Section::Albums(order)),
            root,
            stack: Vec::new(),
            tint: None,
            focus,
            menu: None,
            content,
            _subscriptions: subscriptions,
        };
        this.prefetch_covers(cx);
        let start = this.settings.read(cx).start_page;
        if this.section != Some(start) {
            this.show(start, window, cx);
        }
        this.update_menu(cx);
        this.follow_artwork(cx);
        this
    }

    fn prefetch_covers(&mut self, cx: &mut Context<Self>) {
        let ids = self.catalog.read(cx).cover_ids();
        self.covers
            .update(cx, |covers, cx| covers.prefetch(ids, cx));
    }

    pub fn show_error(&mut self, error: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.playback
            .update(cx, |playback, cx| playback.show_error(error, cx));
    }

    fn sign_out(&mut self, cx: &mut Context<Self>) {
        self.covers.update(cx, |covers, cx| covers.clear(cx));
        self.playback.update(cx, |playback, cx| playback.forget(cx));
        self.favorites.update(cx, |favorites, _| favorites.forget());
        self.playlists.update(cx, |playlists, _| playlists.forget());
        cx.emit(LibraryEvent::SignOut(self.account.clone()));
    }

    fn sign_out_of(&mut self, account: &Account, cx: &mut Context<Self>) {
        if *account == self.account {
            return self.sign_out(cx);
        }
        self.accounts.retain(|other| other != account);
        cx.emit(LibraryEvent::SignOut(account.clone()));
        cx.notify();
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.hidden = true;
        accent::follow(None, cx);
        self.settings_window.close(cx);
        self.playback
            .update(cx, |playback, cx| playback.close_mini_player(cx));
    }

    pub fn resume(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hidden = false;
        self.menu = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn collapse_lyrics(&self, cx: &mut Context<Self>) {
        self.playback
            .update(cx, |playback, cx| playback.collapse_lyrics(cx));
    }

    fn show(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_search(window, cx);
        if self.section != Some(section) || self.stack.is_empty() {
            self.section = Some(section);
            self.root = match section {
                Section::Albums(order) => album_grid(
                    AlbumSource::Library(order),
                    &self.covers,
                    &self.playback,
                    self.orders,
                    window,
                    cx,
                ),
                Section::Artists => self.artists_page(window, cx),
                Section::Songs | Section::Downloads => self.songs_page(section, window, cx),
                Section::Genres => self.genres_page(window, cx),
                Section::Years => self.years_page(window, cx),
                Section::Favorites => self.favorites_page(window, cx),
            };
        }
        self.stack.clear();
        cx.notify();
    }

    fn show_playlist(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_search(window, cx);
        if self.shown_playlist(cx).is_none_or(|shown| shown != id) {
            self.section = None;
            let page = cx.new(|cx| {
                PlaylistPage::new(
                    id.to_owned(),
                    self.playlists.clone(),
                    self.covers.clone(),
                    self.playback.clone(),
                    cx,
                )
            });
            let subscription =
                cx.subscribe_in(&page, window, |this, _, OpenArtist(artist), window, cx| {
                    this.open_artist(artist.clone(), window, cx);
                });
            self.root = OpenPage::new(Page::Playlist(page), vec![subscription], window, cx);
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
        self.collapse_lyrics(cx);
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.focus.focus(window, cx);
    }

    fn artists_page(&self, window: &mut Window, cx: &mut Context<Self>) -> OpenPage {
        let page = cx.new(|cx| {
            ArtistsPage::new(
                self.catalog.clone(),
                self.covers.clone(),
                self.playback.clone(),
                self.orders.artists,
                cx,
            )
        });
        let subscription =
            cx.subscribe_in(&page, window, |this, _, OpenArtist(artist), window, cx| {
                this.open_artist(artist.clone(), window, cx);
            });
        let ordered = remember(&page, |orders| &mut orders.artists, cx);
        OpenPage::new(Page::Artists(page), vec![subscription, ordered], window, cx)
    }

    fn songs_page(
        &self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> OpenPage {
        let downloaded = section == Section::Downloads;
        let place: fn(&mut Orders) -> &mut Order = match downloaded {
            true => |orders| &mut orders.downloads,
            false => |orders| &mut orders.songs,
        };
        let order = *place(&mut self.orders.clone());
        let page = cx.new(|cx| {
            SongsPage::new(
                self.catalog.clone(),
                self.covers.clone(),
                self.playback.clone(),
                order,
                downloaded,
                cx,
            )
        });
        let mut subscriptions = links(&page, window, cx);
        subscriptions.push(remember(&page, place, cx));
        OpenPage::new(Page::Songs(page, section), subscriptions, window, cx)
    }

    fn genres_page(&self, window: &mut Window, cx: &mut Context<Self>) -> OpenPage {
        let page = cx.new(|cx| {
            GenresPage::new(
                self.catalog.clone(),
                self.covers.clone(),
                self.playback.clone(),
                self.orders.genres,
                cx,
            )
        });
        let subscription =
            cx.subscribe_in(&page, window, |this, _, OpenGenre(genre), window, cx| {
                let page = album_grid(
                    AlbumSource::Genre(genre.clone()),
                    &this.covers,
                    &this.playback,
                    this.orders,
                    window,
                    cx,
                );
                this.stack.push(page);
                cx.notify();
            });
        let ordered = remember(&page, |orders| &mut orders.genres, cx);
        OpenPage::new(Page::Genres(page), vec![subscription, ordered], window, cx)
    }

    fn years_page(&self, window: &mut Window, cx: &mut Context<Self>) -> OpenPage {
        let page = cx.new(|cx| {
            YearsPage::new(
                self.catalog.clone(),
                self.covers.clone(),
                self.playback.clone(),
                self.orders.years,
                cx,
            )
        });
        let subscription =
            cx.subscribe_in(&page, window, |this, _, OpenPeriod(period), window, cx| {
                let page = album_grid(
                    AlbumSource::Period(*period),
                    &this.covers,
                    &this.playback,
                    this.orders,
                    window,
                    cx,
                );
                this.stack.push(page);
                cx.notify();
            });
        let ordered = remember(&page, |orders| &mut orders.years, cx);
        OpenPage::new(Page::Years(page), vec![subscription, ordered], window, cx)
    }

    fn favorites_page(&self, window: &mut Window, cx: &mut Context<Self>) -> OpenPage {
        let page = cx.new(|cx| {
            FavoritesPage::new(
                self.favorites.clone(),
                self.covers.clone(),
                self.playback.clone(),
                self.orders.favorites,
                cx,
            )
        });
        let mut subscriptions = links(&page, window, cx);
        subscriptions.push(remember(&page, |orders| &mut orders.favorites, cx));
        OpenPage::new(Page::Favorites(page), subscriptions, window, cx)
    }

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        let view = cx.new(|cx| {
            SettingsView::new(
                self.settings.clone(),
                self.account.clone(),
                self.accounts.clone(),
                self.catalog.clone(),
                self.covers.clone(),
                self.playback.read(cx).downloads().clone(),
                cx,
            )
        });
        if !self
            .settings_window
            .show(&view, |this: &mut Self| &mut this.settings_window, cx)
        {
            return;
        }
        cx.subscribe(&view, |this, _, event, cx| match event {
            SettingsEvent::Equalizer(equalizer) => {
                this.playback
                    .update(cx, |playback, _| playback.set_equalizer(*equalizer));
            }
            SettingsEvent::Switch(account) => cx.emit(LibraryEvent::Switch(account.clone())),
            SettingsEvent::AddServer => cx.emit(LibraryEvent::AddServer),
            SettingsEvent::SignOut(account) => this.sign_out_of(account, cx),
        })
        .detach();
    }

    fn open_artist(&mut self, artist: Artist, window: &mut Window, cx: &mut Context<Self>) {
        self.collapse_lyrics(cx);
        if let Some(Page::Artist(page)) = self.stack.last().map(|open| &open.page)
            && page.read(cx).shows(&artist)
        {
            return;
        }
        let page = cx.new(|cx| {
            ArtistPage::new(
                artist,
                self.catalog.clone(),
                self.covers.clone(),
                self.playback.clone(),
                self.orders.artist_albums,
                cx,
            )
        });
        let mut subscriptions = links(&page, window, cx);
        subscriptions.push(remember(&page, |orders| &mut orders.artist_albums, cx));
        self.stack
            .push(OpenPage::new(Page::Artist(page), subscriptions, window, cx));
        cx.notify();
    }

    fn open_album(&mut self, album: Album, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.new(|cx| {
            AlbumPage::new(
                album,
                self.backend.clone(),
                self.catalog.clone(),
                self.covers.clone(),
                self.playback.clone(),
                cx,
            )
        });
        let subscription =
            cx.subscribe_in(&page, window, |this, _, OpenArtist(artist), window, cx| {
                this.open_artist(artist.clone(), window, cx);
            });
        self.stack.push(OpenPage::new(
            Page::Album(page),
            vec![subscription],
            window,
            cx,
        ));
        cx.notify();
    }

    fn search_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                let filter = self.current().filter.clone();
                filter.update(cx, |filter, cx| filter.set_value("", window, cx));
                page.update(cx, |page, cx| page.filter(Filter::default(), cx));
                page
            }
            None => {
                self.stack.clear();
                self.open_search(window, cx)
            }
        };
        page.update(cx, |page, cx| page.search(query, cx));
    }

    fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<SearchPage> {
        let page = cx.new(|cx| {
            SearchPage::new(
                self.catalog.clone(),
                self.covers.clone(),
                self.playback.clone(),
                cx,
            )
        });
        let subscription =
            cx.subscribe_in(&page, window, |this, _, event, window, cx| match event {
                SearchEvent::Album(album) => this.open_album(album.clone(), window, cx),
                SearchEvent::Artist(artist) => {
                    this.open_artist(artist.clone(), window, cx);
                }
                SearchEvent::Playlist(id) => this.show_playlist(id, window, cx),
            });
        self.stack.push(OpenPage::new(
            Page::Search(page.clone()),
            vec![subscription],
            window,
            cx,
        ));
        page
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        if self.playback.read(cx).is_expanded() {
            return self.collapse_lyrics(cx);
        }
        let searching =
            matches!(self.stack.last(), Some(open) if matches!(open.page, Page::Search(_)));
        if !searching {
            self.stack.pop();
            cx.notify();
        }
    }

    fn follow_artwork(&mut self, cx: &mut Context<Self>) {
        if self.hidden {
            return;
        }
        let tint = self.current().page.artwork(cx).and_then(|artwork| {
            let found = self
                .covers
                .update(cx, |covers, cx| covers.tint(&artwork, cx));
            found.unwrap_or(self.tint)
        });
        if self.tint != tint {
            self.tint = tint;
            cx.notify();
        }
        let adapts = self.settings.read(cx).adaptive_accent;
        accent::follow(tint.filter(|_| adapts), cx);
    }

    fn current(&self) -> &OpenPage {
        self.stack.last().unwrap_or(&self.root)
    }

    fn content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let frame = window_paddings(window);
        let sidebar_width = self.sidebar_width(window, cx);
        let panel_width = self.panel_width(window);
        let mut width = window.viewport_size().width - frame.left - frame.right - sidebar_width;
        if self.playback.read(cx).shows_panel() {
            width -= panel_width;
        }
        let page = &self.current().page;
        let page_id = page.id();
        let page = page.view(width, cx);
        let panel = self.playback.update(cx, |playback, cx| {
            playback.side_panel(panel_width, window, cx)
        });
        let glow = self.tint.map(|tint| glow(tint, cx));
        let background = cx.theme().background;
        let glass = glass::tint(cx.theme().sidebar, window);
        div()
            .flex()
            .size_full()
            .child(self.sidebar(sidebar_width, window, cx))
            .child(
                div()
                    .id(("page", page_id))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .relative()
                    .bg(background)
                    .children(glow)
                    .child(self.header(width, window, cx))
                    .children(self.banner(cx))
                    .child(div().flex_1().min_h_0().child(page)),
            )
            .children(panel.map(|panel| {
                panel
                    .bg(glass)
                    .relative()
                    .child(self.grip(Edge::Panel, panel_width, cx))
            }))
    }
}

impl Render for Library {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.playback.read(cx).is_expanded() {
            let lyrics = self
                .playback
                .update(cx, |playback, cx| playback.lyrics_view(window, cx));
            return self
                .with_shortcuts(div(), cx)
                .size_full()
                .child(lyrics.bg(glass::tint(cx.theme().sidebar, window)));
        }
        let artwork = self.artwork_size();
        let bar = self
            .playback
            .update(cx, |playback, cx| playback.bar(artwork, cx));
        let room = StyleRefinement::default().flex_1().w_full().min_h_0();
        // GPUI leaves cached views out of the accessibility tree.
        let content = match window.is_a11y_active() {
            true => div()
                .flex_1()
                .w_full()
                .min_h_0()
                .child(self.content.clone())
                .into_any_element(),
            false => self.content.clone().cached(room).into_any_element(),
        };
        self.with_shortcuts(div(), cx)
            .flex()
            .flex_col()
            .size_full()
            .on_drag_move(cx.listener(Self::resize))
            .capture_any_mouse_up(cx.listener(|this, _, _, cx| this.finish_resize(cx)))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.finish_resize(cx)),
            )
            .child(content)
            .child(bar.bg(cx.theme().background).relative().child(self.grip(
                Edge::Player,
                artwork,
                cx,
            )))
    }
}

fn album_grid(
    source: AlbumSource,
    covers: &Entity<Covers>,
    playback: &Entity<Playback>,
    orders: Orders,
    window: &mut Window,
    cx: &mut Context<Library>,
) -> OpenPage {
    let (order, place): (Order, fn(&mut Orders) -> &mut Order) = match source {
        AlbumSource::Genre(_) => (orders.genre_albums, |orders| &mut orders.genre_albums),
        AlbumSource::Period(_) => (orders.year_albums, |orders| &mut orders.year_albums),
        AlbumSource::Library(_) => (orders.albums, |orders| &mut orders.albums),
    };
    let catalog = playback.read(cx).catalog().clone();
    let page = cx.new(|cx| {
        AlbumGrid::new(
            source,
            catalog.read(cx).backend().clone(),
            catalog,
            covers.clone(),
            playback.clone(),
            order,
            cx,
        )
    });
    let mut subscriptions = links(&page, window, cx);
    subscriptions.push(remember(&page, place, cx));
    OpenPage::new(Page::Albums(page), subscriptions, window, cx)
}

fn remember<T: EventEmitter<OrderChanged>>(
    page: &Entity<T>,
    place: fn(&mut Orders) -> &mut Order,
    cx: &mut Context<Library>,
) -> Subscription {
    cx.subscribe(page, move |this, _, OrderChanged(order), cx| {
        *place(&mut this.orders) = *order;
        cx.emit(LibraryEvent::Orders(this.orders));
    })
}

fn links<T>(page: &Entity<T>, window: &mut Window, cx: &mut Context<Library>) -> Vec<Subscription>
where
    T: EventEmitter<OpenAlbum> + EventEmitter<OpenArtist>,
{
    vec![
        cx.subscribe_in(page, window, |this, _, OpenAlbum(album), window, cx| {
            this.open_album(album.clone(), window, cx);
        }),
        cx.subscribe_in(page, window, |this, _, OpenArtist(artist), window, cx| {
            this.open_artist(artist.clone(), window, cx);
        }),
    ]
}
