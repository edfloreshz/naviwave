use gpui_kit::{
    component::{
        ActiveTheme as _,
        button::{Button, ButtonVariants as _},
    },
    prelude::FluentBuilder as _,
    *,
};

use crate::{
    accent,
    audio::Player,
    config::{Account, Config},
    features::{
        catalog::SavedCatalog,
        library::{Library, LibraryEvent},
        welcome::{Connected, Welcome},
    },
    menu,
    subsonic::Subsonic,
    titlebar::{HEADER_HEIGHT, window_handle},
};

enum Screen {
    Starting,
    Connecting,
    Failed(SharedString),
    Welcome(Entity<Welcome>, #[allow(dead_code)] Subscription),
    Library(Entity<Library>, #[allow(dead_code)] Subscription),
}

pub struct Shell {
    config: Config,
    screen: Screen,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            config: Config::load(),
            screen: Screen::Starting,
        };
        this.config.settings.appearance.apply(window, cx);
        cx.observe_window_appearance(window, |this, window, cx| {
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
            None => this.welcome(None, window, cx),
        }
        this
    }

    fn welcome(
        &mut self,
        error: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let account = self.config.account.clone();
        let view = cx.new(|cx| Welcome::new(account, error, window, cx));
        let subscription = cx.subscribe_in(&view, window, |this, _, event, window, cx| {
            this.connected(event, window, cx)
        });
        self.screen = Screen::Welcome(view, subscription);
        menu::show(Default::default(), cx);
        cx.notify();
    }

    fn reconnect(&mut self, account: Account, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = Screen::Starting;
        cx.notify();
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
                    return this.update_in(cx, |this, window, cx| this.welcome(error, window, cx));
                }
            };
            let subsonic = if saved.is_some() {
                Subsonic::new(&account, &password)
            } else {
                this.update(cx, |this, cx| {
                    this.screen = Screen::Connecting;
                    cx.notify();
                })?;
                Subsonic::connect(&account, &password).await
            };
            this.update_in(cx, |this, window, cx| match subsonic {
                Ok(subsonic) => this.open(account, subsonic, saved, window, cx),
                Err(error) => {
                    this.screen = Screen::Failed(error.to_string().into());
                    cx.notify();
                }
            })
        })
        .detach_and_log_err(cx);
    }

    fn connected(&mut self, event: &Connected, window: &mut Window, cx: &mut Context<Self>) {
        let account = event.account.clone();
        let password = event.password.clone();
        self.config.account = Some(account.clone());
        let config = self.config.clone();
        let saved = cx.background_spawn(async move {
            config.save()?;
            account.set_password(&password)
        });
        self.open(
            event.account.clone(),
            event.subsonic.clone(),
            None,
            window,
            cx,
        );
        cx.spawn(async move |this, cx| {
            let Err(error) = saved.await else {
                return Ok(());
            };
            this.update(cx, |this, cx| {
                if let Screen::Library(view, _) = &this.screen {
                    view.update(cx, |library, cx| {
                        library.show_error(format!("Your sign-in wasn't saved: {error}"), cx);
                    });
                }
            })
        })
        .detach_and_log_err(cx);
    }

    fn save(&self, cx: &mut Context<Self>) {
        let config = self.config.clone();
        cx.background_spawn(async move { config.save() })
            .detach_and_log_err(cx);
    }

    fn sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(account) = self.config.account.clone() {
            cx.background_spawn(async move { account.forget_password() })
                .detach_and_log_err(cx);
        }
        self.welcome(None, window, cx);
    }

    fn open(
        &mut self,
        account: Account,
        subsonic: Subsonic,
        saved: Option<SavedCatalog>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.screen = match Player::open_default() {
            Ok(player) => {
                let view = cx.new(|cx| {
                    Library::new(subsonic, player, account, saved, &self.config, window, cx)
                });
                let subscription =
                    cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
                        LibraryEvent::SignOut => this.sign_out(window, cx),
                        LibraryEvent::Rejected(error) => {
                            this.welcome(Some(error.clone()), window, cx);
                        }
                        LibraryEvent::Orders(orders) => {
                            this.config.orders = *orders;
                            this.save(cx);
                        }
                        LibraryEvent::Settings(settings) => {
                            this.config.settings = *settings;
                            settings.appearance.apply(window, cx);
                            this.save(cx);
                        }
                        LibraryEvent::Volume(volume) => {
                            this.config.volume = Some(*volume);
                            this.save(cx);
                        }
                    });
                Screen::Library(view, subscription)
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
            .child(error)
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("change")
                            .label("Sign in again")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.welcome(None, window, cx);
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
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            Screen::Welcome(view, _) => view.clone().into_any_element(),
            Screen::Library(view, _) => view.clone().into_any_element(),
        };
        let handle = (!matches!(self.screen, Screen::Library(..))).then(|| {
            let strip = div().absolute().top_0().left_0().w_full().h(HEADER_HEIGHT);
            window_handle("window-top", strip)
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
    }
}
