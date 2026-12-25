mod browse;
mod config;
mod covers;
mod library;
mod mp3;
mod mp4;
mod player;
mod playing;
mod queue;
mod remote;
mod subsonic;
mod welcome;

use gpui_kit::{
    component::{
        ActiveTheme as _,
        button::{Button, ButtonVariants as _},
    },
    *,
};

use config::{Account, Config};
use library::{Library, LibraryEvent};
use player::Player;
use subsonic::{Server, Subsonic};
use welcome::{Connected, Welcome};

enum Screen {
    Connecting,
    Failed(SharedString),
    Welcome(Entity<Welcome>, #[allow(dead_code)] Subscription),
    Library(Entity<Library>, #[allow(dead_code)] Subscription),
}

struct Shell {
    config: Config,
    screen: Screen,
}

impl Shell {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            config: Config::load(),
            screen: Screen::Connecting,
        };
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
        cx.notify();
    }

    fn reconnect(&mut self, account: Account, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = Screen::Connecting;
        cx.notify();
        let password = cx.background_spawn({
            let account = account.clone();
            async move { account.password() }
        });
        cx.spawn_in(window, async move |this, cx| {
            let password = match password.await {
                Ok(Some(password)) => password,
                missing => {
                    let error = missing.err().map(|error| error.to_string().into());
                    return this.update_in(cx, |this, window, cx| this.welcome(error, window, cx));
                }
            };
            let subsonic = Subsonic::connect(&account, &password).await;
            this.update_in(cx, |this, window, cx| match subsonic {
                Ok(subsonic) => this.open(subsonic, window, cx),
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
        self.open(event.subsonic.clone(), window, cx);
        cx.spawn(async move |this, cx| {
            let Err(error) = saved.await else {
                return Ok(());
            };
            this.update(cx, |this, cx| {
                if let Screen::Library(view, _) = &this.screen {
                    view.update(cx, |library, cx| {
                        library.error = Some(format!("Your sign-in wasn't saved: {error}").into());
                        cx.notify();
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

    fn open(&mut self, subsonic: Subsonic, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = match Player::open_default() {
            Ok(player) => {
                let host = self
                    .config
                    .account
                    .as_ref()
                    .map(|account| Server::from_url(&account.url).host())
                    .unwrap_or_default();
                let volume = self.config.volume.unwrap_or(1.);
                let view = cx.new(|cx| Library::new(subsonic, player, host, volume, window, cx));
                let subscription =
                    cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
                        LibraryEvent::SignOut => this.sign_out(window, cx),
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
        div()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .text_sm()
            .child(screen)
    }
}

fn main() {
    application()
        .with_assets(assets::AllAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx| {
            init(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1080.), px(720.)), cx)),
                window_min_size: Some(size(px(720.), px(480.))),
                ..Default::default()
            };
            open_window(options, cx, |window, cx| {
                cx.new(|cx| Shell::new(window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
