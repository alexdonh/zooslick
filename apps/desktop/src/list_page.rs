//! What is about many conversations: Activity, Later, and Drafts & sent, each with tabs.

use std::{collections::HashSet, rc::Rc};

use async_channel::Receiver;
use gpui_kit::{
    component::{ActiveTheme, WindowExt, button::ButtonVariant, v_flex},
    prelude::*,
    *,
};
use zooslack_core::{
    Result,
    content::Block,
    vm::{DraftId, ListDiff, MessageScope, SidebarKey, TimelineStart, TimelineTarget, apply},
};

use crate::{
    accounts::Accounts,
    channel_tabs::{tab, tab_bar},
    content::{ContentEvent, message_content},
    core,
    message_card::Handler,
    messages_view::MessagesView,
    timeline::open_link,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Activity,
    Later,
    Outgoing,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Messages(MessageScope),
    Reminders,
    Drafts,
    Scheduled,
}

impl Page {
    pub fn key(self) -> SidebarKey {
        match self {
            Page::Activity => SidebarKey::Activity,
            Page::Later => SidebarKey::Later,
            Page::Outgoing => SidebarKey::Outgoing,
        }
    }

    fn tabs(self) -> &'static [(Tab, &'static str, &'static str)] {
        match self {
            Page::Activity => &[
                (
                    Tab::Messages(MessageScope::Activity),
                    "tab-all-activity",
                    "All",
                ),
                (
                    Tab::Messages(MessageScope::UnreadActivity),
                    "tab-unread-activity",
                    "Unread",
                ),
                (
                    Tab::Messages(MessageScope::Mentions),
                    "tab-mentions",
                    "Mentions",
                ),
                (
                    Tab::Messages(MessageScope::Followed),
                    "tab-followed",
                    "Threads",
                ),
                (
                    Tab::Messages(MessageScope::Reactions),
                    "tab-reactions",
                    "Reactions",
                ),
            ],
            Page::Later => &[
                (Tab::Messages(MessageScope::Saved), "tab-saved", "Saved"),
                (Tab::Reminders, "tab-reminders", "Reminders"),
            ],
            Page::Outgoing => &[
                (Tab::Drafts, "tab-drafts", "Drafts"),
                (Tab::Scheduled, "tab-scheduled", "Scheduled"),
                (Tab::Messages(MessageScope::Sent), "tab-sent", "Sent"),
            ],
        }
    }
}

#[derive(Clone)]
pub enum PageEvent {
    Open(TimelineTarget, TimelineStart),
    /// The person goes on to write a text there, which then leaves the list.
    Write {
        target: TimelineTarget,
        text: String,
        source: Source,
    },
}

#[derive(Clone)]
pub enum Source {
    Draft(DraftId),
    Scheduled(u64),
}

pub struct ListPage {
    account: i64,
    pub page: Page,
    tab: Tab,
    /// Always there after [`ListPage::open`].
    list: Option<List>,
}

struct List {
    view: AnyView,
    focus: FocusHandle,
    _events: Subscription,
}

impl EventEmitter<PageEvent> for ListPage {}

impl ListPage {
    /// Fails until the account is connected.
    pub fn open(account: i64, page: Page, cx: &mut App) -> Result<Entity<Self>> {
        let this = cx.new(|_| Self {
            account,
            page,
            tab: page.tabs()[0].0,
            list: None,
        });
        this.update(cx, |this, cx| this.show(this.tab, cx))?;
        Ok(this)
    }

    fn show(&mut self, tab: Tab, cx: &mut Context<Self>) -> Result<()> {
        let (core, account) = (core(cx), self.account);
        let list = match tab {
            Tab::Messages(scope) => List::new(MessagesView::open(account, scope, cx)?, cx),
            Tab::Reminders => {
                let rows = CardList::new(account, core.reminders(account)?, cx);
                List::new(rows, cx)
            }
            Tab::Drafts => {
                let rows = CardList::new(account, core.drafts(account)?, cx);
                List::new(rows, cx)
            }
            Tab::Scheduled => {
                let rows = CardList::new(account, core.scheduled_messages(account)?, cx);
                List::new(rows, cx)
            }
        };
        self.tab = tab;
        self.list = Some(list);
        cx.notify();
        Ok(())
    }

    fn choose(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if tab != self.tab {
            match self.show(tab, cx) {
                Ok(()) => self.focus_handle(cx).focus(window, cx),
                Err(e) => Accounts::notify(&e, cx),
            }
        }
    }
}

