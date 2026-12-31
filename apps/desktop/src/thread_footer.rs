//! What a channel shows of a thread, below the message it starts from.

use gpui_kit::{
    component::{ActiveTheme, h_flex},
    prelude::*,
    *,
};
use zooslick_core::{
    content::{local_clock, local_day},
    vm::ThreadRow,
};

use crate::{
    image_loader::Picture,
    theme,
    timeline::{TimelineEvent, TimelineView},
};

impl TimelineView {
    /// A click opens the thread.
    pub(crate) fn thread_footer(
        &self,
        message_id: u64,
        thread: &ThreadRow,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let replies = replies(thread);
        let last = thread.last_reply.map(|time| {
            let day = match local_day(time).as_str() {
                "Today" => "today".to_owned(),
                "Yesterday" => "yesterday".into(),
                day => day.to_owned(),
            };
            format!("Last reply {day} at {}", local_clock(time))
        });
        let mut label = format!("{}, {replies}", thread.topic);
        if let Some(last) = &last {
            label += &format!(", {last}");
        }
        if thread.unread > 0 {
            label += &format!(", {} unread", thread.unread);
        }
        let pictures = thread.people.iter().map(|person| {
            let picture = Picture::new(self.account, person.avatar_url.clone());
            div().size(px(20.)).child(picture.round(px(4.)))
        });
        h_flex()
            .id(("thread", message_id))
            .test_support()
            .role(Role::Button)
            .aria_label(label)
            .tab_index(0)
            .mt_1()
            .ml(px(-5.))
            .px_1()
            .h(px(30.))
            .max_w(px(600.))
            .gap_2()
            .rounded(px(6.))
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .text_size(px(13.))
            .hover(|style| style.border_color(theme.border).bg(theme.background))
            .focus_visible(|style| style.border_color(theme.ring))
            .when(!thread.people.is_empty(), |footer| {
                footer.child(h_flex().flex_none().gap_1().children(pictures))
            })
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.link)
                    .child(replies),
            )
            .when(thread.unread > 0, |footer| {
                let dot = div().flex_none().size(px(8.)).rounded_full();
                footer.child(dot.bg(theme::badge()))
            })
            .children(last.map(|last| {
                let last = div().flex_none().child(last);
                last.text_color(theme.muted_foreground)
            }))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .px_2()
                    .rounded(px(4.))
                    .bg(theme.muted)
                    .text_color(theme.muted_foreground)
                    .child(thread.topic.clone()),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.open_thread(message_id, cx)))
    }

    pub(crate) fn open_thread(&self, message_id: u64, cx: &mut Context<Self>) {
        if let Some(target) = self.thread(message_id) {
            cx.emit(TimelineEvent::OpenThread(target));
        }
    }
}

fn replies(thread: &ThreadRow) -> String {
    match (thread.replies, thread.is_exact) {
        (0, true) => "Reply".into(),
        (0, false) => "Open thread".into(),
        (1, true) => "1 reply".into(),
        (count, true) => format!("{count} replies"),
        (count, false) => format!("{count}+ replies"),
    }
}
