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
use zoolip_core::{Result, vm::TimelineTarget};

use crate::{
    core, log_error,
    sidebar::{Sidebar, SidebarEvent},
};

const SIDEBAR_WIDTH: &str = "sidebar_width";

pub struct AccountView {
    id: i64,
    sidebar: Entity<Sidebar>,
    sidebar_width: Pixels,
    open: Option<TimelineTarget>,
    _subscriptions: Vec<Subscription>,
}

impl AccountView {
    /// Fails until the account is connected.
    pub fn new(id: i64, cx: &mut App) -> Result<Entity<Self>> {
        let core = core(cx);
        let updates = core.sidebar(id)?;
        let width = core.setting(SIDEBAR_WIDTH)?.and_then(|w| w.parse().ok());
        Ok(cx.new(|cx| {
            let sidebar = cx.new(|cx| Sidebar::new(id, updates, cx));
            Self {
                id,
                _subscriptions: vec![cx.subscribe(&sidebar, Self::sidebar_event)],
                sidebar,
                sidebar_width: px(width.unwrap_or(260.)),
                open: None,
            }
        }))
    }

    fn sidebar_event(&mut self, _: Entity<Sidebar>, event: &SidebarEvent, cx: &mut Context<Self>) {
        match event {
            SidebarEvent::Open(target) => {
                self.sidebar
                    .update(cx, |sidebar, cx| sidebar.show_open(target, cx));
                self.open = Some(target.clone());
                cx.notify();
            }
            SidebarEvent::Collapse(section, is_collapsed) => {
                log_error(core(cx).collapse_section(self.id, section, *is_collapsed));
            }
        }
    }
}

impl Render for AccountView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let open = match &self.open {
            None => "Pick a channel or a conversation.".to_string(),
            Some(target) => format!("{target:?}"),
        };
        h_resizable("account")
            .child(
                resizable_panel()
                    .size(self.sidebar_width)
                    .size_range(px(200.)..px(400.))
                    .child(self.sidebar.clone()),
            )
            .child(
                resizable_panel().child(
                    v_flex()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .text_color(muted)
                        .child(open),
                ),
            )
            .on_resize(|state, _, cx| {
                if let Some(width) = state.read(cx).sizes().first() {
                    let width = f32::from(*width).to_string();
                    log_error(core(cx).set_setting(SIDEBAR_WIDTH, &width));
                }
            })
    }
}
