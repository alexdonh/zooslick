//! Everything the window shows of one account.

use gpui_kit::{
    component::{
        ActiveTheme,
        resizable::{h_resizable, resizable_panel},
        v_flex,
    },
    prelude::*,
    *,
};
use zoolip_core::{
    Result,
    vm::{TimelineStart, TimelineTarget},
};

use crate::{
    accounts::Accounts,
    core, log_error,
    sidebar::{Sidebar, SidebarEvent},
    timeline::{TimelineEvent, TimelineView},
};

const SIDEBAR_WIDTH: &str = "sidebar_width";

pub struct AccountView {
    id: i64,
    sidebar: Entity<Sidebar>,
    sidebar_width: Pixels,
    timeline: Option<(Entity<TimelineView>, Subscription)>,
    _sidebar_events: Subscription,
}

impl AccountView {
    /// Fails until the account is connected.
    pub fn new(id: i64, window: &mut Window, cx: &mut App) -> Result<Entity<Self>> {
        let core = core(cx);
        let updates = core.sidebar(id)?;
        let width = core.setting(SIDEBAR_WIDTH)?.and_then(|w| w.parse().ok());
        Ok(cx.new(|cx| {
            let sidebar = cx.new(|cx| Sidebar::new(id, updates, cx));
            Self {
                id,
                _sidebar_events: cx.subscribe_in(&sidebar, window, Self::sidebar_event),
                sidebar,
                sidebar_width: px(width.unwrap_or(260.)),
                timeline: None,
            }
        }))
    }

    fn sidebar_event(
        &mut self,
        _: &Entity<Sidebar>,
        event: &SidebarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SidebarEvent::Open(target) => {
                self.open(target.clone(), TimelineStart::FirstUnread, window, cx);
            }
            SidebarEvent::Collapse(section, is_collapsed) => {
                log_error(core(cx).collapse_section(self.id, section, *is_collapsed));
            }
        }
    }

    fn open(
        &mut self,
        target: TimelineTarget,
        start: TimelineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.show_open(&target, cx));
        let current = self.timeline.as_ref().map(|(view, _)| view.read(cx));
        let is_open = current.is_some_and(|view| *view.target() == target);
        if is_open && start == TimelineStart::FirstUnread {
            return;
        }
        match TimelineView::open(self.id, target, start, window, cx) {
            Ok(view) => {
                let events = cx.subscribe_in(&view, window, Self::timeline_event);
                self.timeline = Some((view, events));
            }
            Err(e) => Accounts::notify(&e, cx),
        }
        cx.notify();
    }

    fn timeline_event(
        &mut self,
        _: &Entity<TimelineView>,
        event: &TimelineEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TimelineEvent::Moved(target) => self
                .sidebar
                .update(cx, |sidebar, cx| sidebar.show_open(target, cx)),
            TimelineEvent::Open(target, start) => self.open(target.clone(), *start, window, cx),
        }
    }
}

impl Render for AccountView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.timeline {
            Some((view, _)) => view.clone().into_any_element(),
            None => v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .text_color(cx.theme().muted_foreground)
                .child("Pick a channel or a conversation.")
                .into_any_element(),
        };
        h_resizable("account")
            .child(
                resizable_panel()
                    .size(self.sidebar_width)
                    .size_range(px(200.)..px(400.))
                    .child(self.sidebar.clone()),
            )
            .child(resizable_panel().child(content))
            .on_resize(|state, _, cx| {
                if let Some(width) = state.read(cx).sizes().first() {
                    let width = f32::from(*width).to_string();
                    log_error(core(cx).set_setting(SIDEBAR_WIDTH, &width));
                }
            })
    }
}
