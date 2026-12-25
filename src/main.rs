mod config;
mod library;
mod mp3;
mod mp4;
mod player;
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
use library::Library;
use player::Player;
use subsonic::Subsonic;
use welcome::{Connected, Welcome};

enum Screen {
    Connecting,
    Failed(SharedString),
    Welcome(Entity<Welcome>, #[allow(dead_code)] Subscription),
    Library(Entity<Library>),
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
        cx.background_spawn(async move {
            config.save()?;
            account.set_password(&password)
        })
        .detach_and_log_err(cx);
        self.open(event.subsonic.clone(), window, cx);
    }

    fn open(&mut self, subsonic: Subsonic, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = match Player::open_default() {
            Ok(player) => Screen::Library(cx.new(|cx| Library::new(subsonic, player, window, cx))),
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
            Screen::Library(view) => view.clone().into_any_element(),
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
