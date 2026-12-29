//! The main window.

use gpui_kit::{
    component::{ActiveTheme, Theme, TitleBar, h_flex, v_flex},
    prelude::*,
    *,
};

use crate::{AppCore, CloseWindow, Minimize, Zoom, window_bounds};

pub struct Workspace {
    focus: FocusHandle,
    bounds: WindowBounds,
    display: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        // menu items and shortcuts work only while something in the window has the focus
        window.focus(&focus, cx);
        let mut this = Self {
            focus,
            bounds: window.window_bounds(),
            display: None,
            _subscriptions: vec![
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
        };
        this.remember_bounds(window, cx);
        this
    }

    fn remember_bounds(&mut self, window: &Window, cx: &App) {
        self.bounds = window.window_bounds();
        self.display = window.display(cx).and_then(|d| window_bounds::uuid(&*d));
    }

    fn save_bounds(&self, cx: &App) {
        let core = &cx.global::<AppCore>().0;
        window_bounds::save(core, self.bounds, self.display.clone());
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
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
                    .child(div().w(px(64.)).flex_none().bg(theme.sidebar))
                    .child(
                        div()
                            .w(px(260.))
                            .flex_none()
                            .p_3()
                            .bg(theme.sidebar)
                            .text_color(theme.sidebar_foreground)
                            .border_l_1()
                            .border_color(theme.sidebar_border)
                            .child("Zoolip"),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .child("Welcome to Zoolip"),
                            )
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child("Sign in to an organization to start."),
                            ),
                    ),
            )
    }
}
