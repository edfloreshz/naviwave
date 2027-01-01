use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Icon,
        button::{Button, ButtonVariants as _},
        input::{Input, InputEvent, InputState},
        live_region::LiveRegion,
    },
    prelude::FluentBuilder as _,
    *,
};

use crate::{
    config::Account,
    server::{Backend, Server, find_server},
    ui::{app_icon, heading, label},
};

pub struct Connected {
    pub backend: Backend,
    pub account: Account,
    pub password: String,
}

pub enum WelcomeEvent {
    Connected(Box<Connected>),
    Cancelled,
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Welcome,
    Server,
    SignIn,
}

pub struct Welcome {
    adding: bool,
    step: Step,
    server: Option<Server>,
    address: Entity<InputState>,
    username: Entity<InputState>,
    password: Entity<InputState>,
    busy: bool,
    error: Option<SharedString>,
    attempt: usize,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<WelcomeEvent> for Welcome {}

impl Welcome {
    pub fn new(
        adding: bool,
        account: Option<Account>,
        error: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (url, name, kind) = account
            .map(|account| (account.url, account.username, account.kind))
            .unwrap_or_default();
        let server = (!url.is_empty()).then(|| Server::from_url(&url, kind));
        let address = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("music.example.com")
                .default_value(url)
        });
        let username = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Username")
                .default_value(name)
        });
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Password")
                .masked(true)
        });
        let subscriptions = [&address, &username, &password]
            .map(|input| {
                cx.subscribe_in(input, window, |this, _, event, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.advance(window, cx),
                    InputEvent::Change if this.error.take().is_some() => cx.notify(),
                    _ => {}
                })
            })
            .into();

        let mut this = Self {
            adding,
            step: Step::Welcome,
            server,
            address,
            username,
            password,
            busy: false,
            error,
            attempt: 0,
            _subscriptions: subscriptions,
        };
        if adding {
            this.show(Step::Server, window, cx);
        } else if this.server.is_some() {
            this.show(Step::SignIn, window, cx);
        }
        this
    }

    fn show(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.step = step;
        self.busy = false;
        self.attempt += 1;
        let input = match step {
            Step::Welcome => None,
            Step::Server => Some(&self.address),
            Step::SignIn if self.username.read(cx).value().is_empty() => Some(&self.username),
            Step::SignIn => Some(&self.password),
        };
        if let Some(input) = input {
            input.update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        let step = match self.step {
            Step::SignIn => Step::Server,
            _ if self.adding => return cx.emit(WelcomeEvent::Cancelled),
            _ => Step::Welcome,
        };
        self.show(step, window, cx);
    }

    fn advance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.error = None;
        match self.step {
            Step::Welcome => self.show(Step::Server, window, cx),
            Step::Server => self.check_server(window, cx),
            Step::SignIn => self.sign_in(window, cx),
        }
    }

    fn check_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let server = find_server(&self.address.read(cx).value());
        self.run(server, window, cx, |this, server, window, cx| {
            this.server = Some(server);
            this.show(Step::SignIn, window, cx);
        });
    }

    fn sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = &self.server else {
            return self.show(Step::Server, window, cx);
        };
        let account = Account {
            url: server.url.clone(),
            kind: server.kind,
            username: self.username.read(cx).value().trim().into(),
        };
        let password = self.password.read(cx).value().to_string();
        if account.username.is_empty() || password.is_empty() {
            self.error = Some("Enter your username and password.".into());
            return cx.notify();
        }
        let backend = Backend::connect(&account, &password);
        self.run(backend, window, cx, |_, backend, _, cx| {
            cx.emit(WelcomeEvent::Connected(Box::new(Connected {
                backend,
                account,
                password,
            })));
        });
    }

    fn run<T: 'static>(
        &mut self,
        work: impl Future<Output = anyhow::Result<T>> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.busy = true;
        self.attempt += 1;
        let attempt = self.attempt;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            this.update_in(cx, |this, window, cx| {
                if this.attempt != attempt {
                    return;
                }
                this.busy = false;
                match result {
                    Ok(value) => then(this, value, window, cx),
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
    }

    fn fields(&self, cx: &App) -> Div {
        let fields = div().flex().flex_col().gap_3().w_full();
        match self.step {
            Step::Welcome => fields,
            Step::Server => fields.child(field(
                "Server address",
                Input::new(&self.address).disabled(self.busy),
            )),
            Step::SignIn => fields
                .when(
                    self.server.as_ref().is_some_and(Server::is_insecure),
                    |fields| {
                        fields.child(
                            label(
                                "insecure",
                                "This server doesn't use HTTPS, so others on the network \
                                     could see your activity. Only continue on a network you \
                                     trust.",
                            )
                            .text_xs()
                            .text_color(cx.theme().muted_foreground),
                        )
                    },
                )
                .child(field(
                    "Username",
                    Input::new(&self.username).disabled(self.busy),
                ))
                .child(field(
                    "Password",
                    Input::new(&self.password).mask_toggle().disabled(self.busy),
                )),
        }
    }
}

impl Render for Welcome {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (icon, title, text, action): (_, SharedString, SharedString, _) = match self.step {
            Step::Welcome => (
                None,
                "Welcome to Naviwave".into(),
                "Play the music on your own Navidrome, Subsonic or Jellyfin server. \
                 Setting it up takes a minute."
                    .into(),
                "Get started",
            ),
            Step::Server => (
                Some(IconName::Server),
                if self.adding {
                    "Add a server".into()
                } else {
                    "Where's your music?".into()
                },
                "Enter the address you use to open your server in a browser.".into(),
                "Continue",
            ),
            Step::SignIn => {
                let (name, host) = self
                    .server
                    .as_ref()
                    .map(|server| (server.name.clone(), server.host()))
                    .unwrap_or_default();
                (
                    Some(IconName::User),
                    "Sign in".into(),
                    format!("{name} at {host}").into(),
                    "Sign in",
                )
            }
        };
        let back = if self.adding && self.step == Step::Server {
            "Cancel"
        } else {
            "Back"
        };
        let steps: &[_] = if self.adding {
            &[Step::Server, Step::SignIn]
        } else {
            &[Step::Welcome, Step::Server, Step::SignIn]
        };
        let muted = cx.theme().muted_foreground;
        let badge = match icon {
            None => app_icon(px(80.), cx).into_any_element(),
            Some(icon) => div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(64.))
                .rounded(px(16.))
                .bg(cx.theme().primary)
                .text_color(cx.theme().primary_foreground)
                .child(Icon::new(icon).size(px(30.)))
                .into_any_element(),
        };

        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .size_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_6()
                    .w(px(340.))
                    .child(badge)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .text_center()
                            .child(heading(title).text_2xl().font_weight(FontWeight::SEMIBOLD))
                            .child(label("step-details", text).text_color(muted)),
                    )
                    .when(self.step != Step::Welcome, |page| {
                        page.child(self.fields(cx))
                    })
                    .when_some(self.error.clone(), |page, error| {
                        page.child(
                            LiveRegion::new("error", error)
                                .assertive()
                                .w_full()
                                .text_color(cx.theme().danger),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .w_full()
                            .gap_2()
                            .when(self.step != Step::Welcome, |row| {
                                row.child(Button::new("back").label(back).on_click(
                                    cx.listener(|this, _, window, cx| this.back(window, cx)),
                                ))
                            })
                            .child(
                                Button::new("advance")
                                    .label(action)
                                    .primary()
                                    .flex_1()
                                    .loading(self.busy)
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.advance(window, cx)),
                                    ),
                            ),
                    )
                    .child(div().flex().gap_2().children(steps.iter().map(|step| {
                        div().size(px(6.)).rounded_full().bg(if *step == self.step {
                            cx.theme().primary
                        } else {
                            cx.theme().border
                        })
                    }))),
            )
    }
}

fn field(label: &'static str, input: Input) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_xs().font_weight(FontWeight::MEDIUM).child(label))
        .child(input.aria_label(label))
}
