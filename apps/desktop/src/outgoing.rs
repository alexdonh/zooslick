//! Drafts, and messages that the server sends later. Sent messages are beside them.

use gpui_kit::{
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        menu::DropdownMenu,
    },
    prelude::*,
    *,
};
use zooslack_core::{
    content::plain_text,
    vm::{DraftId, DraftRow, ScheduledRow, TimelineStart},
};

use crate::{
    core,
    icons::IconName,
    list_page::{CardList, CardRow, PageEvent, Source, confirm_delete, request},
    message_card::{card, day_and_time, place_line},
    when::time_menu,
};

fn button(id: impl Into<ElementId>, icon: IconName, label: &'static str) -> Button {
    let button = Button::new(id).ghost().small().icon(icon);
    button.accessibility_label(label).tooltip(label)
}

impl CardRow for DraftRow {
    const NAME: &'static str = "Drafts";
    const NOTHING: &'static str = "What you write and do not send stays here.";

    fn card(&self, list: &CardList<Self>, cx: &Context<CardList<Self>>) -> AnyElement {
        let theme = cx.theme();
        let (account, when) = (list.account, day_and_time(self.updated_at));
        let place = match &self.place {
            Some(place) => place_line(place, place.topic.clone().map(|t| t.into_any_element()), cx),
            None => h_flex()
                .text_color(theme.muted_foreground)
                .child("To nobody yet"),
        };
        let name = self.place.as_ref().map(|place| match &place.topic {
            Some(topic) => format!("{}, {topic}", place.name),
            None => place.name.clone(),
        });
        let name = name.unwrap_or("nobody yet".into());
        let id = match &self.id {
            DraftId::Here(key) => format!("draft-{key}"),
            DraftId::Server(id) => format!("server-draft-{id}"),
        };
        let event = self.target.clone().map(|target| match &self.id {
            // its text field has it already
            DraftId::Here(_) => PageEvent::Open(target, TimelineStart::FirstUnread),
            id => PageEvent::Write {
                target,
                text: self.text.clone(),
                source: Source::Draft(id.clone()),
            },
        });
        let copy = {
            let text = self.text.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
            }
        };
        let delete = {
            let id = self.id.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                let id = id.clone();
                let delete = move |cx: &mut App| {
                    let (core, id) = (core(cx), id.clone());
                    request(async move { core.delete_draft(account, &id) }, cx);
                };
                confirm_delete("Delete this draft?", delete, window, cx);
            }
        };
        card(SharedString::from(id.clone()), false, cx)
            .aria_label(format!("To {name}, {when}: {}", self.text))
            .map(|card| match event {
                Some(event) => card
                    .role(Role::Button)
                    .tab_index(0)
                    .cursor_pointer()
                    .hover(|style| style.border_color(theme.muted_foreground))
                    .focus_visible(|style| style.border_color(theme.ring))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(event.clone()))),
                None => card.role(Role::Group),
            })
            .child(
                h_flex()
                    .gap_2()
                    .child(place.flex_1().min_w_0())
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(theme.muted_foreground)
                            .child(when),
                    )
                    .child(button(format!("copy-{id}"), IconName::Copy, "Copy text").on_click(copy))
                    .child(
                        button(format!("delete-{id}"), IconName::Trash, "Delete draft")
                            .on_click(delete),
                    ),
            )
            .child(div().line_clamp(4).child(self.text.clone()))
            .into_any_element()
    }
}

impl CardRow for ScheduledRow {
    const NAME: &'static str = "Scheduled messages";
    const NOTHING: &'static str =
        "Write a message and choose a time with the button beside Send to have it sent later.";

    fn card(&self, list: &CardList<Self>, cx: &Context<CardList<Self>>) -> AnyElement {
        let theme = cx.theme();
        let (id, account) = (self.id, list.account);
        let time = day_and_time(self.deliver_at);
        let time = match self.failed {
            true => format!("Could not be sent: {time}"),
            false => time,
        };
        let topic = self.place.topic.clone();
        let edit = PageEvent::Write {
            target: self.target.clone(),
            text: self.text.clone(),
            source: Source::Scheduled(id),
        };
        let delete = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            let delete = move |cx: &mut App| {
                let core = core(cx);
                request(async move { core.delete_scheduled(account, id).await }, cx);
            };
            confirm_delete("Delete this scheduled message?", delete, window, cx);
        };
        let change = button(
            ("change-time", id),
            IconName::CalendarClock,
            "Change the time",
        );
        let change = change.dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            time_menu(menu, "Send at", move |at, _, cx| {
                let core = core(cx);
                request(async move { core.reschedule(account, id, at).await }, cx);
            })
        });
        let content = plain_text(&self.content);
        card(("scheduled", id), false, cx)
            .role(Role::Group)
            .aria_label(format!("{time}, to {}: {content}", self.place.name))
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::BOLD)
                            .when(self.failed, |time| time.text_color(theme.danger))
                            .child(time),
                    )
                    .child(change)
                    .child(
                        button(("edit-scheduled", id), IconName::Pencil, "Edit")
                            .on_click(cx.listener(move |_, _, _, cx| cx.emit(edit.clone()))),
                    )
                    .child(
                        button(("delete-scheduled", id), IconName::Trash, "Delete")
                            .on_click(delete),
                    ),
            )
            .child(place_line(
                &self.place,
                topic.map(|topic| topic.into_any_element()),
                cx,
            ))
            .child(list.content(format!("scheduled-{id}"), &self.content, cx))
            .into_any_element()
    }
}
