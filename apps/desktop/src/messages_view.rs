//! A list of messages from many conversations that stays up to date.

use std::{collections::HashSet, rc::Rc};

use gpui_kit::{
    base::TextSelection,
    component::{
        ActiveTheme, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        scroll::ScrollableElement,
        spinner::Spinner,
    },
    prelude::*,
    *,
};
use zooslick_core::{
    Result,
    vm::{
        ActivityKind, ListDiff, ListedMessage, MessageList, MessageListRow, MessageScope,
        ReactionRow, TimelineStart, apply,
    },
};

use crate::{
    accounts::Accounts,
    content::ContentEvent,
    core,
    emoji_picker::emoji_image,
    icons::IconName,
    key,
    list_page::{PageEvent, nothing},
    message_card::{Handler, message_card},
    settings::Settings,
    theme,
    timeline::open_link,
};

actions!(messages, [Previous, Next, Open]);

const CONTEXT: &str = "Messages";

pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        key("up", Previous, Some(CONTEXT), cx),
        key("down", Next, Some(CONTEXT), cx),
        key("enter", Open, Some(CONTEXT), cx),
        key("space", Open, Some(CONTEXT), cx),
    ]);
}

pub struct MessagesView {
    account: i64,
    scope: MessageScope,
    messages: MessageList,
    rows: Vec<MessageListRow>,
    /// The message where the arrow keys are.
    chosen: Option<u64>,
    open_spoilers: HashSet<SharedString>,
    focus: FocusHandle,
    list: ListState,
    _updates: Task<()>,
    _settings: Subscription,
}

impl EventEmitter<PageEvent> for MessagesView {}

impl MessagesView {
    /// Fails until the account is connected.
    pub fn open(account: i64, scope: MessageScope, cx: &mut App) -> Result<Entity<Self>> {
        let messages = core(cx).message_list(account, scope)?;
        let updates = messages.updates();
        Ok(cx.new(|cx| Self {
            account,
            scope,
            messages,
            rows: vec![],
            chosen: None,
            open_spoilers: HashSet::new(),
            focus: cx.focus_handle(),
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            _settings: cx.observe_global::<Settings>(|this: &mut Self, cx| {
                this.list.remeasure();
                cx.notify();
            }),
            _updates: cx.spawn(async move |this, cx| {
                while let Ok(diffs) = updates.recv().await {
                    let update = |this: &mut Self, cx: &mut Context<Self>| this.update(diffs, cx);
                    if this.update(cx, update).is_err() {
                        break;
                    }
                }
            }),
        }))
    }

    fn update(&mut self, diffs: Vec<ListDiff<MessageListRow>>, cx: &mut Context<Self>) {
        let top = self.list.logical_scroll_top();
        let is_at_top = top.item_ix == 0 && top.offset_in_item <= px(0.);
        for diff in &diffs {
            let (index, old, new) = match diff {
                ListDiff::Reset(rows) => {
                    self.list.reset(rows.len());
                    continue;
                }
                ListDiff::Insert { index, items } => (*index, 0, items.len()),
                ListDiff::Remove { index, count } => (*index, *count, 0),
                ListDiff::Update { index, .. } => (*index, 1, 1),
            };
            self.list
                .splice(index as usize..(index + old) as usize, new);
        }
        apply(&mut self.rows, diffs);
        // splicing keeps the place, but at the top the new ones are of interest
        if is_at_top {
            self.list.scroll_to(ListOffset::default());
        }
        cx.notify();
    }

    fn index(&self) -> Option<usize> {
        let is_chosen = |row: &MessageListRow| match row {
            MessageListRow::Message(row) => Some(row.message.message_id) == self.chosen,
            _ => false,
        };
        self.chosen?;
        self.rows.iter().position(is_chosen)
    }

    fn choose(&mut self, down: bool, cx: &mut Context<Self>) {
        let index = match (self.index(), down) {
            (None, _) => 0,
            (Some(i), true) => i + 1,
            (Some(i), false) => i.saturating_sub(1),
        };
        match self.rows.get(index) {
            Some(MessageListRow::Message(row)) => {
                self.chosen = Some(row.message.message_id);
                self.list.scroll_to_reveal_item(index);
            }
            Some(MessageListRow::LoadMore { .. }) => self.messages.load_more(),
            _ => {}
        }
        cx.notify();
    }

    fn open_message(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(MessageListRow::Message(row)) = self.rows.get(index) {
            let start = TimelineStart::Message(row.message.message_id);
            cx.emit(PageEvent::Open(row.message.target.clone(), start));
        }
    }

