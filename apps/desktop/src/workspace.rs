//! The main window.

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
    CloseWindow, Minimize, Zoom, accounts::Accounts, core, login::Login, rail::Rail, theme,
    window_bounds,
};

pub struct Workspace {
    focus: FocusHandle,
    accounts: Entity<Accounts>,
    rail: Entity<Rail>,
    login: Option<Entity<Login>>,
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
            bounds: window.window_bounds(),
            display: None,
            _subscriptions: vec![
                cx.observe_in(&accounts, window, |this, _, window, cx| {
                    this.accounts_changed(window, cx)
                }),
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
        if !accounts.adding && accounts.active().is_some() {
            if self.login.take().is_some() {
                window.focus(&self.focus, cx);
            }
        } else if self.login.is_none() {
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
        let active = accounts.active().map(|row| row.name.clone());
        let notice = accounts.notice.clone();
        let theme = cx.theme();
        let content = match &self.login {
            Some(login) => login.clone().into_any_element(),
            None => v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(active.unwrap_or_default())
                .into_any_element(),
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
                            .child(div().flex_1().min_h_0().child(content)),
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
