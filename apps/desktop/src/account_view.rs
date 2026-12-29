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
    vm::{ThreadScope, TimelineStart, TimelineTarget},
};

use crate::{
    accounts::Accounts,
    composer::{Composer, Sent},
    core, log_error,
    sidebar::{Sidebar, SidebarEvent},
    thread_pane::{ThreadEvent, ThreadPane},
    threads_view::{OpenThread, ThreadsView},
    timeline::{TimelineEvent, TimelineView},
};

const SIDEBAR_WIDTH: &str = "sidebar_width";
const THREAD_WIDTH: &str = "thread_width";
/// In a narrower window a thread takes the place of its channel.
const WIDE: Pixels = px(900.);

pub struct AccountView {
    id: i64,
    sidebar: Entity<Sidebar>,
    sidebar_width: Pixels,
    thread: Option<(Entity<ThreadPane>, Subscription)>,
    thread_width: Pixels,
    /// In place of a conversation.
    threads: Option<(Entity<ThreadsView>, Subscription)>,
    /// Of what is open.
    parts: Option<Parts>,
    _sidebar_events: Subscription,
}

struct Parts {
    timeline: Entity<TimelineView>,
    composer: Entity<Composer>,
    _events: [Subscription; 2],
}

impl AccountView {
    /// Fails until the account is connected.
    pub fn new(id: i64, window: &mut Window, cx: &mut App) -> Result<Entity<Self>> {
        let core = core(cx);
        let updates = core.sidebar(id)?;
        let sidebar_width = width(SIDEBAR_WIDTH, 260., cx);
        Ok(cx.new(|cx| {
            let sidebar = cx.new(|cx| Sidebar::new(id, updates, cx));
            Self {
                id,
                _sidebar_events: cx.subscribe_in(&sidebar, window, Self::sidebar_event),
                sidebar,
                sidebar_width,
                thread: None,
                thread_width: px(0.),
                threads: None,
                parts: None,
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
            SidebarEvent::OpenThreads => self.open_threads(window, cx),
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
        let current = self.parts.as_ref().map(|parts| parts.timeline.read(cx));
        let is_open = current.is_some_and(|view| *view.target() == target);
        if is_open && start == TimelineStart::FirstUnread {
            if self.threads.take().is_some() {
                self.close_thread(window, cx);
            }
            return;
        }
        let mut open = || {
            let timeline = TimelineView::open(self.id, target.clone(), start, window, cx)?;
            let composer = Composer::new(self.id, target.clone(), window, cx)?;
            composer.focus_handle(cx).focus(window, cx);
            Ok(Parts {
                _events: [
                    cx.subscribe_in(&timeline, window, Self::timeline_event),
                    shows_sent(&timeline, &composer, cx),
                ],
                timeline,
                composer,
            })
        };
        match open() {
            Ok(parts) => {
                self.parts = Some(parts);
                self.thread = None;
                self.threads = None;
            }
            Err(e) => Accounts::notify(&e, cx),
        }
        cx.notify();
    }

    fn open_threads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.show_threads(cx));
        if self.threads.is_some() {
            return;
        }
        match ThreadsView::open(self.id, ThreadScope::Followed, cx) {
            Ok(view) => {
                view.focus_handle(cx).focus(window, cx);
                let events = cx.subscribe_in(&view, window, |this, _, event, window, cx| {
                    let OpenThread(target) = event;
                    this.open_thread(target.clone(), window, cx);
                });
                self.threads = Some((view, events));
                self.thread = None;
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
            // it can be behind the threads
            TimelineEvent::Moved(target) if self.threads.is_none() => self
                .sidebar
                .update(cx, |sidebar, cx| sidebar.show_open(target, cx)),
            TimelineEvent::Moved(_) => {}
            TimelineEvent::Discarded(text) => {
                if let Some(parts) = &self.parts {
                    parts
                        .composer
                        .update(cx, |composer, cx| composer.restore(text, window, cx));
                }
            }
            TimelineEvent::Open(target, start) => self.open(target.clone(), *start, window, cx),
            TimelineEvent::OpenThread(target) => self.open_thread(target.clone(), window, cx),
            TimelineEvent::Tab => cx.notify(),
        }
    }

    fn open_thread(&mut self, target: TimelineTarget, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((pane, _)) = &self.thread
            && *pane.read(cx).target(cx) == target
        {
            return pane.update(cx, |pane, cx| pane.focus(window, cx));
        }
        match ThreadPane::open(self.id, target, window, cx) {
            Ok(pane) => {
                let events =
                    cx.subscribe_in(&pane, window, |this, _, event, window, cx| match event {
                        ThreadEvent::Close => this.close_thread(window, cx),
                        ThreadEvent::Open(target, start) => {
                            this.open(target.clone(), *start, window, cx);
                        }
                    });
                self.thread = Some((pane, events));
                self.thread_width = width(THREAD_WIDTH, 380., cx);
            }
            Err(e) => Accounts::notify(&e, cx),
        }
        cx.notify();
    }

    fn close_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.thread = None;
        let parts = self.parts.as_ref().map(|parts| {
            let threads = parts.timeline.read(cx).threads.as_ref();
            (parts, threads.map(|(view, _)| view))
        });
        let threads = self.threads.as_ref().map(|(view, _)| view);
        if let Some(threads) = threads.or(parts.and_then(|(_, threads)| threads)) {
            threads.focus_handle(cx).focus(window, cx);
        } else if let Some((parts, _)) = parts {
            parts.composer.focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }
}

/// What someone sends comes into view, also when they read something old.
pub(crate) fn shows_sent(
    timeline: &Entity<TimelineView>,
    composer: &Entity<Composer>,
    cx: &mut App,
) -> Subscription {
    let timeline = timeline.downgrade();
    cx.subscribe(composer, move |_, _: &Sent, cx| {
        let _ = timeline.update(cx, |timeline, cx| timeline.go_to_newest(cx));
    })
}

/// As the person left it.
fn width(key: &str, default: f32, cx: &App) -> Pixels {
    let saved = core(cx).setting(key).ok().flatten();
    px(saved
        .and_then(|width| width.parse().ok())
        .unwrap_or(default))
}

impl Render for AccountView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let thread = self.thread.as_ref().map(|(pane, _)| pane.clone());
        let is_wide = window.viewport_size().width >= WIDE;
        let (thread, instead) = match is_wide {
            true => (thread, None),
            false => (None, thread),
        };
        let content = match &self.parts {
            _ if instead.is_some() => div().size_full().children(instead).into_any_element(),
            _ if self.threads.is_some() => div()
                .size_full()
                .children(self.threads.as_ref().map(|(view, _)| view.clone()))
                .into_any_element(),
            Some(parts) => v_flex()
                .size_full()
                .child(div().flex_1().min_h_0().child(parts.timeline.clone()))
                .when(parts.timeline.read(cx).threads.is_none(), |view| {
                    view.child(parts.composer.clone())
                })
                .into_any_element(),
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
            .children(thread.map(|thread| {
                let divider = cx.theme().border;
                resizable_panel()
                    .size(self.thread_width)
                    .size_range(px(320.)..px(600.))
                    .child(
                        div()
                            .size_full()
                            .border_l_1()
                            .border_color(divider)
                            .child(thread),
                    )
            }))
            .on_resize(|state, _, cx| {
                let sizes = state.read(cx).sizes().clone();
                for (key, width) in [(SIDEBAR_WIDTH, sizes.first()), (THREAD_WIDTH, sizes.get(2))] {
                    if let Some(width) = width {
                        let width = f32::from(*width).to_string();
                        log_error(core(cx).set_setting(key, &width));
                    }
                }
            })
    }
}
