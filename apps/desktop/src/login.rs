//! Signing in: the address first, then what that server offers.

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::{Account, Result, api::ServerSettings};

use crate::{accounts::Accounts, core};

pub struct Login {
    address: Entity<InputState>,
    email: Entity<InputState>,
    password: Entity<InputState>,
    link: Entity<InputState>,
    server: Option<Server>,
    /// The person was signed in before.
    again: bool,
    /// The person went to the browser.
    waiting: bool,
    error: Option<SharedString>,
    /// Dropping it stops the request.
    request: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

struct Server {
    address: String,
    settings: ServerSettings,
}

impl Login {
    /// With `known`, the address and email of someone who has to sign in again.
    pub fn new(
        known: Option<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (address, email) = known.clone().unwrap_or_default();
        let mut field = |placeholder: &'static str, value: String, masked: bool| {
            cx.new(|cx| {
                let state = InputState::new(window, cx).masked(masked);
                state.placeholder(placeholder).default_value(value)
            })
        };
        let address = field("chat.example.com", address, false);
        let email = field("name@example.com", email, false);
        let password = field("Password", String::new(), true);
        let link = field("zulip://login?…", String::new(), false);
        let on_enter = |submit: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            move |this: &mut Self,
                  _: &Entity<InputState>,
                  event: &InputEvent,
                  window: &mut Window,
                  cx: &mut Context<Self>| {
                if let InputEvent::PressEnter { .. } = event {
                    submit(this, window, cx);
                }
            }
        };
        let subscriptions = vec![
            cx.subscribe_in(&address, window, on_enter(Self::find_server)),
            cx.subscribe_in(&email, window, on_enter(Self::sign_in)),
            cx.subscribe_in(&password, window, on_enter(Self::sign_in)),
            cx.subscribe_in(&link, window, on_enter(Self::use_link)),
        ];
        address.update(cx, |address, cx| address.focus(window, cx));
        let mut this = Self {
            address,
            email,
            password,
            link,
            server: None,
            again: known.is_some(),
            waiting: false,
            error: None,
            request: None,
            _subscriptions: subscriptions,
        };
        if known.is_some() {
            this.find_server(window, cx);
        }
        this
    }

    fn find_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let address = self.address.read(cx).value().trim().to_string();
        if address.is_empty() || self.request.is_some() {
            return;
        }
        let core = core(cx);
        let asked = address.clone();
        let request = async move { core.server_settings(asked).await };
        self.start(request, window, cx, move |this, settings, window, cx| {
            this.show_server(address, settings, window, cx);
        });
    }

    pub fn show_server(
        &mut self,
        address: String,
        settings: ServerSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.server = Some(Server { address, settings });
        let first = match self.email.read(cx).value().is_empty() {
            true => &self.email,
            false => &self.password,
        };
        first
            .clone()
            .update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    fn sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (email, password) = (self.email.read(cx).value(), self.password.read(cx).value());
        let Some(server) = &self.server else { return };
        if email.is_empty() || password.is_empty() || self.request.is_some() {
            return;
        }
        let (core, address) = (core(cx), server.address.clone());
        let email = email.trim().to_string();
        let request = async move { core.login_password(address, email, password.into()).await };
        self.start(request, window, cx, |_, account, _, cx| done(&account, cx));
    }

    fn open_browser(&mut self, login_url: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = &self.server else { return };
        // fails outside of an installed app; then the link can be pasted
        cx.register_url_scheme("zulip").detach();
        let (core, address) = (core(cx), server.address.clone());
        let request = async move { core.start_browser_login(address, login_url).await };
        self.start(request, window, cx, |this, url, _, cx| {
            cx.open_url(url.as_str());
            this.waiting = true;
        });
    }

    fn use_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.link.read(cx).value();
        if link.is_empty() || self.request.is_some() {
            return;
        }
        let core = core(cx);
        let request = async move { core.finish_browser_login(link.trim()) };
        self.start(request, window, cx, |_, account, _, cx| done(&account, cx));
    }

    fn start<T: 'static>(
        &mut self,
        request: impl Future<Output = Result<T>> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.error = None;
        cx.notify();
        self.request = Some(cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.request = None;
                match result {
                    Ok(value) => then(this, value, window, cx),
                    Err(e) => {
                        tracing::warn!("sign-in: {e}");
                        this.error = Some(e.message().into());
                    }
                }
                cx.notify();
            });
        }));
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.request = None;
        self.error = None;
        self.server = None;
        self.waiting = false;
        self.address.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    fn address_form(&self, cx: &mut Context<Self>) -> Div {
        v_flex()
            .gap_4()
            .child(title("Sign in to your organization", cx))
            .child(field("Server address", "address", &self.address))
            .child(
                Button::new("continue")
                    .primary()
                    .label("Continue")
                    .loading(self.request.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.find_server(window, cx))),
            )
    }

    fn server_form(&self, server: &Server, cx: &mut Context<Self>) -> Div {
        let settings = &server.settings;
        let name = settings.realm_name.clone().unwrap_or_default();
        let busy = self.request.is_some();
        let has_password = settings.accepts_password();
        let methods = &settings.external_authentication_methods;
        v_flex()
            .gap_4()
            .child(title(format!("Sign in to {name}"), cx))
            .when(has_password, |form| {
                form.child(field("Email", "email", &self.email))
                    .child(field("Password", "password", &self.password))
                    .child(
                        Button::new("sign-in")
                            .primary()
                            .label("Sign in")
                            .loading(busy)
                            .on_click(cx.listener(|this, _, window, cx| this.sign_in(window, cx))),
                    )
            })
            .children(methods.iter().enumerate().map(|(i, method)| {
                let url = method.login_url.clone();
                Button::new(("method", i))
                    .outline()
                    .label(format!("Continue with {}", method.display_name))
                    .disabled(busy)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_browser(url.clone(), window, cx);
                    }))
            }))
            .when(!has_password && methods.is_empty(), |form| {
                form.child("This server offers no way to sign in that Zooslick knows.")
            })
            .when(self.waiting, |form| {
                form.child(hint("Finish in your browser. If nothing happens here, paste the zulip://login link that it was sent to.", cx))
                    .child(field("Sign-in link", "link", &self.link))
                    .child(
                        Button::new("use-link")
                            .label("Use link")
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, window, cx| this.use_link(window, cx))),
                    )
            })
            .child(
                Button::new("back")
                    .ghost()
                    .small()
                    .icon(IconName::ArrowLeft)
                    .label("Another server")
                    .on_click(cx.listener(|this, _, window, cx| this.back(window, cx))),
            )
    }
}

