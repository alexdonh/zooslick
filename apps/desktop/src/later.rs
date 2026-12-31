//! Reminders about messages. Saved messages are beside them.

use gpui_kit::{
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::{
    content::plain_text,
    vm::{ReminderRow, TimelineStart},
};

use crate::{
    accounts::Accounts,
    core,
    icons::IconName,
    list_page::{CardList, CardRow, PageEvent, request},
    message_card::{card, day_and_time},
};

impl CardRow for ReminderRow {
    const NAME: &'static str = "Reminders";
    const NOTHING: &'static str =
        "Choose \"Remind me about this\" in the menu of a message to come back to it.";

    fn card(&self, list: &CardList<Self>, cx: &Context<CardList<Self>>) -> AnyElement {
        let (id, message_id, account) = (self.id, self.message_id, list.account);
        let time = day_and_time(self.deliver_at);
        let time = match self.failed {
            true => format!("Zulip could not remind you: {time}"),
            false => time,
        };
        let theme = cx.theme();
        let delete = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            let core = core(cx);
            request(async move { core.delete_reminder(account, id).await }, cx);
        };
        card(("reminder", id), false, cx)
            .role(Role::Button)
            .aria_label(format!("{time}: {}", plain_text(&self.content)))
            .tab_index(0)
            .cursor_pointer()
            .hover(|style| style.border_color(theme.muted_foreground))
            .focus_visible(|style| style.border_color(theme.ring))
            .on_click(cx.listener(move |_, _, _, cx| open(account, message_id, cx)))
            .child(
                h_flex()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::BOLD)
                            .when(self.failed, |time| time.text_color(theme.danger))
                            .child(time),
                    )
                    .child(
                        Button::new(("delete-reminder", id))
                            .ghost()
                            .small()
                            .icon(IconName::Trash)
                            .accessibility_label("Delete reminder")
                            .tooltip("Delete reminder")
                            .on_click(delete),
                    ),
            )
            .child(list.content(format!("reminder-{id}"), &self.content, cx))
            .into_any_element()
    }
}

/// It can be somewhere else than when the reminder was made.
fn open(account: i64, message_id: u64, cx: &mut Context<CardList<ReminderRow>>) {
    let core = core(cx);
    cx.spawn(async move |this, cx| {
        let target = core.find_message(account, message_id).await;
        let _ = this.update(cx, |_, cx| match target {
            Ok(target) => cx.emit(PageEvent::Open(target, TimelineStart::Message(message_id))),
            Err(e) => Accounts::notify(&e, cx),
        });
    })
    .detach();
}
