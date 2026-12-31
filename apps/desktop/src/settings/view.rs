use std::rc::Rc;

use gpui_kit::{
    component::{
        ActiveTheme, Selectable, Sizable,
        button::{Button, ButtonGroup},
        h_flex,
        scroll::ScrollableElement,
        switch::Switch,
        v_flex,
    },
    prelude::*,
    *,
};

use super::{
    Appearance, Choice, Density, Settings, SidebarColor, account::AccountSettingsTab,
    can_choose_tray, change, notifications::NotificationsSettingsTab, privacy::PrivacySettingsTab,
};
use crate::{
    accounts::Accounts,
    channel_tabs::{tab, tab_bar},
    core,
    dialog::{DialogEvent, show},
};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Device,
    Profile,
    Notifications,
    Privacy,
}

struct ServerTabs {
    profile: Entity<AccountSettingsTab>,
    notifications: Entity<NotificationsSettingsTab>,
    privacy: Entity<PrivacySettingsTab>,
}

pub(crate) struct SettingsView {
    tab: Tab,
    server: Option<ServerTabs>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    _changes: Subscription,
}

impl EventEmitter<DialogEvent> for SettingsView {}

impl SettingsView {
    pub fn show(window: &mut Window, cx: &mut App) {
        let active = Accounts::global(cx).read(cx).active().map(|row| row.id);
        let server = active.and_then(|account| {
            let data = core(cx).account_settings(account).ok()?;
            Some(ServerTabs {
                profile: cx.new(|cx| AccountSettingsTab::new(account, data.clone(), window, cx)),
                notifications: cx
                    .new(|cx| NotificationsSettingsTab::new(account, data.clone(), window, cx)),
                privacy: cx.new(|cx| PrivacySettingsTab::new(account, data, cx)),
            })
        });
        let view = cx.new(|cx| Self {
            tab: Tab::Device,
            server,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            _changes: cx.observe_global::<Settings>(|_, cx| cx.notify()),
        });
        // it leads nowhere
        let open = Rc::new(|_, _, _: &mut Window, _: &mut App| {});
        show(view, |_| "Settings".into(), open, window, cx);
    }

    fn choose(&mut self, which: Tab, cx: &mut Context<Self>) {
        if self.tab != which {
            self.tab = which;
            cx.notify();
        }
    }

    fn colors(&self, chosen: SidebarColor, cx: &App) -> Div {
        let (ring, border, standard) = (cx.theme().ring, cx.theme().border, cx.theme().muted);
        let swatches = SidebarColor::ALL.iter().map(|&(choice, key, label)| {
            let is_chosen = choice == chosen;
            h_flex()
                .id(ElementId::Name(format!("sidebar-{key}").into()))
                .test_support()
                .role(Role::RadioButton)
                .aria_label(label)
                .aria_selected(is_chosen)
                .tab_index(0)
                .p(px(3.))
                .gap_2()
                .pr_2()
                .rounded(px(6.))
                .border_1()
                .border_color(if is_chosen { ring } else { transparent_black() })
                .cursor_pointer()
                .hover(move |style| style.border_color(border))
                .focus_visible(move |style| style.border_color(ring))
                .child(
                    div()
                        .size(px(22.))
                        .rounded(px(4.))
                        .bg(choice.color().unwrap_or(standard))
                        .border_1()
                        .border_color(border),
                )
                .child(label)
                .when(is_chosen, |swatch| swatch.font_weight(FontWeight::BOLD))
                .on_click(move |_, window, cx| change(window, cx, |s| s.sidebar = choice))
        });
        h_flex().flex_wrap().gap_1().children(swatches)
    }

