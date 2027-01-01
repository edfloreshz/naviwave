use anyhow::Result;
use gpui_kit::{
    component::{
        ActiveTheme as _,
        button::{Button, ButtonVariants as _},
        menu::DropdownMenu as _,
    },
    prelude::FluentBuilder as _,
    *,
};

use crate::{
    accent,
    audio::Player,
    config::{Account, Config},
    features::{
        catalog::{Catalog, SavedCatalog},
        library::{Library, LibraryEvent},
        servers::server_items,
        settings::Settings,
        updates::{Updates, VersionSkipped},
        welcome::{Connected, Welcome, WelcomeEvent},
    },
    menu,
    server::Backend,
    store,
    titlebar::{CONTROLS_INSET, HEADER_HEIGHT, Side, window_controls, window_handle},
    ui::{MARGIN, MenuButton as _},
};

enum Screen {
    Starting,
    Connecting,
    Failed(SharedString),
    Welcome {
        view: Entity<Welcome>,
        behind: Option<OpenLibrary>,
        _subscription: Subscription,
    },
    Library(OpenLibrary),
}

struct OpenLibrary {
    view: Entity<Library>,
    account: Account,
    rejected: Option<SharedString>,
    _subscription: Subscription,
}

pub struct Shell {
    config: Config,
    settings: Entity<Settings>,
    screen: Screen,
    attempt: usize,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (config, read) = Config::load();
        let settings = cx.new(|_| config.settings.clone());
        let updates = cx.new(|cx| {
            let skipped = config.skipped_version.clone();
            Updates::new(config.settings.check_updates, skipped, cx)
        });
        cx.subscribe(&updates, |this, _, VersionSkipped(version), cx| {
            this.config.skipped_version = Some(version.clone());
            this.save(cx);
        })
        .detach();
        Updates::share(updates, cx);
        let mut this = Self {
            config,
            settings,
            screen: Screen::Starting,
            attempt: 0,
        };
        cx.observe_in(&this.settings, window, |this, settings, window, cx| {
            this.config.settings = settings.read(cx).clone();
            let automatic = this.config.settings.check_updates;
            Updates::shared(cx).update(cx, |updates, cx| updates.set_automatic(automatic, cx));
            this.config.settings.appearance.apply(window, cx);
            this.save(cx);
        })
        .detach();
        this.config.settings.appearance.apply(window, cx);
        cx.observe_window_appearance(window, |this, window, cx| {
            this.config.settings.appearance.apply(window, cx);
        })
        .detach();
        cx.observe_global_in::<accent::Artwork>(window, |this, window, cx| {
            this.config.settings.appearance.apply(window, cx);
        })
        .detach();
        let mut changes = accent::changes();
        cx.spawn_in(window, async move |this, cx| {
            while changes.recv().await.is_some() {
                let applied = this.update_in(cx, |this, window, cx| {
                    this.config.settings.appearance.apply(window, cx);
                });
                if applied.is_err() {
                    break;
                }
            }
        })
        .detach();
        match this.config.account.clone() {
            Some(account) => this.reconnect(account, window, cx),
            None => {
                let error = read.err().map(|error| error.to_string().into());
                this.welcome(None, error, window, cx);
            }
        }
        this
    }

    fn welcome(
        &mut self,
        account: Option<Account>,
        error: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.new(|cx| Welcome::new(false, account, error, window, cx));
        self.show_welcome(view, None, window, cx);
    }

    fn add_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let library = match std::mem::replace(&mut self.screen, Screen::Starting) {
            Screen::Library(library) => library,
            other => {
                self.screen = other;
                return;
            }
        };
        library.view.update(cx, |view, cx| view.hide(cx));
        let view = cx.new(|cx| Welcome::new(true, None, None, window, cx));
        self.show_welcome(view, Some(library), window, cx);
    }

    fn show_welcome(
        &mut self,
        view: Entity<Welcome>,
        behind: Option<OpenLibrary>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let subscription =
            cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
                WelcomeEvent::Connected(connected) => this.connected(connected, window, cx),
                WelcomeEvent::Cancelled => this.resume(window, cx),
            });
        self.attempt += 1;
        self.screen = Screen::Welcome {
            view,
            behind,
            _subscription: subscription,
        };
        menu::show(Default::default(), cx);
        cx.notify();
    }

    fn resume(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Screen::Welcome { behind, .. } = &mut self.screen
            && let Some(library) = behind.take()
        {
            library.view.update(cx, |view, cx| view.resume(window, cx));
            self.screen = Screen::Library(library);
            self.check_rejected(window, cx);
            cx.notify();
        }
    }

    fn rejected(
        &mut self,
        account: &Account,
        error: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let library = match &mut self.screen {
            Screen::Library(library) => Some(library),
            Screen::Welcome { behind, .. } => behind.as_mut(),
            _ => None,
        };
        if let Some(library) = library.filter(|library| library.account == *account) {
            library.rejected = Some(error);
            self.check_rejected(window, cx);
        }
    }

    fn check_rejected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Screen::Library(library) = &self.screen
            && self.config.account.as_ref() == Some(&library.account)
            && let Some(error) = library.rejected.clone()
        {
            self.welcome(Some(library.account.clone()), Some(error), window, cx);
        }
    }

    fn switch(&mut self, account: Account, window: &mut Window, cx: &mut Context<Self>) {
        let open = matches!(&self.screen, Screen::Library(library) if library.account == account);
        if open && self.config.account.as_ref() == Some(&account) {
            return;
        }
        self.config.select(account.clone());
        self.save(cx);
        if open {
            self.attempt += 1;
            self.check_rejected(window, cx);
        } else {
            self.reconnect(account, window, cx);
        }
    }

    fn reconnect(&mut self, account: Account, window: &mut Window, cx: &mut Context<Self>) {
        let stays = matches!(
            &self.screen,
            Screen::Library(library) if self.config.accounts.contains(&library.account)
        );
        if !stays {
            self.screen = Screen::Starting;
            cx.notify();
        }
        self.attempt += 1;
        let attempt = self.attempt;
        let start = cx.background_spawn({
            let account = account.clone();
            async move {
                let folder = account.cache_folder();
                let saved = folder.and_then(|folder| SavedCatalog::load(&folder));
                (account.password(), saved)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let (password, saved) = start.await;
            let password = match password {
                Ok(Some(password)) => password,
                missing => {
                    let error = missing.err().map(|error| error.to_string().into());
                    return this.update_in(cx, |this, window, cx| {
                        if this.attempt == attempt {
                            this.welcome(Some(account), error, window, cx);
                        }
                    });
                }
            };
            let backend = if saved.is_some() {
                Backend::new(&account, &password)
            } else {
                this.update(cx, |this, cx| {
                    if this.attempt == attempt {
                        this.screen = Screen::Connecting;
                        cx.notify();
                    }
                })?;
                Backend::connect(&account, &password).await
            };
            this.update_in(cx, |this, window, cx| match backend {
                _ if this.attempt != attempt => {}
                Ok(backend) => this.replace(account, backend, saved, window, cx),
                Err(error) => {
                    this.screen = Screen::Failed(error.to_string().into());
                    cx.notify();
                }
            })
        })
        .detach_and_log_err(cx);
    }

    fn connected(&mut self, connected: &Connected, window: &mut Window, cx: &mut Context<Self>) {
        let Connected {
            backend,
            account,
            password,
        } = connected;
        self.config.select(account.clone());
        let config = self.config.save();
        let saved = cx.background_spawn({
            let (account, password) = (account.clone(), password.clone());
            async move {
                config.await?;
                account.set_password(&password)
            }
        });
        let same = matches!(
            &self.screen,
            Screen::Welcome { behind: Some(library), .. }
                if library.account == *account && library.rejected.is_none()
        );
        if same {
            self.resume(window, cx);
        } else {
            self.replace(account.clone(), backend.clone(), None, window, cx);
        }
        cx.spawn(async move |this, cx| {
            let Err(error) = saved.await else {
                return Ok(());
            };
            this.update(cx, |this, cx| {
                if let Screen::Library(library) = &this.screen {
                    library.view.update(cx, |library, cx| {
                        library.show_error(format!("Your sign-in wasn't saved: {error}"), cx);
                    });
                }
            })
        })
        .detach_and_log_err(cx);
    }

    fn save(&self, cx: &mut Context<Self>) {
        cx.background_spawn(self.config.save())
            .detach_and_log_err(cx);
    }

    fn sign_out(&mut self, account: &Account, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.config.account.as_ref() == Some(account);
        self.config.remove(account);
        self.save(cx);
        let forgotten = account.clone();
        cx.background_spawn(async move {
            if let Some(folder) = forgotten.cache_folder() {
                store::remove(&folder).ok();
            }
            forgotten.forget_password()
        })
        .detach_and_log_err(cx);
        if current {
            match self.config.account.clone() {
                Some(next) => self.reconnect(next, window, cx),
                None => self.welcome(Some(account.clone()), None, window, cx),
            }
        }
    }

    fn replace(
        &mut self,
        account: Account,
        backend: Backend,
        saved: Option<SavedCatalog>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.screen = Screen::Starting;
        self.attempt += 1;
        let attempt = self.attempt;
        let output = self.config.settings.output.clone();
        let player = cx.background_spawn(async move { Player::open(output.as_ref()) });
        cx.spawn_in(window, async move |this, cx| {
            let player = player.await;
            this.update_in(cx, |this, window, cx| {
                if this.attempt == attempt {
                    this.open(account, backend, saved, player, window, cx);
                }
            })
        })
        .detach_and_log_err(cx);
    }

    fn open(
        &mut self,
        account: Account,
        backend: Backend,
        saved: Option<SavedCatalog>,
        player: Result<Player>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.screen = match player {
            Ok(player) => {
                let view = cx.new(|cx| {
                    let account = account.clone();
                    let folder = account.cache_folder();
                    let catalog = cx.new(|cx| Catalog::new(backend, folder, saved, cx));
                    let (settings, config) = (self.settings.clone(), &self.config);
                    Library::new(catalog, player, account, settings, config, window, cx)
                });
                let owner = account.clone();
                let subscription = cx.subscribe_in(
                    &view,
                    window,
                    move |this, _, event, window, cx| match event {
                        LibraryEvent::Switch(account) => this.switch(account.clone(), window, cx),
                        LibraryEvent::AddServer => this.add_server(window, cx),
                        LibraryEvent::SignOut(account) => this.sign_out(account, window, cx),
                        LibraryEvent::Rejected(error) => {
                            this.rejected(&owner, error.clone(), window, cx);
                        }
                        LibraryEvent::Orders(orders) => {
                            this.config.orders = *orders;
                            this.save(cx);
                        }
                        LibraryEvent::Panes(panes) => {
                            this.config.panes = *panes;
                            this.save(cx);
                        }
                        LibraryEvent::Volume(volume) => {
                            this.config.volume = Some(*volume);
                            this.save(cx);
                        }
                    },
                );
                Screen::Library(OpenLibrary {
                    view,
                    account,
                    rejected: None,
                    _subscription: subscription,
                })
            }
            Err(error) => Screen::Failed(format!("Couldn't open audio output: {error}").into()),
        };
        cx.notify();
    }

    fn failed(&self, error: SharedString, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .size_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .child(error)
                    .children(self.config.account.as_ref().map(|account| {
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(account.host())
                    })),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("change")
                            .label("Sign in again")
                            .on_click(cx.listener(|this, _, window, cx| {
                                let account = this.config.account.clone();
                                this.welcome(account, None, window, cx);
                            })),
                    )
                    .child(Button::new("retry").label("Try again").primary().on_click(
                        cx.listener(|this, _, window, cx| {
                            if let Some(account) = this.config.account.clone() {
                                this.reconnect(account, window, cx);
                            }
                        }),
                    )),
            )
    }

    fn other_servers(&self, cx: &mut Context<Self>) -> Option<Div> {
        let stuck = match &self.screen {
            Screen::Connecting | Screen::Failed(_) => true,
            Screen::Welcome { behind, .. } => behind.is_none(),
            Screen::Starting | Screen::Library(_) => false,
        };
        let current = self.config.account.as_ref();
        let others = self.config.accounts.iter();
        let others: Vec<_> = others
            .filter(|account| Some(*account) != current)
            .cloned()
            .collect();
        if !stuck || others.is_empty() {
            return None;
        }
        let shell = cx.entity();
        let button = Button::new("other-servers")
            .label("Use another server")
            .ghost()
            .dropdown_caret(true)
            .opens_menu()
            .dropdown_menu_with_anchor(Anchor::BottomCenter, move |menu, _, _| {
                let shell = shell.clone();
                server_items(menu, &others, None, move |account, window, cx| {
                    shell.update(cx, |shell, cx| shell.switch(account.clone(), window, cx));
                })
            });
        Some(
            div()
                .absolute()
                .bottom(MARGIN)
                .w_full()
                .flex()
                .justify_center()
                .child(button),
        )
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let screen = match &self.screen {
            Screen::Starting => div().into_any_element(),
            Screen::Connecting => div()
                .flex()
                .items_center()
                .justify_center()
                .size_full()
                .text_color(cx.theme().muted_foreground)
                .child("Connecting…")
                .into_any_element(),
            Screen::Failed(error) => self.failed(error.clone(), cx).into_any_element(),
            Screen::Welcome { view, .. } => view.clone().into_any_element(),
            Screen::Library(library) => library.view.clone().into_any_element(),
        };
        let handle = (!matches!(self.screen, Screen::Library(..))).then(|| {
            let strip = div().absolute().top_0().left_0().w_full().h(HEADER_HEIGHT);
            window_handle("window-top", strip)
        });
        let controls = (!matches!(self.screen, Screen::Library(..))).then(|| {
            [Side::Left, Side::Right].map(|side| {
                window_controls(side, window, cx).map(|controls| {
                    let corner = div()
                        .absolute()
                        .top_0()
                        .h(HEADER_HEIGHT)
                        .flex()
                        .px(CONTROLS_INSET);
                    match side {
                        Side::Left => corner.left_0(),
                        Side::Right => corner.right_0(),
                    }
                    .child(controls)
                })
            })
        });
        div()
            .relative()
            .size_full()
            .when(!matches!(self.screen, Screen::Library(..)), |shell| {
                shell.bg(cx.theme().background)
            })
            .text_color(cx.theme().foreground)
            .text_sm()
            .children(handle)
            .child(screen)
            .children(controls.into_iter().flatten().flatten())
            .children(self.other_servers(cx))
    }
}
