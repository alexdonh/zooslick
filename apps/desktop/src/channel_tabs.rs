//! The messages of a channel, or its threads.

use gpui_kit::{
    base::ObservedElement,
    component::{ActiveTheme, Icon, Sizable, h_flex},
    prelude::*,
    *,
};
use zoolip_core::vm::{ThreadScope, TimelineTarget};

use crate::{
    accounts::Accounts,
    icons::IconName,
    threads_view::{OpenThread, ThreadsView},
    timeline::{TimelineEvent, TimelineView},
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

impl TimelineView {
    fn channel(&self) -> Option<u64> {
        match self.target() {
            TimelineTarget::Topic { channel_id, topic } if topic.is_empty() => Some(*channel_id),
            _ => None,
        }
    }

    pub(crate) fn show_threads(&mut self, show: bool, window: &mut Window, cx: &mut Context<Self>) {
        if show == self.threads.is_some() {
            return;
        }
        self.threads = None;
        if let Some(channel) = self.channel().filter(|_| show) {
            match ThreadsView::open(self.account, ThreadScope::Channel(channel), cx) {
                Ok(view) => {
                    view.focus_handle(cx).focus(window, cx);
                    let events = cx.subscribe(&view, |_, _, OpenThread(target), cx| {
                        cx.emit(TimelineEvent::OpenThread(target.clone()));
                    });
                    self.threads = Some((view, events));
                }
                Err(e) => Accounts::notify(&e, cx),
            }
        }
        cx.emit(TimelineEvent::Tab);
        cx.notify();
    }

    /// Only a channel has them.
    pub(crate) fn tabs(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        self.channel()?;
        let tab = |id, text, shows_threads: bool| {
            let is_open = self.threads.is_some() == shows_threads;
            tab(id, text, is_open, cx).on_click(cx.listener(move |this, _, window, cx| {
                this.show_threads(shows_threads, window, cx);
            }))
        };
        Some(
            tab_bar(cx)
                .child(tab("tab-messages", "Messages", false))
                .child(tab("tab-threads", "Threads", true)),
        )
    }

    /// Old threads stay high up in the channel, so nobody would see that something is new.
    pub(crate) fn new_replies_bar(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let count = self.new_replies;
        if count == 0 || self.threads.is_some() {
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
                .on_click(cx.listener(|this, _, window, cx| this.show_threads(true, window, cx))),
        )
    }
}
