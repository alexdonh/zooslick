//! Who someone is.

use std::{collections::HashSet, rc::Rc};

use gpui_kit::{
    component::{
        ActiveTheme,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    prelude::*,
    *,
};
use zooslack_core::{Error, content::Block, vm};

use super::{SetStatus, ShowGroup, ShowPerson, ShowPersonMessages, bot_badge, status_image};
use crate::{
    accounts::Accounts,
    content::{ContentEvent, message_content},
    core,
    dialog::{DialogEvent, Open, follow, show},
    image_loader::Picture,
    list_page::request,
    people::People,
    timeline::open_link,
};
use zooslack_core::vm::TimelineStart;

const PICTURE: Pixels = px(120.);

pub(crate) struct Profile {
    account: i64,
    profile: vm::Profile,
    open_spoilers: HashSet<SharedString>,
    open: Open,
    focus: FocusHandle,
    _changes: Task<()>,
}

impl EventEmitter<DialogEvent> for Profile {}

impl Profile {
    pub fn show(account: i64, user_id: u64, open: Open, window: &mut Window, cx: &mut App) {
        let profile = match core(cx).profile(account, user_id) {
            Ok(profile) => profile,
            Err(e) => return Accounts::notify(&e, cx),
        };
        let view = cx.new(|cx| Self {
            account,
            profile,
            open_spoilers: HashSet::new(),
            open: open.clone(),
            focus: cx.focus_handle(),
            _changes: follow(account, Self::refresh, cx),
        });
        show(view, |_| "Profile".into(), open, window, cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        match core(cx).profile(self.account, self.profile.person.id) {
            Ok(profile) => {
                if profile != self.profile {
                    self.profile = profile;
                    cx.notify();
                }
            }
            Err(Error::NoSuchPerson) => cx.emit(DialogEvent::Close),
            Err(e) => Accounts::notify(&e, cx),
        }
    }

    fn write(&self, cx: &mut Context<Self>) {
        match core(cx).dm_with(self.account, vec![self.profile.person.id]) {
            Ok(target) => cx.emit(DialogEvent::Go(target, TimelineStart::FirstUnread)),
            Err(e) => Accounts::notify(&e, cx),
        }
    }

    fn mute(&self, cx: &mut Context<Self>) {
        let (core, account) = (core(cx), self.account);
        let (id, mute) = (self.profile.person.id, !self.profile.is_muted);
        request(async move { core.mute_person(account, id, mute).await }, cx);
    }

    fn content(&self, id: String, blocks: &[Block], cx: &Context<Self>) -> Div {
        let this = cx.entity();
        let handler = Rc::new(move |event, _: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                match event {
                    ContentEvent::OpenLink(url) => {
                        open_link(this.account, url, DialogEvent::Go, cx);
                    }
                    ContentEvent::OpenImage(_) => {}
                    ContentEvent::ToggleSpoiler(key) => {
                        if !this.open_spoilers.remove(&key) {
                            this.open_spoilers.insert(key);
                        }
                    }
                }
                cx.notify();
            });
        });
        let (account, spoilers) = (Some(self.account), &self.open_spoilers);
        message_content(id, blocks, account, spoilers, handler, cx)
    }

    fn head(&self, cx: &Context<Self>) -> Div {
        let (theme, profile) = (cx.theme(), &self.profile);
        let person = &profile.person;
        let muted = theme.muted_foreground;
        let small = |text: String| div().text_size(px(13.)).text_color(muted).child(text);
        let mut about = profile.role.clone();
        if !profile.is_active {
            about += " · Deactivated";
        }
        if let Some(seen) = &profile.last_seen {
            about += &format!(" · {seen}");
        }
        let status = h_flex()
            .gap_2()
            .children(
                person
                    .status_emoji
                    .as_ref()
                    .map(|status| status_image(self.account, status, px(18.))),
            )
            .children(person.status_text.clone());
        h_flex()
            .items_start()
            .gap_4()
            .child(
                div()
                    .size(PICTURE)
                    .flex_none()
                    .rounded(px(12.))
                    .bg(theme.muted)
                    .child(Picture::new(self.account, profile.picture_url.clone()).round(px(12.))),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(20.))
                                    .line_height(px(28.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(person.name.clone()),
                            )
                            .when(person.is_bot, |row| row.child(bot_badge(cx))),
                    )
                    .child(small(about))
                    .child(status)
                    .children(
                        profile
                            .local_time
                            .as_ref()
                            .map(|time| small(format!("{time} local time"))),
                    ),
            )
    }

    fn buttons(&self, cx: &Context<Self>) -> Div {
        let person = &self.profile.person;
        let user_id = person.id;
        let write = Button::new("write-to")
            .primary()
            .label(if person.is_me {
                "Notes to self"
            } else {
                "Message"
            })
            .on_click(cx.listener(|this, _, _, cx| this.write(cx)));
        let messages = Button::new("view-messages")
            .label("Messages")
            .on_click(cx.listener(move |_, _, window, cx| {
                cx.emit(DialogEvent::Close);
                window.defer(cx, move |window, cx| {
                    window.dispatch_action(Box::new(ShowPersonMessages(user_id)), cx);
                });
            }));
        let row = h_flex().gap_2();
        let row = row
            .when(self.profile.is_active, |row| row.child(write))
            .child(messages);
        match person.is_me {
            true => row.child(Button::new("set-status").label("Set a status").on_click(
                cx.listener(|this, _, window, cx| {
                    SetStatus::show(this.account, window, cx);
                    cx.emit(DialogEvent::Close);
                }),
            )),
            false => row.child(
                Button::new("mute-person")
                    .label(match self.profile.is_muted {
                        true => "Unmute",
                        false => "Mute",
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.mute(cx))),
            ),
        }
    }

    fn groups(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let groups = &self.profile.groups;
        if groups.is_empty() {
            return None;
        }
        let buttons = groups.iter().map(|group| {
            let id = group.id;
            Button::new(("group", id))
                .label(group.name.clone())
                .on_click(move |_, window, cx| {
                    window.dispatch_action(Box::new(ShowGroup(id)), cx);
                })
        });
        let buttons = h_flex().gap_2().flex_wrap().children(buttons);
        Some(field("Groups", buttons, cx).into_any_element())
    }
}

