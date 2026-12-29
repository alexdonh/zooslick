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

use crate::{
    CloseWindow, Minimize, Zoom,
    account_view::AccountView,
    accounts::{Accounts, Connected},
    core,
    login::Login,
    rail::Rail,
    theme, window_bounds,
};

pub struct Workspace {
    focus: FocusHandle,
    accounts: Entity<Accounts>,
    rail: Entity<Rail>,
    login: Option<Entity<Login>>,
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
        let active = accounts.active().map(|row| row.id);
        let shown = active.filter(|_| !accounts.adding);
        let ids: Vec<_> = accounts.rows.iter().map(|row| row.id).collect();
        self.views.retain(|id, _| ids.contains(id));
        if let Some(id) = shown {
            if self.login.take().is_some() {
                window.focus(&self.focus, cx);
            }
            // not connected yet: comes with `Connected`
            if !self.views.contains_key(&id)
                && let Ok(view) = AccountView::new(id, window, cx)
            {
                self.views.insert(id, view);
            }
        } else if self.login.is_none() {
            // or the login would be gone, and with it its request, as soon as the new account
            // is in the list
            self.accounts
                .update(cx, |accounts, _| accounts.adding = true);
            self.login = Some(cx.new(|cx| Login::new(None, window, cx)));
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
        let view = accounts.active().and_then(|row| self.views.get(&row.id));
        let notice = accounts.notice.clone();
        let theme = cx.theme();
        let content = match &self.login {
            Some(login) => Some(login.clone().into_any_element()),
            None => view.map(|view| view.clone().into_any_element()),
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
