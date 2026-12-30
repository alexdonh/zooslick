//! Tabs of a channel or thread: Messages, Threads (channels only), and Files.

use gpui_kit::{
    base::ObservedElement,
    component::{ActiveTheme, Icon, Sizable, h_flex},
    prelude::*,
    *,
};
use zooslack_core::vm::{ThreadScope, TimelineTarget};

use crate::{
    accounts::Accounts,
    files::{ConversationFilesView, FilesEvent},
    icons::IconName,
    threads_view::{OpenThread, ThreadsView},
    timeline::{TimelineEvent, TimelineTab, TimelineView},
};

/// The caller adds what a click does.
pub(crate) fn tab(
    id: &'static str,
    text: &'static str,
    is_open: bool,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let theme = cx.theme();
    let (foreground, muted) = (theme.foreground, theme.muted);
    div()
        .id(id)
        .test_support()
        .role(Role::Tab)
        .aria_label(text)
        .aria_selected(is_open)
        .tab_index(0)
        .px_2()
        .h_full()
        .flex()
        .items_center()
        .border_b_2()
        .border_color(transparent_black())
        .cursor_pointer()
        .text_size(px(13.))
        .font_weight(FontWeight::BOLD)
        .text_color(theme.muted_foreground)
        .when(is_open, |tab| {
            tab.text_color(theme.foreground).border_color(theme.primary)
        })
        .hover(move |style| style.text_color(foreground))
        .focus_visible(move |style| style.bg(muted))
        .child(text)
}

pub(crate) fn tab_bar(cx: &App) -> Stateful<Div> {
    h_flex()
        .id("tabs")
        .role(Role::TabList)
        .flex_none()
        .h(px(34.))
        .px_3()
        .gap_1()
        .border_b_1()
        .border_color(cx.theme().border)
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum TabKind {
    Messages,
    Threads,
    Files,
}

impl TimelineView {
    fn channel(&self) -> Option<u64> {
        match self.target() {
            TimelineTarget::Topic { channel_id, topic } if topic.is_empty() => Some(*channel_id),
            _ => None,
        }
    }

    fn has_files_tab(&self) -> bool {
        matches!(self.target(), TimelineTarget::Topic { .. })
    }

    pub(crate) fn tab_kind(&self) -> TabKind {
        match &self.tab {
            TimelineTab::Messages => TabKind::Messages,
            TimelineTab::Threads(..) => TabKind::Threads,
            TimelineTab::Files(..) => TabKind::Files,
        }
    }

    pub(crate) fn show_tab(&mut self, which: TabKind, window: &mut Window, cx: &mut Context<Self>) {
        if which == self.tab_kind() {
            return;
        }
        self.tab = TimelineTab::Messages;
        match which {
            TabKind::Messages => {}
            TabKind::Threads => {
                if let Some(channel) = self.channel() {
                    match ThreadsView::open(self.account, ThreadScope::Channel(channel), cx) {
                        Ok(view) => {
                            view.focus_handle(cx).focus(window, cx);
                            let events = cx.subscribe(&view, |_, _, OpenThread(target), cx| {
                                cx.emit(TimelineEvent::OpenThread(target.clone()));
                            });
                            self.tab = TimelineTab::Threads(view, events);
                        }
                        Err(e) => Accounts::notify(&e, cx),
                    }
                }
            }
            TabKind::Files => {
                let target = self.target().clone();
                let view = ConversationFilesView::open(self.account, target, cx);
                view.focus_handle(cx).focus(window, cx);
                let events =
                    cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
                        FilesEvent::Open(target, start) => {
                            if target == this.target() {
                                this.show_tab(TabKind::Messages, window, cx);
                            }
                            cx.emit(TimelineEvent::Open(target.clone(), *start));
                        }
                        FilesEvent::OpenMessage(id) => {
                            cx.emit(TimelineEvent::OpenMessage(*id));
                        }
                        FilesEvent::OpenMyFiles => cx.emit(TimelineEvent::OpenMyFiles),
                    });
                self.tab = TimelineTab::Files(view, events);
            }
        }
        cx.emit(TimelineEvent::Tab);
        cx.notify();
    }

    /// Channels get Messages, Threads and Files; named topics get Messages and Files.
    pub(crate) fn tabs(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        if !self.has_files_tab() {
            return None;
        }
        let is_channel = self.channel().is_some();
        let current = self.tab_kind();
        let item = |id, text, which: TabKind| {
            tab(id, text, current == which, cx).on_click(cx.listener(move |this, _, window, cx| {
                this.show_tab(which, window, cx);
            }))
        };
        Some(
            tab_bar(cx)
                .child(item("tab-messages", "Messages", TabKind::Messages))
                .when(is_channel, |bar| {
                    bar.child(item("tab-threads", "Threads", TabKind::Threads))
                })
                .child(item("tab-files", "Files", TabKind::Files)),
        )
    }

    /// Old threads stay high up in the channel, so nobody would see that something is new.
    pub(crate) fn new_replies_bar(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let count = self.new_replies;
        if count == 0 || !self.shows_messages() {
            return None;
        }
        let theme = cx.theme();
        let text = match count {
            1 => "1 thread with new replies".to_owned(),
            _ => format!("{count} threads with new replies"),
        };
        Some(
            h_flex()
                .id("new-replies")
                .test_support()
                .role(Role::Button)
                .aria_label(text.clone())
                .tab_index(0)
                .flex_none()
                .h(px(32.))
                .px_5()
                .gap_2()
                .cursor_pointer()
                .bg(theme.muted)
                .text_size(px(13.))
                .text_color(theme.link)
                .hover(|style| style.underline())
                .focus_visible(|style| style.underline())
                .child(Icon::new(IconName::MessageSquareText).small())
                .child(text)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.show_tab(TabKind::Threads, window, cx);
                })),
        )
    }
}