    fn content_event(&mut self, event: ContentEvent, cx: &mut Context<Self>) {
        match event {
            ContentEvent::OpenLink(url) => open_link(self.account, url, PageEvent::Open, cx),
            // the click goes on to the message, which opens
            ContentEvent::OpenImage(_) => return,
            ContentEvent::ToggleSpoiler(key) => {
                if !self.open_spoilers.remove(&key) {
                    self.open_spoilers.insert(key);
                }
                self.list.remeasure();
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn unsave(&self, id: u64, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let (core, account) = (core(cx), self.account);
        cx.spawn(async move |_, cx| {
            if let Err(e) = core.star_message(account, id, false).await {
                cx.update(|cx| Accounts::notify(&e, cx));
            }
        })
        .detach();
    }

    fn row(&self, index: usize, has_focus: bool, cx: &Context<Self>) -> AnyElement {
        let place = h_flex().w_full().h(px(56.)).justify_center().gap_2();
        let row = match &self.rows[index] {
            MessageListRow::Message(row) => row,
            MessageListRow::Loading => {
                return place.child(Spinner::new().small()).into_any_element();
            }
            MessageListRow::LoadMore { failed } => {
                let (text, label) = match failed {
                    true => (Some("Cannot load messages."), "Try again"),
                    false => (None, "Load more"),
                };
                let more = Button::new("more-messages").small().label(label);
                let more = more.on_click(cx.listener(|this, _, window, cx| {
                    this.focus.focus(window, cx);
                    this.messages.load_more();
                }));
                return place.children(text).child(more).into_any_element();
            }
        };
        self.message(index, row, has_focus, cx).into_any_element()
    }

    fn message(
        &self,
        index: usize,
        row: &ListedMessage,
        has_focus: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let this = cx.entity();
        let handler: Handler = Rc::new(move |event, _, cx| {
            this.update(cx, |this, cx| this.content_event(event, cx));
        });
        let id = row.message.message_id;
        let is_chosen = has_focus && self.chosen == Some(id);
        let spoilers = &self.open_spoilers;
        let shows_reactions =
            self.scope == MessageScope::Reactions || row.kind == Some(ActivityKind::Reaction);
        let card = message_card(
            self.account,
            &row.message,
            is_chosen,
            spoilers,
            &handler,
            cx,
        )
        .relative()
        .on_click(cx.listener(move |this, _, window, cx| {
            // the end of a drag that selects text is no click
            if !TextSelection::has_selection(window, cx) {
                this.open_message(index, cx);
            }
        }))
        .when(shows_reactions, |card| {
            card.child(self.reactions(&row.reactions, cx))
        })
        .when(row.is_unread || row.kind.is_some(), |card| {
            let muted = cx.theme().muted_foreground;
            let kind = row.kind.map(|kind| {
                let (icon, name) = match kind {
                    ActivityKind::Mention => (IconName::AtSign, "Mention"),
                    ActivityKind::Thread => (IconName::MessageSquareText, "Thread"),
                    ActivityKind::Reaction => (IconName::FaceSlightlySmiling, "Reaction"),
                };
                h_flex()
                    .gap_1()
                    .text_size(px(12.))
                    .text_color(muted)
                    .child(Icon::new(icon).xsmall())
                    .child(name)
            });
            let dot = div().size(px(8.)).rounded_full().bg(theme::badge());
            let corner = h_flex().absolute().top_3().right_3().pl_2().gap_2();
            card.child(
                corner
                    .bg(cx.theme().background)
                    .children(kind)
                    .when(row.is_unread, |corner| corner.child(dot)),
            )
        })
        .when(self.scope == MessageScope::Saved, |card| {
            let remove = Button::new(("unsave", id))
                .ghost()
                .small()
                .icon(IconName::BookmarkCheck)
                .accessibility_label("Remove from saved")
                .tooltip("Remove from saved")
                .on_click(cx.listener(move |this, _, _, cx| this.unsave(id, cx)));
            card.child(div().absolute().top_2().right_2().child(remove))
        });
        div().w_full().px_5().pt_2().child(card)
    }

    fn reactions(&self, reactions: &[ReactionRow], cx: &App) -> Div {
        let line = |reaction: &ReactionRow| {
            h_flex()
                .gap_1()
                .child(emoji_image(
                    self.account,
                    reaction.emoji.as_deref(),
                    reaction.image_url.as_deref(),
                    px(16.),
                ))
                .child(reaction.names.join(", "))
        };
        h_flex()
            .pt_1()
            .gap_3()
            .flex_wrap()
            .text_size(px(13.))
            .text_color(cx.theme().muted_foreground)
            .children(reactions.iter().map(line))
    }
}

impl Focusable for MessagesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for MessagesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_focus = self.focus.is_focused(window);
        let content = if self.rows.is_empty() {
            let text = match self.scope {
                MessageScope::All => "No messages yet.",
                MessageScope::Mentions => "Messages that mention you show up here.",
                MessageScope::Followed => "New messages in threads that you follow show up here.",
                MessageScope::Activity => "Mentions, followed threads and reactions show up here.",
                MessageScope::UnreadActivity => "You are all caught up.",
                MessageScope::Reactions => "Reactions to your messages show up here.",
                MessageScope::Saved => "Save a message with its bookmark button to find it here.",
                MessageScope::Sent => "Messages you send show up here.",
                MessageScope::Sender(_) => "No messages from this person yet.",
            };
            nothing(text, cx).into_any_element()
        } else {
            let row = cx.processor(move |this, index, _, cx| this.row(index, has_focus, cx));
            list(self.list.clone(), row).size_full().into_any_element()
        };
        div()
            .id("messages")
            .test_support()
            .key_context(CONTEXT)
            .role(Role::ListBox)
            .aria_label("Messages")
            .track_focus(&self.focus)
            .tab_index(0)
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.choose(false, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.choose(true, cx)))
            .on_action(cx.listener(|this, _: &Open, window, cx| {
                if !this.focus.is_focused(window) {
                    // for a button or a link in a message
                    cx.propagate();
                } else if let Some(index) = this.index() {
                    this.open_message(index, cx);
                }
            }))
            .relative()
            .size_full()
            .child(content)
            .vertical_scrollbar(&self.list)
    }
}
