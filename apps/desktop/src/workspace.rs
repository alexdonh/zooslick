//! The main window.

use std::collections::HashMap;

use gpui_kit::{
    component::{
        ActiveTheme, IconName, Sizable, Theme, TitleBar,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    prelude::*,
    *,
};

use zoolip_core::ConnectionState;

use crate::{
    CloseWindow, Minimize, Zoom,
    account_view::AccountView,
    accounts::{Accounts, Connected},
    core,
    login::Login,
    rail::Rail,
    status, theme, window_bounds,
};

pub struct Workspace {
    focus: FocusHandle,
    accounts: Entity<Accounts>,
    rail: Entity<Rail>,
    /// With the account, if it is one that has to sign in again.
    login: Option<(Option<i64>, Entity<Login>)>,
    /// By account. Made when first shown.
    views: HashMap<i64, Entity<AccountView>>,
    bounds: WindowBounds,
    display: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        // menu items and shortcuts work only while something in the window has the focus
        window.focus(&focus, cx);
        let accounts = Accounts::global(cx);
        let mut this = Self {
            focus,
            rail: cx.new(Rail::new),
            login: None,
            views: HashMap::new(),
            bounds: window.window_bounds(),
            display: None,
            _subscriptions: vec![
                cx.observe_in(&accounts, window, |this, _, window, cx| {
                    this.accounts_changed(window, cx)
                }),
                cx.subscribe_in(
                    &accounts,
                    window,
                    |this, _, &Connected(id): &Connected, window, cx| {
                        this.views.remove(&id);
                        this.accounts_changed(window, cx);
                    },
                ),
                cx.observe_window_bounds(window, |this, window, cx| {
                    this.remember_bounds(window, cx)
                }),
                cx.observe_window_appearance(window, |_, window, cx| {
                    Theme::sync_system_appearance(Some(window), cx)
                }),
                cx.on_release(|this, cx| this.save_bounds(cx)),
                cx.on_app_quit(|this, cx| {
                    this.save_bounds(cx);
                    async {}
                }),
            ],
            accounts,
        };
        this.accounts_changed(window, cx);
        this.remember_bounds(window, cx);
        this
    }

    fn accounts_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let accounts = self.accounts.read(cx);
        let shown = accounts.active().filter(|_| !accounts.adding);
        let signed_out = shown.filter(|row| row.state == Some(ConnectionState::LoggedOut));
        let signed_out = signed_out.map(|row| (row.id, (row.realm_url.clone(), row.email.clone())));
        let shown = shown.map(|row| row.id);
        let ids: Vec<_> = accounts.rows.iter().map(|row| row.id).collect();
        self.views.retain(|id, _| ids.contains(id));
        let login_for = self.login.as_ref().map(|(account, _)| *account);
        if let Some((id, known)) = signed_out {
            // the view stays, and with it what was being written
            if login_for != Some(Some(id)) {
                let login = cx.new(|cx| Login::new(Some(known), window, cx));
                self.login = Some((Some(id), login));
            }
        } else if let Some(id) = shown {
            if self.login.take().is_some() {
                window.focus(&self.focus, cx);
            }
            // not connected yet: comes with `Connected`
            if !self.views.contains_key(&id)
                && let Ok(view) = AccountView::new(id, window, cx)
            {
                self.views.insert(id, view);
            }
        } else if login_for != Some(None) {
            // or the login would be gone, and with it its request, as soon as the new account
            // is in the list
            self.accounts
                .update(cx, |accounts, _| accounts.adding = true);
            self.login = Some((None, cx.new(|cx| Login::new(None, window, cx))));
        }
        cx.notify();
    }

    fn remember_bounds(&mut self, window: &Window, cx: &App) {
        self.bounds = window.window_bounds();
        self.display = window.display(cx).and_then(|d| window_bounds::uuid(&*d));
    }

    fn save_bounds(&self, cx: &App) {
        window_bounds::save(&core(cx), self.bounds, self.display.clone());
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let accounts = self.accounts.read(cx);
        let active = accounts.active().filter(|_| self.login.is_none());
        let state = active.and_then(|row| row.state);
        let notice = accounts.notice.clone();
        let theme = cx.theme();
        let content = match (&self.login, active, state) {
            (Some((_, login)), ..) => Some(login.clone().into_any_element()),
            (_, Some(row), Some(ConnectionState::UnsupportedServer { feature_level })) => {
                Some(status::unsupported(row.id, feature_level).into_any_element())
            }
            (_, Some(row), _) => {
                let view = self.views.get(&row.id);
                view.map(|view| view.clone().into_any_element())
            }
            _ => None,
        };
        v_flex()
            .id("workspace")
            .track_focus(&self.focus)
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .on_action(|_: &Minimize, window, _| window.minimize_window())
            .on_action(|_: &Zoom, window, _| window.zoom_window())
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .font_family(theme.font_family.clone())
            .text_size(px(15.))
            .line_height(px(22.))
            .child(
                TitleBar::new()
                    .bg(theme.sidebar)
                    .border_color(theme.sidebar),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(self.rail.clone())
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .children(notice.map(|text| self.notice(text, cx)))
                            .when(state == Some(ConnectionState::Reconnecting), |content| {
                                content.child(status::reconnecting(cx))
                            })
                            .child(div().flex_1().min_h_0().children(content)),
                    ),
            )
    }
}

impl Workspace {
    /// A line across the top that stays until it is closed.
    fn notice(&self, text: SharedString, cx: &App) -> impl IntoElement {
        let accounts = self.accounts.clone();
        h_flex()
            .id("notice")
            .test_support()
            .role(Role::Alert)
            .aria_label(text.clone())
            .flex_none()
            .gap_2()
            .px_4()
            .py_2()
            .bg(theme::mention(cx))
            .child(div().flex_1().min_w_0().child(text))
            .child(
                Button::new("close-notice")
                    .ghost()
                    .small()
                    .icon(IconName::Close)
                    .accessibility_label("Close")
                    .on_click(move |_, _, cx| {
                        accounts.update(cx, |accounts, cx| {
                            accounts.notice = None;
                            cx.notify();
                        });
                    }),
            )
    }
}