fn done(account: &Account, cx: &mut App) {
    Accounts::global(cx).update(cx, |accounts, cx| accounts.signed_in(account, cx));
}

fn title(text: impl Into<SharedString>, cx: &App) -> Div {
    let color = cx.theme().foreground;
    div()
        .text_size(px(22.))
        .line_height(px(28.))
        .font_weight(FontWeight::BOLD)
        .text_color(color)
        .child(text.into())
}

fn hint(text: &'static str, cx: &App) -> Div {
    let color = cx.theme().muted_foreground;
    div()
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(color)
        .child(text)
}

fn field(label: &'static str, id: &'static str, state: &Entity<InputState>) -> Div {
    v_flex()
        .gap_1()
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(label),
        )
        .child(Input::new(state).id(id).aria_label(label))
}

impl Render for Login {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let form = match &self.server {
            Some(server) => self.server_form(server, cx),
            None => self.address_form(cx),
        };
        let danger = cx.theme().danger;
        v_flex()
            .id("login")
            .size_full()
            .overflow_y_scroll()
            .items_center()
            .justify_center()
            .gap_4()
            .when(self.again, |login| {
                let text = "You were signed out. Sign in again; what you wrote is kept.";
                login.child(hint(text, cx).w(px(360.)))
            })
            .child(
                form.w(px(360.))
                    .when_some(self.error.clone(), |form, error| {
                        form.child(
                            div()
                                .id("login-error")
                                .test_support()
                                .role(Role::Alert)
                                .aria_label(error.clone())
                                .flex()
                                .gap_2()
                                .text_color(danger)
                                .child(Icon::new(IconName::CircleAlert).mt_1())
                                .child(div().flex_1().min_w_0().child(error)),
                        )
                    }),
            )
    }
}
