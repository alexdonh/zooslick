//! A thread beside its channel. Opening it changes nothing on the server: the thread starts
//! with the first reply.

use gpui_kit::{
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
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
    account_view::shows_sent,
    composer::Composer,
    core,
    icons::IconName,
    key,
    timeline::{TimelineEvent, TimelineView},
};

actions!(thread_pane, [Close]);

/// Comes before the keys of the composer, which closes its suggestions first.
pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        key("escape", Close, Some("ThreadPane"), cx),
        key("escape", Close, Some("ThreadPane > Composer > Input"), cx),
    ]);
}

pub enum ThreadEvent {
    Close,
    /// A link leads there.
    Open(TimelineTarget, TimelineStart),
}

pub struct ThreadPane {
    account: i64,
    timeline: Entity<TimelineView>,
    composer: Entity<Composer>,
    /// What the person wants to call a new thread.
    name: Entity<InputState>,
    /// Shown while that is empty.
    automatic: Option<String>,
    _events: [Subscription; 4],
}

impl EventEmitter<ThreadEvent> for ThreadPane {}

impl ThreadPane {
    pub fn open(
        account: i64,
        target: TimelineTarget,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<Self>> {
        let start = TimelineStart::FirstUnread;
        let timeline = TimelineView::open(account, target.clone(), start, window, cx)?;
        timeline.update(cx, |timeline, _| timeline.is_pane = true);
        let composer = Composer::new(account, target, window, cx)?;
        composer.focus_handle(cx).focus(window, cx);
        Ok(cx.new(|cx| {
            let name = cx.new(|cx| InputState::new(window, cx));
            Self {
                account,
                automatic: None,
                _events: [
                    shows_sent(&timeline, &composer, cx),
                    cx.subscribe_in(&timeline, window, Self::timeline_event),
                    // it learns the name with the first messages
                    cx.observe_in(&timeline, window, |this, _, window, cx| {
                        this.find_name(window, cx);
                    }),
                    cx.subscribe(&name, |this, name, event, cx| {
                        if let InputEvent::Change = event {
                            let name = name.read(cx).value();
                            this.composer.read(cx).set_thread_name(&name);
                        }
                    }),
                ],
                timeline,
                composer,
                name,
            }
        }))
    }

    pub fn target<'a>(&self, cx: &'a App) -> &'a TimelineTarget {
        self.timeline.read(cx).target()
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.composer.focus_handle(cx).focus(window, cx);
    }

    fn find_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let automatic = self.timeline.read(cx).new_thread_name();
        if automatic != self.automatic {
            let shown = automatic.clone().unwrap_or_default();
            self.name
                .update(cx, |name, cx| name.set_placeholder(shown, window, cx));
            self.automatic = automatic;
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
            TimelineEvent::Moved(_) => cx.notify(),
            TimelineEvent::Discarded(text) => self
                .composer
                .update(cx, |composer, cx| composer.restore(text, window, cx)),
            TimelineEvent::Open(target, start) => {
                cx.emit(ThreadEvent::Open(target.clone(), *start));
            }
            // it is this one
            TimelineEvent::OpenThread(_) => {}
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stopped = self
            .timeline
            .update(cx, |timeline, cx| timeline.cancel_edit(window, cx));
        if !stopped {
            cx.emit(ThreadEvent::Close);
        }
    }

    fn header(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let target = self.target(cx);
        let title = core(cx).title(self.account, target).ok();
        let (channel, topic) = title.map(|t| (t.name, t.topic)).unwrap_or_default();
        let is_new = matches!(target, TimelineTarget::NewThread { .. });
        let close = Button::new("close-thread")
            .ghost()
            .small()
            .icon(IconName::Close)
            .accessibility_label("Close thread")
            .tooltip("Close (Esc)")
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        v_flex()
            .flex_none()
            .border_b_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .h(px(48.))
                    .pl_5()
                    .pr_3()
                    .gap_2()
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .child("Thread"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(theme.muted_foreground)
                            .child(format!("#{channel}")),
                    )
                    .child(close),
            )
            .child(
                h_flex()
                    .px_5()
                    .pb_2()
                    .gap_2()
                    .text_size(px(13.))
                    .child(
                        div()
                            .flex_none()
                            .text_color(theme.muted_foreground)
                            .child("Name"),
                    )
                    .child(match (is_new, topic) {
                        (true, _) => Input::new(&self.name)
                            .id("thread-name")
                            .small()
                            .aria_label("Name of the thread")
                            .into_any_element(),
                        (false, topic) => {
                            let topic = topic.unwrap_or_default();
                            div()
                                .id("thread-topic")
                                .test_support()
                                .role(Role::Heading)
                                .aria_label(topic.clone())
                                .min_w_0()
                                .truncate()
                                .px_2()
                                .rounded(px(4.))
                                .bg(theme.muted)
                                .child(topic)
                                .into_any_element()
                        }
                    }),
            )
    }
}

impl Render for ThreadPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let is_linked = self.timeline.read(cx).is_linked;
        let notice = "Started a linked thread; you can't move this message.";
        v_flex()
            .id("thread-pane")
            .test_support()
            .role(Role::Complementary)
            .aria_label("Thread")
            .key_context("ThreadPane")
            .on_action(cx.listener(|this, _: &Close, window, cx| this.close(window, cx)))
            .size_full()
            .bg(theme.background)
            .child(self.header(cx))
            .when(is_linked, |pane| {
                pane.child(
                    div()
                        .id("linked-thread")
                        .test_support()
                        .role(Role::Status)
                        .aria_label(notice)
                        .flex_none()
                        .px_5()
                        .py_2()
                        .text_size(px(13.))
                        .bg(theme.muted)
                        .child(notice),
                )
            })
            .child(div().flex_1().min_h_0().child(self.timeline.clone()))
            .child(self.composer.clone())
    }
}
