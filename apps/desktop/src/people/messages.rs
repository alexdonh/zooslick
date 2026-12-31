//! All messages sent by one person.

use gpui_kit::{
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::{
    Result,
    vm::{MessageScope, PersonRow},
};

use super::{ShowPerson, bot_badge};
use crate::{
    core, dialog::follow, image_loader::Picture, list_page::PageEvent, messages_view::MessagesView,
};

pub struct PersonMessagesView {
    account: i64,
    user_id: u64,
    person: Option<PersonRow>,
    messages: Entity<MessagesView>,
    _events: Subscription,
    _changes: Task<()>,
}

impl EventEmitter<PageEvent> for PersonMessagesView {}

impl PersonMessagesView {
    pub fn open(account: i64, user_id: u64, cx: &mut App) -> Result<Entity<Self>> {
        let messages = MessagesView::open(account, MessageScope::Sender(user_id), cx)?;
        let person = core(cx).profile(account, user_id).ok().map(|p| p.person);
        Ok(cx.new(|cx| {
            let events = cx.subscribe(&messages, |_, _, event: &PageEvent, cx| {
                cx.emit(event.clone());
            });
            Self {
                account,
                user_id,
                person,
                messages,
                _events: events,
                _changes: follow(account, Self::refresh, cx),
            }
        }))
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let person = core(cx)
            .profile(self.account, self.user_id)
            .ok()
            .map(|p| p.person);
        if person != self.person {
            self.person = person;
            cx.notify();
        }
    }
}

impl Focusable for PersonMessagesView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.messages.focus_handle(cx)
    }
}

impl Render for PersonMessagesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (name, avatar, is_bot) = match &self.person {
            Some(p) => (p.name.clone(), Some(p.avatar_url.clone()), p.is_bot),
            None => ("Person".to_owned(), None, false),
        };
        let user_id = self.user_id;
        let header = h_flex()
            .flex_none()
            .h(px(48.))
            .px_5()
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            .children(avatar.map(|url| {
                div()
                    .size(px(24.))
                    .flex_none()
                    .child(Picture::new(self.account, url).round(px(4.)))
            }))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .child(format!("Messages from {name}")),
            )
            .when(is_bot, |row| row.child(bot_badge(cx)))
            .child(div().flex_1())
            .child(
                Button::new("person-messages-profile")
                    .ghost()
                    .small()
                    .label("Profile")
                    .on_click(move |_, window, cx| {
                        window.dispatch_action(Box::new(ShowPerson(user_id)), cx);
                    }),
            );
        v_flex()
            .id("person-messages-view")
            .test_support()
            .size_full()
            .child(header)
            .child(div().flex_1().min_h_0().child(self.messages.clone()))
    }
}