impl List {
    fn new<V: Render + Focusable + EventEmitter<PageEvent>>(
        view: Entity<V>,
        cx: &mut Context<ListPage>,
    ) -> Self {
        Self {
            focus: view.focus_handle(cx),
            _events: cx.subscribe(&view, |_, _, event: &PageEvent, cx| {
                cx.emit(event.clone());
            }),
            view: view.into(),
        }
    }
}

impl Focusable for ListPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        let list = self.list.as_ref().expect("open() makes it");
        list.focus.clone()
    }
}

impl Render for ListPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = self.page.tabs().iter().map(|&(which, id, text)| {
            tab(id, text, which == self.tab, cx).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.choose(which, window, cx);
                },
            ))
        });
        v_flex()
            .size_full()
            .child(tab_bar(cx).children(tabs))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .children(self.list.as_ref().map(|list| list.view.clone())),
            )
    }
}

/// What the server or this device keeps for the person. There are few, so all are drawn.
pub(crate) struct CardList<R> {
    pub account: i64,
    rows: Vec<R>,
    open_spoilers: HashSet<SharedString>,
    focus: FocusHandle,
    _updates: Task<()>,
}

pub(crate) trait CardRow: Sized + 'static {
    const NAME: &'static str;
    /// Shown while there are none.
    const NOTHING: &'static str;

    fn card(&self, list: &CardList<Self>, cx: &Context<CardList<Self>>) -> AnyElement;
}

impl<R: 'static> EventEmitter<PageEvent> for CardList<R> {}

impl<R: CardRow> CardList<R> {
    fn new(account: i64, updates: Receiver<Vec<ListDiff<R>>>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self {
            account,
            rows: vec![],
            open_spoilers: HashSet::new(),
            focus: cx.focus_handle(),
            _updates: cx.spawn(async move |this, cx| {
                while let Ok(diffs) = updates.recv().await {
                    let update = |this: &mut Self, cx: &mut Context<Self>| {
                        apply(&mut this.rows, diffs);
                        cx.notify();
                    };
                    if this.update(cx, update).is_err() {
                        break;
                    }
                }
            }),
        })
    }

    pub fn content(&self, id: String, blocks: &[Block], cx: &Context<Self>) -> Div {
        let this = cx.entity();
        let handler: Handler = Rc::new(move |event, _, cx| {
            this.update(cx, |this, cx| this.content_event(event, cx));
        });
        let (account, spoilers) = (Some(self.account), &self.open_spoilers);
        message_content(id, blocks, account, spoilers, handler, cx)
    }

    fn content_event(&mut self, event: ContentEvent, cx: &mut Context<Self>) {
        match event {
            ContentEvent::OpenLink(url) => open_link(self.account, url, PageEvent::Open, cx),
            // the click goes on to the card
            ContentEvent::OpenImage(_) => return,
            ContentEvent::ToggleSpoiler(key) => {
                if !self.open_spoilers.remove(&key) {
                    self.open_spoilers.insert(key);
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }
}

/// Tells the person if it does not work.
pub(crate) fn request(work: impl Future<Output = Result<()>> + 'static, cx: &mut App) {
    cx.spawn(async move |cx| {
        if let Err(e) = work.await {
            cx.update(|cx| Accounts::notify(&e, cx));
        }
    })
    .detach();
}

pub(crate) fn confirm_delete(
    title: &'static str,
    delete: impl Fn(&mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let delete = Rc::new(delete);
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let delete = delete.clone();
        dialog
            .confirm()
            .title(title)
            .description("This cannot be undone.")
            .ok_text("Delete")
            .ok_variant(ButtonVariant::Danger)
            .on_ok(move |_, _, cx| {
                delete(cx);
                true
            })
    });
}

/// In place of an empty list.
pub(crate) fn nothing(text: &'static str, cx: &App) -> Div {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .px_5()
        .text_color(cx.theme().muted_foreground)
        .child(text)
}

impl<R: 'static> Focusable for CardList<R> {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl<R: CardRow> Render for CardList<R> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cards: Vec<_> = self.rows.iter().map(|row| row.card(self, cx)).collect();
        let list = v_flex()
            .id("cards")
            .test_support()
            .role(Role::List)
            .aria_label(R::NAME)
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll();
        match cards.is_empty() {
            true => list.child(nothing(R::NOTHING, cx)),
            false => list.px_5().py_2().gap_2().children(cards),
        }
    }
}
