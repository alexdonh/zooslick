//! A thread beside its channel. Opening it changes nothing on the server: the thread starts
//! with the first reply.

use std::sync::Arc;

use gpui_kit::{
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        menu::{DropdownMenu, PopupMenuItem},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslack_core::{
    Core, Result,
    vm::{ThreadLevel, TimelineStart, TimelineTarget},
};

use crate::{
    account_view::follow_composer,
    channel_tabs::{tab, tab_bar},
    composer::Composer,
    core,
    files::{ConversationFilesView, FilesEvent},
    icons::IconName,
    message_details::MessageDetails,
    timeline::{TimelineEvent, TimelineView},
};

actions!(thread_pane, [Close]);

pub enum ThreadEvent {
    Close,
    /// A link leads there.
    Open(TimelineTarget, TimelineStart),
    OpenMessage(u64),
    OpenMyFiles,
}

pub struct ThreadPane {
    account: i64,
    timeline: Entity<TimelineView>,
    composer: Entity<Composer>,
    /// Files tab shown in place of the thread messages when active.
    files: Option<(Entity<ConversationFilesView>, Subscription)>,
    /// What the person wants to call a new thread.
    name: Entity<InputState>,
    /// Shown while that is empty.
    automatic: Option<String>,
    /// The new name for a thread that exists.
    rename: Option<(Entity<InputState>, Subscription)>,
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
                files: None,
                automatic: None,
                rename: None,
                _events: [
                    follow_composer(&timeline, &composer, window, cx),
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

    pub fn composer(&self, cx: &App) -> FocusHandle {
        self.composer.focus_handle(cx)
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
            TimelineEvent::Write(text) => self
                .composer
                .update(cx, |composer, cx| composer.restore(text, window, cx)),
            TimelineEvent::Open(target, start) => {
                cx.emit(ThreadEvent::Open(target.clone(), *start));
            }
            // it is this one
            TimelineEvent::OpenThread(_) | TimelineEvent::Tab => {}
            TimelineEvent::FocusComposer => self.focus(window, cx),
            TimelineEvent::OpenMessage(id) => cx.emit(ThreadEvent::OpenMessage(*id)),
            TimelineEvent::OpenMyFiles => cx.emit(ThreadEvent::OpenMyFiles),
            // only its header, which a pane does not have
            TimelineEvent::Details(_) => {}
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rename.take().is_some() {
            self.focus(window, cx);
            return cx.notify();
        }
        let stopped = self
            .timeline
            .update(cx, |timeline, cx| timeline.cancel_edit(window, cx));
        if !stopped {
            cx.emit(ThreadEvent::Close);
        }
    }

    /// Does something with the thread on the server and says when that fails.
    fn perform<F: Future<Output = Result<()>> + 'static>(
        &self,
        cx: &mut Context<Self>,
        work: impl FnOnce(Arc<Core>, i64, u64, String) -> F + 'static,
    ) {
        let TimelineTarget::Topic { channel_id, topic } = self.target(cx).clone() else {
            return;
        };
        self.timeline.update(cx, |timeline, cx| {
            timeline.perform(|core, account| work(core, account, channel_id, topic), cx);
        });
    }

    fn start_rename(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name.to_owned()));
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.set_selected_range(0..name.len(), cx);
        });
        let events = cx.subscribe_in(&input, window, |this, input, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let name = input.read(cx).value().to_string();
                this.perform(cx, |core, account, channel, topic| async move {
                    core.rename_thread(account, channel, topic, name).await
                });
                this.close(window, cx);
            }
        });
        self.rename = Some((input, events));
        cx.notify();
    }

    fn menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        Button::new("thread-menu")
            .ghost()
            .small()
            .icon(IconName::Ellipsis)
            .accessibility_label("Thread options")
            .tooltip("Thread options")
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, cx| {
                let pane = this.read(cx);
                let state = core(cx).thread_state(pane.account, pane.target(cx));
                let Some(state) = state.ok().flatten() else {
                    return menu;
                };
                let level = |label: &'static str, level: ThreadLevel| {
                    let this = this.clone();
                    PopupMenuItem::new(label).on_click(move |_, _, cx| {
                        this.update(cx, |this, cx| {
                            this.perform(cx, move |core, account, channel, topic| async move {
                                core.set_thread_level(account, channel, topic, level).await
                            });
                        });
                    })
                };
                let follow = match state.level {
                    ThreadLevel::Followed => level("Unfollow thread", ThreadLevel::Default),
                    _ => level("Follow thread", ThreadLevel::Followed),
                };
                let mute = match state.level {
                    ThreadLevel::Muted => level("Unmute thread", ThreadLevel::Default),
                    _ => level("Mute thread", ThreadLevel::Muted),
                };
                let (is_resolved, name) = (state.is_resolved, state.name);
                let resolve = PopupMenuItem::new(match is_resolved {
                    true => "Mark as not resolved",
                    false => "Mark as resolved",
                });
                let (for_resolve, for_rename) = (this.clone(), this.clone());
                menu.item(follow)
                    .item(mute)
                    .when(state.can_resolve || state.can_rename, |menu| {
                        menu.separator()
                    })
                    .when(state.can_resolve, |menu| {
                        menu.item(resolve.on_click(move |_, _, cx| {
                            for_resolve.update(cx, |this, cx| {
                                this.perform(cx, move |core, account, channel, topic| async move {
                                    core.resolve_thread(account, channel, topic, !is_resolved)
                                        .await
                                });
                            });
                        }))
                    })
                    .when(state.can_rename, |menu| {
                        let rename = PopupMenuItem::new("Rename thread…");
                        menu.item(rename.on_click(move |_, window, cx| {
                            for_rename.update(cx, |this, cx| this.start_rename(&name, window, cx));
                        }))
                    })
            })
    }

    fn show_files(&mut self, show: bool, window: &mut Window, cx: &mut Context<Self>) {
        if show == self.files.is_some() {
            return;
        }
        self.files = None;
        if show {
            let target = self.target(cx).clone();
            let view = ConversationFilesView::open(self.account, target, cx);
            view.focus_handle(cx).focus(window, cx);
            let events = cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
                FilesEvent::Open(target, start) => {
                    if target == this.target(cx) {
                        this.show_files(false, window, cx);
                    } else {
                        cx.emit(ThreadEvent::Open(target.clone(), *start));
                    }
                }
                FilesEvent::OpenMessage(id) => cx.emit(ThreadEvent::OpenMessage(*id)),
                FilesEvent::OpenMyFiles => cx.emit(ThreadEvent::OpenMyFiles),
            });
            self.files = Some((view, events));
        } else {
            self.focus(window, cx);
        }
        cx.notify();
    }

    fn tabs(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        if matches!(self.target(cx), TimelineTarget::NewThread { .. }) {
            return None;
        }
        let shows_files = self.files.is_some();
        Some(
            tab_bar(cx)
                .child(
                    tab("thread-tab-messages", "Messages", !shows_files, cx).on_click(
                        cx.listener(|this, _, window, cx| this.show_files(false, window, cx)),
                    ),
                )
                .child(tab("thread-tab-files", "Files", shows_files, cx).on_click(
                    cx.listener(|this, _, window, cx| this.show_files(true, window, cx)),
                )),
        )
    }

    fn header(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let target = self.target(cx);
        let title = core(cx).title(self.account, target).ok();
        let (channel, topic) = title.map(|t| (t.name, t.topic)).unwrap_or_default();
        let is_new = matches!(target, TimelineTarget::NewThread { .. });
        let summarize = match target {
            TimelineTarget::Topic { channel_id, topic }
                if !topic.is_empty()
                    && core(cx).can_summarize_topics(self.account).unwrap_or(false) =>
            {
                Some((*channel_id, topic.clone()))
            }
            _ => None,
        };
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
                    .children(summarize.map(|(channel_id, topic)| {
                        Button::new("summarize-thread")
                            .ghost()
                            .small()
                            .icon(IconName::Sparkles)
                            .accessibility_label("Summarize thread")
                            .tooltip("Summarize thread")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let open = std::rc::Rc::new({
                                    let pane = cx.weak_entity();
                                    move |target, start, _: &mut Window, cx: &mut App| {
                                        let _ = pane.update(cx, |_, cx| {
                                            cx.emit(ThreadEvent::Open(target, start));
                                        });
                                    }
                                });
                                MessageDetails::summary(
                                    this.account,
                                    channel_id,
                                    topic.clone(),
                                    open,
                                    window,
                                    cx,
                                );
                            }))
                    }))
                    .when(!is_new, |line| line.child(self.menu(cx)))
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
                        _ if self.rename.is_some() => div()
                            .flex_1()
                            .children(self.rename.as_ref().map(|(name, _)| {
                                Input::new(name)
                                    .id("rename-thread")
                                    .small()
                                    .aria_label("New name of the thread")
                            }))
                            .into_any_element(),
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
            .children(self.tabs(cx))
            .when(is_linked && self.files.is_none(), |pane| {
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
            .map(|pane| match &self.files {
                Some((files, _)) => pane.child(div().flex_1().min_h_0().child(files.clone())),
                None => pane
                    .child(div().flex_1().min_h_0().child(self.timeline.clone()))
                    .child(self.composer.clone()),
            })
    }
}