    fn device_tab(&self, cx: &Context<Self>) -> Div {
        let settings = *cx.global::<Settings>();
        let muted = cx.theme().muted_foreground;
        let part = |title: &'static str| {
            v_flex()
                .gap_2()
                .child(div().font_weight(FontWeight::BOLD).child(title))
        };
        v_flex()
            .gap_5()
            .child(part("Appearance").child(choices::<Appearance>(
                settings.appearance,
                |s, choice| {
                    s.appearance = choice;
                },
            )))
            .child(part("Sidebar color").child(self.colors(settings.sidebar, cx)))
            .child(
                part("Messages")
                    .child(choices::<Density>(settings.density, |s, choice| {
                        s.density = choice;
                    }))
                    .child(switch(
                        "enter-sends",
                        if cfg!(target_os = "macos") {
                            "Enter sends. If this is off, Cmd+Enter does"
                        } else {
                            "Enter sends. If this is off, Ctrl+Enter does"
                        },
                        settings.enter_sends,
                        |s, is_on| s.enter_sends = is_on,
                    )),
            )
            .child(
                part("Notifications on this device")
                    .child(switch(
                        "banners",
                        "Show banners",
                        settings.banners,
                        |s, is_on| s.banners = is_on,
                    ))
                    .child(switch(
                        "previews",
                        "Show what was written in banners",
                        settings.previews,
                        |s, is_on| s.previews = is_on,
                    ))
                    .child(switch(
                        "sounds",
                        "Play sounds",
                        settings.sounds,
                        |s, is_on| s.sounds = is_on,
                    ))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(muted)
                            .child("Which messages notify you depends on your settings in Zulip."),
                    ),
            )
            .child(
                part("App")
                    .child(switch(
                        "keep-running",
                        "Keep running when the window is closed",
                        settings.keep_running,
                        |s, is_on| s.keep_running = is_on,
                    ))
                    .when(can_choose_tray(), |part| {
                        part.child(switch(
                            "tray",
                            "Show Zooslick in the menu bar",
                            settings.tray,
                            |s, is_on| s.tray = is_on,
                        ))
                    }),
            )
    }
}

/// One of a few, side by side.
fn choices<C: Choice>(chosen: C, set: fn(&mut Settings, C)) -> ButtonGroup {
    let buttons = C::ALL.iter().map(|&(choice, key, label)| {
        Button::new(ElementId::Name(format!("{}-{key}", C::KEY).into()))
            .label(label)
            .selected(choice == chosen)
            .on_click(move |_, window, cx| change(window, cx, |s| set(s, choice)))
    });
    ButtonGroup::new(C::KEY).small().children(buttons)
}

fn switch(
    id: &'static str,
    label: &'static str,
    is_on: bool,
    set: fn(&mut Settings, bool),
) -> Switch {
    Switch::new(id)
        .label(label)
        .checked(is_on)
        .on_click(move |is_on, window, cx| {
            let is_on = *is_on;
            change(window, cx, |s| set(s, is_on));
        })
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match (self.tab, &self.server) {
            (Tab::Profile, Some(srv)) => srv.profile.clone().into_any_element(),
            (Tab::Notifications, Some(srv)) => srv.notifications.clone().into_any_element(),
            (Tab::Privacy, Some(srv)) => srv.privacy.clone().into_any_element(),
            _ => self.device_tab(cx).into_any_element(),
        };

        let Some(_) = &self.server else {
            return v_flex()
                .id("settings")
                .test_support()
                .track_focus(&self.focus)
                .child(content);
        };

        let tabs = [
            (Tab::Device, "tab-settings-device", "This device"),
            (Tab::Profile, "tab-settings-profile", "Profile"),
            (
                Tab::Notifications,
                "tab-settings-notifications",
                "Notifications",
            ),
            (Tab::Privacy, "tab-settings-privacy", "Privacy"),
        ]
        .into_iter()
        .map(|(which, id, label)| {
            tab(id, label, self.tab == which, cx)
                .on_click(cx.listener(move |this, _, _, cx| this.choose(which, cx)))
        });

        v_flex()
            .id("settings")
            .test_support()
            .track_focus(&self.focus)
            .h(px(540.))
            .gap_3()
            .child(tab_bar(cx).px_0().children(tabs))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("settings-scroll")
                            .test_support()
                            .track_scroll(&self.scroll)
                            .size_full()
                            .overflow_y_scroll()
                            .pr_2()
                            .child(content),
                    )
                    .vertical_scrollbar(&self.scroll),
            )
    }
}
