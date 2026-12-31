//! The main window.

use std::collections::HashMap;

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, IconName, Sizable, TitleBar, WindowExt,
        button::{Button, ButtonCustomVariant, ButtonVariants},
        h_flex, v_flex,
    },
    prelude::*,
    *,
};

use zooslick_core::{ConnectionState, vm::TimelineStart};

use crate::{
    CloseWindow, Minimize, Zoom,
    account_view::AccountView,
    accounts::{Accounts, Connected},
    core,
    keymap::*,
    list_page::Page,
    login::Login,
    people::{ShowGroup, ShowPerson, ShowPersonMessages},
    rail::Rail,
    settings::{SettingsView, apply_theme},
    shortcuts_window, status,
    switcher::Switcher,
    theme, window_bounds,
};

pub struct Workspace {
    focus: FocusHandle,
    accounts: Entity<Accounts>,
    rail: Entity<Rail>,
    /// With the account, if it is one that has to sign in again.
    login: Option<(Option<i64>, Entity<Login>)>,
    /// By account. Made when first shown.
    views: HashMap<i64, Entity<AccountView>>,
    /// The view that got the focus.
    shown: Option<i64>,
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
            shown: None,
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
                        this.shown = this.shown.filter(|shown| *shown != id);
                        this.accounts_changed(window, cx);
                    },
                ),
                cx.observe_window_bounds(window, |this, window, cx| {
                    this.remember_bounds(window, cx)
                }),
                cx.observe_window_appearance(window, |_, window, cx| {
                    apply_theme(window.appearance(), cx)
                }),
                // a button can go away with its row, and shortcuts work only with a focus
                cx.on_focus_lost(window, |this, window, cx| {
                    // a dialog that just opens has the focus before it is drawn
                    if let Some((_, view)) = this.view(cx).filter(|_| !window.has_active_dialog(cx))
                    {
                        view.read(cx).focus_handle(cx).focus(window, cx);
                    }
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
        self.open_wanted(window, cx);
        // while the window is being made, it has no place for dialogs yet
        cx.defer_in(window, Self::focus_shown);
        cx.notify();
    }

    fn open_wanted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((account, message)) = self.accounts.read(cx).wanted else {
            return;
        };
        let view = self.view(cx).filter(|(id, _)| *id == account);
        if let Some((_, view)) = view {
            self.accounts
                .update(cx, |accounts, _| accounts.wanted = None);
            view.update(cx, |view, cx| view.open_message(message, window, cx));
        }
    }

    fn focus_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.view(cx);
        let shown = view.as_ref().map(|(id, _)| *id);
        if shown != self.shown && !window.has_active_dialog(cx) {
            self.shown = shown;
            if let Some((_, view)) = view {
                view.read(cx).focus_handle(cx).focus(window, cx);
            }
        }
    }

    /// Of the account in the window, unless the sign-in covers it.
    fn view(&self, cx: &App) -> Option<(i64, Entity<AccountView>)> {
        let active = self.accounts.read(cx).active();
        let id = active.filter(|_| self.login.is_none())?.id;
        Some((id, self.views.get(&id)?.clone()))
    }

    fn with_view(
        &self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut AccountView, &mut Context<AccountView>),
    ) {
        if let Some((_, view)) = self.view(cx) {
            view.update(cx, act);
        }
    }

    fn show_switcher(&mut self, _: &QuickSwitcher, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, view)) = self.view(cx) else {
            return;
        };
        let open = move |target, window: &mut Window, cx: &mut App| {
            view.update(cx, |view, cx| {
                view.open(target, TimelineStart::FirstUnread, window, cx);
            });
        };
        Switcher::show(id, "Go to", open, window, cx);
    }

    fn show_account(&mut self, action: &ShowAccount, _: &mut Window, cx: &mut Context<Self>) {
        self.accounts.update(cx, |accounts, cx| {
            if let Some(id) = accounts.rows.get(action.0).map(|row| row.id) {
                accounts.activate(id, cx);
            }
        });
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
            .key_context("Workspace")
            .on_action(cx.listener(Self::show_switcher))
            .on_action(cx.listener(Self::show_account))
            .on_action(cx.listener(|this, _: &SearchHere, window, cx| {
                this.with_view(cx, |view, cx| view.search(true, window, cx));
            }))
            .on_action(cx.listener(|this, _: &SearchEverywhere, window, cx| {
                this.with_view(cx, |view, cx| view.search(false, window, cx));
            }))
            .on_action(cx.listener(|this, _: &PreviousPlace, window, cx| {
                this.with_view(cx, |view, cx| view.step(false, false, window, cx));
            }))
            .on_action(cx.listener(|this, _: &NextPlace, window, cx| {
                this.with_view(cx, |view, cx| view.step(true, false, window, cx));
            }))
            .on_action(cx.listener(|this, _: &PreviousUnread, window, cx| {
                this.with_view(cx, |view, cx| view.step(false, true, window, cx));
            }))
            .on_action(cx.listener(|this, _: &NextUnread, window, cx| {
                this.with_view(cx, |view, cx| view.step(true, true, window, cx));
            }))
            .on_action(cx.listener(|this, _: &OpenThreads, window, cx| {
                this.with_view(cx, |view, cx| view.open_threads(window, cx));
            }))
            .on_action(cx.listener(|this, _: &OpenActivity, window, cx| {
                this.with_view(cx, |view, cx| view.open_page(Page::Activity, window, cx));
            }))
            .on_action(|_: &OpenSettings, window, cx| SettingsView::show(window, cx))
            .on_action(cx.listener(|this, _: &BrowseChannels, window, cx| {
                this.with_view(cx, |view, cx| view.browse_channels(window, cx));
            }))
            .on_action(cx.listener(|this, _: &ShowPeople, window, cx| {
                this.with_view(cx, |view, cx| view.show_people(None, window, cx));
            }))
            .on_action(cx.listener(|this, ShowGroup(id): &ShowGroup, window, cx| {
                this.with_view(cx, |view, cx| view.show_people(Some(*id), window, cx));
            }))
            .on_action(
                cx.listener(|this, ShowPerson(id): &ShowPerson, window, cx| {
                    this.with_view(cx, |view, cx| view.show_person(*id, window, cx));
                }),
            )
            .on_action(cx.listener(
                |this, ShowPersonMessages(id): &ShowPersonMessages, window, cx| {
                    this.with_view(cx, |view, cx| view.open_person_messages(*id, window, cx));
                },
            ))
            .on_action(cx.listener(|this, _: &NewMessage, window, cx| {
                this.with_view(cx, |view, cx| view.new_message(window, cx));
            }))
            // before the views, which may stop these
            .capture_key_down(|_, _, cx| core(cx).person_is_here())
            .capture_any_mouse_down(|_, _, cx| core(cx).person_is_here())
            .on_mouse_move(|_, _, cx| core(cx).person_is_here())
            .on_action(cx.listener(|this, _: &Back, window, cx| {
                this.with_view(cx, |view, cx| view.travel(true, window, cx));
            }))
            .on_action(cx.listener(|this, _: &Forward, window, cx| {
                this.with_view(cx, |view, cx| view.travel(false, window, cx));
            }))
            // the side buttons of a mouse, and on a Mac the swipe between pages
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, window, cx| {
                    this.with_view(cx, |view, cx| view.travel(true, window, cx));
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|this, _, window, cx| {
                    this.with_view(cx, |view, cx| view.travel(false, window, cx));
                }),
            )
            .on_action(cx.listener(|this, _: &MarkRead, _, cx| {
                this.with_view(cx, |view, cx| view.mark_read(cx));
            }))
            .on_action(cx.listener(|this, _: &MarkAllRead, window, cx| {
                this.with_view(cx, |view, cx| view.confirm_mark_all_read(window, cx));
            }))
            .on_action(|_: &ShowShortcuts, window, cx| shortcuts_window::show(window, cx))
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
                    .border_color(theme.sidebar)
                    .children(self.travel_buttons(cx)),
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
    /// Back and forward, once there is a history to walk through.
    fn travel_buttons(&self, cx: &Context<Self>) -> Option<Div> {
        let (_, view) = self.view(cx)?;
        let view = view.read(cx);
        let theme = cx.theme();
        let look = ButtonCustomVariant::new(cx)
            .foreground(theme.sidebar_foreground)
            .hover(theme.sidebar_accent)
            .active(theme.sidebar_accent);
        let button = |id, icon, label, back| {
            Button::new(id)
                .custom(look)
                .xsmall()
                .icon(icon)
                .accessibility_label(label)
                .tooltip(label)
                .disabled(!view.can_travel(back))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.with_view(cx, |view, cx| view.travel(back, window, cx));
                }))
        };
        Some(
            h_flex()
                .gap_1()
                .child(button("go-back", IconName::ArrowLeft, "Back", true))
                .child(button("go-forward", IconName::ArrowRight, "Forward", false)),
        )
    }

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