fn field(name: impl Into<SharedString>, value: impl IntoElement, cx: &App) -> Div {
    v_flex()
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(cx.theme().muted_foreground)
                .child(name.into()),
        )
        .child(value)
}

impl Focusable for Profile {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Profile {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let email = self.profile.email.clone();
        let email = email.map(|email| field("Email", email, cx).into_any_element());
        let fields = self.profile.fields.iter().enumerate();
        let fields: Vec<_> = fields
            .map(|(index, row)| {
                let value = self.content(format!("field-{index}"), &row.value, cx);
                field(row.name.clone(), value, cx).into_any_element()
            })
            .collect();
        v_flex()
            .id("profile")
            .test_support()
            .role(Role::Group)
            .aria_label(super::person_label(&self.profile.person))
            .track_focus(&self.focus)
            .on_action(
                cx.listener(|this, ShowPerson(id): &ShowPerson, window, cx| {
                    Self::show(this.account, *id, this.open.clone(), window, cx);
                    cx.emit(DialogEvent::Close);
                }),
            )
            .on_action(cx.listener(|this, ShowGroup(id): &ShowGroup, window, cx| {
                People::show(this.account, Some(*id), this.open.clone(), window, cx);
                cx.emit(DialogEvent::Close);
            }))
            .max_h(px(520.))
            .overflow_y_scroll()
            .gap_4()
            .child(self.head(cx))
            .child(self.buttons(cx))
            .children(email)
            .children(fields)
            .children(self.groups(cx))
    }
}
