//! Everything the window shows of one account.

use std::rc::Rc;

use gpui_kit::{
    component::{
        ActiveTheme, WindowExt,
        resizable::{h_resizable, resizable_panel},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::{
    Error, Result,
    vm::{SidebarKey, ThreadScope, TimelineStart, TimelineTarget, Title},
};

use crate::{
    accounts::Accounts,
    channels::{Browse, Details},
    composer::{Composer, ComposerEvent},
    core,
    dialog::{Open, follow},
    feed::FeedView,
    files::{FilesEvent, MyFilesView},
    list_page::{ListPage, Page, PageEvent, Source},
    log_error,
    people::{InviteDialog, NewMessage, People, PersonMessagesView, Profile, SetStatus},
    search::{SearchEvent, SearchView},
    sidebar::{Sidebar, SidebarEvent},
    thread_pane::{ThreadEvent, ThreadPane},
    threads_view::{OpenThread, ThreadsView},
    timeline::{TimelineEvent, TimelineView},
    unreads::{UnreadsEvent, UnreadsView},
};

const SIDEBAR_WIDTH: &str = "sidebar_width";
const THREAD_WIDTH: &str = "thread_width";
/// In a narrower window a thread takes the place of its channel.
const WIDE: Pixels = px(900.);

pub struct AccountView {
    id: i64,
    sidebar: Entity<Sidebar>,
    sidebar_width: Pixels,
    thread: Option<(Entity<ThreadPane>, Subscription)>,
    thread_width: Pixels,
    /// In place of a conversation, which stays behind it.
    instead: Option<Instead>,
    /// Of what is open.
    parts: Option<Parts>,
    /// What was open, for the way back and forward again.
    history: Vec<Place>,
    /// Where in `history` we are.
    at: usize,
    /// As last drawn.
    title: Option<Title>,
    _sidebar_events: Subscription,
    _changes: Task<()>,
}

#[derive(Clone, PartialEq)]
enum Place {
    Conversation(TimelineTarget),
    Unreads,
    Feed,
    Threads,
    MyFiles,
    PersonMessages(u64),
    Page(Page),
    /// With what it found.
    Search(Entity<SearchView>),
}

enum Instead {
    Unreads(Entity<UnreadsView>, #[expect(dead_code)] Subscription),
    Feed(Entity<FeedView>, #[expect(dead_code)] Subscription),
    Threads(Entity<ThreadsView>, #[expect(dead_code)] Subscription),
    MyFiles(Entity<MyFilesView>, #[expect(dead_code)] Subscription),
    PersonMessages(
        Entity<PersonMessagesView>,
        #[expect(dead_code)] Subscription,
    ),
    Search(Entity<SearchView>, #[expect(dead_code)] Subscription),
    Page(Entity<ListPage>, #[expect(dead_code)] Subscription),
}

struct Parts {
    timeline: Entity<TimelineView>,
    composer: Entity<Composer>,
    _events: [Subscription; 2],
}

impl AccountView {
    /// Fails until the account is connected.
    pub fn new(id: i64, window: &mut Window, cx: &mut App) -> Result<Entity<Self>> {
        let core = core(cx);
        let updates = core.sidebar(id)?;
        let sidebar_width = width(SIDEBAR_WIDTH, 260., cx);
        Ok(cx.new(|cx| {
            let sidebar = cx.new(|cx| Sidebar::new(id, updates, window, cx));
            Self {
                id,
                _sidebar_events: cx.subscribe_in(&sidebar, window, Self::sidebar_event),
                sidebar,
                sidebar_width,
                thread: None,
                thread_width: px(0.),
                instead: None,
                parts: None,
                history: vec![],
                at: 0,
                title: None,
                _changes: follow(id, Self::follow_channel, cx),
            }
        }))
    }

    fn sidebar_event(
        &mut self,
        _: &Entity<Sidebar>,
        event: &SidebarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SidebarEvent::Open(target) => {
                self.open(target.clone(), TimelineStart::FirstUnread, window, cx);
            }
            SidebarEvent::OpenUnreads => self.open_unreads(window, cx),
            SidebarEvent::OpenFeed => self.open_feed(window, cx),
            SidebarEvent::OpenDms => {
                self.open_feed(window, cx);
                if let Some(Instead::Feed(view, _)) = &self.instead {
                    view.update(cx, |view, cx| view.show_dms(window, cx));
                }
            }
            SidebarEvent::OpenThreads => self.open_threads(window, cx),
            SidebarEvent::OpenPage(page) => self.open_page(*page, window, cx),
            SidebarEvent::OpenMyFiles => self.open_my_files(window, cx),
            SidebarEvent::SetStatus => SetStatus::show(self.id, window, cx),
            SidebarEvent::ShowMe => match core(cx).me(self.id) {
                Ok(me) => self.show_person(me.id, window, cx),
                Err(e) => Accounts::notify(&e, cx),
            },
            SidebarEvent::NewMessage => self.new_message(window, cx),
            SidebarEvent::Invite => self.invite_people(window, cx),
            SidebarEvent::Browse => self.browse_channels(window, cx),
            SidebarEvent::Collapse(section, is_collapsed) => {
                log_error(core(cx).collapse_section(self.id, section, *is_collapsed));
            }
            SidebarEvent::Filter(filter) => {
                log_error(core(cx).set_sidebar_filter(self.id, filter.clone()));
            }
        }
    }

    pub fn open(
        &mut self,
        target: TimelineTarget,
        start: TimelineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.remember(Place::Conversation(target.clone()));
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.show_open(&target, cx));
        let current = self.parts.as_ref().map(|parts| parts.timeline.read(cx));
        let is_open = current.is_some_and(|view| *view.target() == target);
        if is_open && start == TimelineStart::FirstUnread {
            match self.instead.take() {
                Some(_) => self.close_thread(window, cx),
                None => self.focus_main(window, cx),
            }
            return;
        }
        let mut open = || {
            let timeline = TimelineView::open(self.id, target.clone(), start, window, cx)?;
            let composer = Composer::new(self.id, target.clone(), window, cx)?;
            composer.focus_handle(cx).focus(window, cx);
            Ok(Parts {
                _events: [
                    cx.subscribe_in(&timeline, window, Self::timeline_event),
                    follow_composer(&timeline, &composer, window, cx),
                ],
                timeline,
                composer,
            })
        };
        match open() {
            Ok(parts) => {
                self.parts = Some(parts);
                self.thread = None;
                self.instead = None;
            }
            Err(e) => Accounts::notify(&e, cx),
        }
        cx.notify();
    }

    /// Wherever it is by now.
    pub fn open_message(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let (core, account) = (core(cx), self.id);
        cx.spawn_in(window, async move |this, cx| {
            let target = core.place_of(account, id).await;
            let _ = this.update_in(cx, |this, window, cx| match target {
                Ok(target) => this.open(target, TimelineStart::Message(id), window, cx),
                Err(e) => Accounts::notify(&e, cx),
            });
        })
        .detach();
    }

    pub fn open_unreads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.remember(Place::Unreads);
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.show_list(SidebarKey::Unreads, cx));
        if let Some(Instead::Unreads(..)) = self.instead {
            return;
        }
        match UnreadsView::open(self.id, cx) {
            Ok(view) => {
                view.focus_handle(cx).focus(window, cx);
                let events = cx.subscribe_in(&view, window, |this, _, event, window, cx| {
                    let UnreadsEvent::Open(target, start) = event;
                    this.open(target.clone(), *start, window, cx);
                });
                self.instead = Some(Instead::Unreads(view, events));
                self.thread = None;
            }
            Err(e) => Accounts::notify(&e, cx),
        }
        cx.notify();
    }

    pub fn open_feed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.remember(Place::Feed);
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.show_list(SidebarKey::Feed, cx));
        if let Some(Instead::Feed(..)) = self.instead {
            return;
        }
        match FeedView::open(self.id, cx) {
            Ok(view) => {
                view.focus_handle(cx).focus(window, cx);
                let events = cx.subscribe_in(&view, window, |this, _, event, window, cx| {
                    this.page_event(event, window, cx);
                });
                self.instead = Some(Instead::Feed(view, events));
                self.thread = None;
            }
            Err(e) => Accounts::notify(&e, cx),
        }
        cx.notify();
    }

    pub fn open_my_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.remember(Place::MyFiles);
        self.sidebar.update(cx, |sidebar, cx| sidebar.show_none(cx));
        if let Some(Instead::MyFiles(..)) = self.instead {
            return;
        }
        let view = MyFilesView::open(self.id, cx);
        view.focus_handle(cx).focus(window, cx);
        let events = cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
            FilesEvent::Open(target, start) => this.open(target.clone(), *start, window, cx),
            FilesEvent::OpenMessage(id) => this.open_message(*id, window, cx),
            FilesEvent::OpenMyFiles => {}
        });
        self.instead = Some(Instead::MyFiles(view, events));
        self.thread = None;
        cx.notify();
    }

    pub fn open_person_messages(
        &mut self,
        user_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.remember(Place::PersonMessages(user_id));
        self.sidebar.update(cx, |sidebar, cx| sidebar.show_none(cx));
        match PersonMessagesView::open(self.id, user_id, cx) {
            Ok(view) => {
                view.focus_handle(cx).focus(window, cx);
                let events = cx.subscribe_in(&view, window, |this, _, event, window, cx| {
                    this.page_event(event, window, cx);
                });
                self.instead = Some(Instead::PersonMessages(view, events));
                self.thread = None;
            }
            Err(e) => Accounts::notify(&e, cx),
        }
        cx.notify();
    }

    pub fn open_threads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.remember(Place::Threads);
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.show_list(SidebarKey::Threads, cx));
        if let Some(Instead::Threads(..)) = self.instead {
            return;
        }
        match ThreadsView::open(self.id, ThreadScope::Followed, cx) {
            Ok(view) => {
                view.focus_handle(cx).focus(window, cx);
                let events = cx.subscribe_in(&view, window, |this, _, event, window, cx| {
                    let OpenThread(target) = event;
                    this.open_thread(target.clone(), window, cx);
                });
                self.instead = Some(Instead::Threads(view, events));
                self.thread = None;
            }
            Err(e) => Accounts::notify(&e, cx),
        }
        cx.notify();
    }

    pub fn open_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.remember(Place::Page(page));
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.show_list(page.key(), cx));
        if matches!(&self.instead, Some(Instead::Page(view, _)) if view.read(cx).page == page) {
            return;
        }
        match ListPage::open(self.id, page, cx) {
            Ok(view) => {
                view.focus_handle(cx).focus(window, cx);
                let events = cx.subscribe_in(&view, window, |this, _, event, window, cx| {
                    this.page_event(event, window, cx);
                });
                self.instead = Some(Instead::Page(view, events));
                self.thread = None;
            }
            Err(e) => Accounts::notify(&e, cx),
        }
        cx.notify();
    }

    fn page_event(&mut self, event: &PageEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (target, start) = match event {
            PageEvent::Open(target, start) => (target, *start),
            PageEvent::Write { target, .. } => (target, TimelineStart::FirstUnread),
        };
        // only beside its channel
        if let TimelineTarget::NewThread { channel_id, .. } = target {
            let channel = TimelineTarget::Topic {
                channel_id: *channel_id,
                topic: String::new(),
            };
            self.open(channel, start, window, cx);
            return self.open_thread(target.clone(), window, cx);
        }
        self.open(target.clone(), start, window, cx);
        let PageEvent::Write { text, source, .. } = event else {
            return;
        };
        let parts = self.parts.as_ref().filter(|_| self.instead.is_none());
        let Some(parts) = parts.filter(|p| p.timeline.read(cx).target() == target) else {
            return;
        };
        // first kept here, so that nothing can lose it
        parts.composer.update(cx, |composer, cx| {
            composer.restore(text, window, cx);
            composer.save();
        });
        let (core, account) = (core(cx), self.id);
        let source = source.clone();
        cx.spawn(async move |_, cx| {
            let deleted = match source {
                Source::Draft(id) => core.delete_draft(account, &id),
                Source::Scheduled(id) => core.delete_scheduled(account, id).await,
            };
            if let Err(e) = deleted {
                cx.update(|cx| Accounts::notify(&e, cx));
            }
        })
        .detach();
    }

    pub fn show_person(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        Profile::show(self.id, id, Self::opener(cx), window, cx);
    }

    /// Everyone, or the members of a group.
    pub fn show_people(&mut self, group: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        if !window.has_active_dialog(cx) {
            People::show(self.id, group, Self::opener(cx), window, cx);
        }
    }

    pub fn new_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !window.has_active_dialog(cx) {
            NewMessage::show(self.id, Self::opener(cx), window, cx);
        }
    }

    pub fn invite_people(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !window.has_active_dialog(cx) {
            InviteDialog::show(self.id, Self::opener(cx), window, cx);
        }
    }

    pub fn browse_channels(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !window.has_active_dialog(cx) {
            Browse::show(self.id, Self::opener(cx), window, cx);
        }
    }

    /// For what lies over the view.
    fn opener(cx: &Context<Self>) -> Open {
        let this = cx.weak_entity();
        Rc::new(move |target, start, window, cx| {
            let _ = this.update(cx, |this, cx| this.open(target, start, window, cx));
        })
    }

    /// The open channel can get another name, or go away.
    fn follow_channel(&mut self, cx: &mut Context<Self>) {
        let Some(parts) = &self.parts else {
            return;
        };
        let target = parts.timeline.read(cx).target();
        let title = core(cx).title(self.id, target).ok();
        if let TimelineTarget::Topic { channel_id, .. }
        | TimelineTarget::NewThread { channel_id, .. } = target
            && let Err(Error::NoSuchChannel) = core(cx).channel_details(self.id, *channel_id)
        {
            self.parts = None;
            self.thread = None;
            cx.notify();
        } else if title != self.title {
            parts.timeline.update(cx, |_, cx| cx.notify());
            self.title = title;
        }
    }

    /// In the open conversation, or everywhere.
    pub fn search(&mut self, here: bool, window: &mut Window, cx: &mut Context<Self>) {
        // a list has many places
        let is_shown = match &self.instead {
            None => true,
            // it can go from one conversation to another
            Some(Instead::Search(..)) => true,
            Some(
                Instead::Unreads(..)
                | Instead::Feed(..)
                | Instead::Threads(..)
                | Instead::MyFiles(..)
                | Instead::PersonMessages(..)
                | Instead::Page(..),
            ) => false,
        };
        let open = self.parts.as_ref().filter(|_| here && is_shown);
        let scope = open.map(|parts| parts.timeline.read(cx).target().clone());
        if let Some(Instead::Search(view, _)) = &self.instead {
            return view.update(cx, |view, cx| view.search_in(scope, window, cx));
        }
        let view = cx.new(|cx| SearchView::new(self.id, scope, window, cx));
        self.show_search(view, window, cx);
    }

    fn show_search(
        &mut self,
        view: Entity<SearchView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.remember(Place::Search(view.clone()));
        self.sidebar.update(cx, |sidebar, cx| sidebar.show_none(cx));
        view.focus_handle(cx).focus(window, cx);
        let events = cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
            SearchEvent::Open(target, start) => this.open(target.clone(), *start, window, cx),
            SearchEvent::Close => {
                this.instead = None;
                this.focus_main(window, cx);
                this.travel(true, window, cx);
                cx.notify();
            }
        });
        self.instead = Some(Instead::Search(view, events));
        self.thread = None;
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
            // it can be behind something else
            TimelineEvent::Moved(target) if self.instead.is_none() => {
                if let Some(place) = self.history.get_mut(self.at) {
                    *place = Place::Conversation(target.clone());
                }
                self.sidebar
                    .update(cx, |sidebar, cx| sidebar.show_open(target, cx));
            }
            TimelineEvent::Moved(_) => {}
            TimelineEvent::Write(text) => {
                if let Some(parts) = &self.parts {
                    parts
                        .composer
                        .update(cx, |composer, cx| composer.restore(text, window, cx));
                }
            }
            TimelineEvent::Open(target, start) => self.open(target.clone(), *start, window, cx),
            TimelineEvent::OpenThread(target) => self.open_thread(target.clone(), window, cx),
            TimelineEvent::FocusComposer => {
                if let Some(parts) = &self.parts {
                    parts.composer.focus_handle(cx).focus(window, cx);
                }
            }
            TimelineEvent::Tab => cx.notify(),
            TimelineEvent::OpenMessage(id) => self.open_message(*id, window, cx),
            TimelineEvent::OpenMyFiles => self.open_my_files(window, cx),
            TimelineEvent::Details(channel) => {
                Details::show(self.id, *channel, Self::opener(cx), window, cx);
            }
        }
    }

    fn open_thread(&mut self, target: TimelineTarget, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((pane, _)) = &self.thread
            && *pane.read(cx).target(cx) == target
        {
            return pane.update(cx, |pane, cx| pane.focus(window, cx));
        }
        match ThreadPane::open(self.id, target, window, cx) {
            Ok(pane) => {
                let events =
                    cx.subscribe_in(&pane, window, |this, _, event, window, cx| match event {
                        ThreadEvent::Close => this.close_thread(window, cx),
                        ThreadEvent::Open(target, start) => {
                            this.open(target.clone(), *start, window, cx);
                        }
                        ThreadEvent::OpenMessage(id) => this.open_message(*id, window, cx),
                        ThreadEvent::OpenMyFiles => this.open_my_files(window, cx),
                    });
                self.thread = Some((pane, events));
                self.thread_width = width(THREAD_WIDTH, 380., cx);
            }
            Err(e) => Accounts::notify(&e, cx),
        }
        cx.notify();
    }

    fn close_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.thread = None;
        self.focus_main(window, cx);
        cx.notify();
    }

    fn focus_main(&self, window: &mut Window, cx: &mut App) {
        self.main_focus(cx).focus(window, cx);
    }

    /// Without the thread beside it.
    fn main_focus(&self, cx: &App) -> FocusHandle {
        let parts = self
            .parts
            .as_ref()
            .map(|parts| (parts, parts.timeline.read(cx).tab_focus(cx)));
        match (&self.instead, parts) {
            (Some(Instead::Search(view, _)), _) => view.focus_handle(cx),
            (Some(Instead::Unreads(view, _)), _) => view.focus_handle(cx),
            (Some(Instead::Feed(view, _)), _) => view.focus_handle(cx),
            (Some(Instead::MyFiles(view, _)), _) => view.focus_handle(cx),
            (Some(Instead::PersonMessages(view, _)), _) => view.focus_handle(cx),
            (Some(Instead::Page(view, _)), _) => view.focus_handle(cx),
            (Some(Instead::Threads(view, _)), _) => view.focus_handle(cx),
            (None, Some((_, Some(focus)))) => focus,
            (None, Some((parts, None))) => parts.composer.focus_handle(cx),
            (None, None) => self.sidebar.focus_handle(cx),
        }
    }

    fn remember(&mut self, place: Place) {
        if self.history.get(self.at) != Some(&place) {
            self.history.truncate(self.at + 1);
            self.history.push(place);
            self.at = self.history.len() - 1;
        }
    }

    /// Where back or forward leads, if anywhere.
    fn destination(&self, back: bool) -> Option<usize> {
        let to = match back {
            true => self.at.checked_sub(1)?,
            false => self.at + 1,
        };
        (to < self.history.len()).then_some(to)
    }

    pub fn can_travel(&self, back: bool) -> bool {
        self.destination(back).is_some()
    }

    /// Back or forward.
    pub fn travel(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(to) = self.destination(back) else {
            return;
        };
        let place = self.history[to].clone();
        self.at = to;
        match place {
            Place::Conversation(target) => {
                self.open(target, TimelineStart::FirstUnread, window, cx);
            }
            Place::Unreads => self.open_unreads(window, cx),
            Place::Feed => self.open_feed(window, cx),
            Place::Threads => self.open_threads(window, cx),
            Place::MyFiles => self.open_my_files(window, cx),
            Place::PersonMessages(user_id) => self.open_person_messages(user_id, window, cx),
            Place::Page(page) => self.open_page(page, window, cx),
            Place::Search(view) => self.show_search(view, window, cx),
        }
    }

    /// Up or down in the sidebar.
    pub fn step(
        &mut self,
        down: bool,
        only_unread: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(target) = self.sidebar.read(cx).next(down, only_unread) {
            self.open(target, TimelineStart::FirstUnread, window, cx);
        }
    }

    /// What is open, but not a list, which has many conversations.
    pub fn mark_read(&self, cx: &mut Context<Self>) {
        let parts = self.parts.as_ref().filter(|_| self.instead.is_none());
        let Some(parts) = parts else {
            return;
        };
        let target = parts.timeline.read(cx).target().clone();
        self.mark(Some(target), cx);
    }

    fn mark(&self, target: Option<TimelineTarget>, cx: &mut App) {
        let (core, account) = (core(cx), self.id);
        cx.spawn(async move |cx| {
            if let Err(e) = core.mark_read(account, target).await {
                cx.update(|cx| Accounts::notify(&e, cx));
            }
        })
        .detach();
    }

    pub fn confirm_mark_all_read(&self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let this = this.clone();
            dialog
                .confirm()
                .title("Mark everything as read?")
                .description("All channels, threads and direct messages. This cannot be undone.")
                .ok_text("Mark as read")
                .on_ok(move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.mark(None, cx));
                    true
                })
        });
    }
}

pub(crate) fn follow_composer(
    timeline: &Entity<TimelineView>,
    composer: &Entity<Composer>,
    window: &mut Window,
    cx: &mut App,
) -> Subscription {
    let timeline = timeline.downgrade();
    window.subscribe(composer, cx, move |_, event, window, cx| {
        let _ = timeline.update(cx, |timeline, cx| match event {
            // comes into view, also when they read something old
            ComposerEvent::Sent => timeline.go_to_newest(cx),
            ComposerEvent::EditLast => timeline.edit_last(window, cx),
        });
    })
}

/// As the person left it.
fn width(key: &str, default: f32, cx: &App) -> Pixels {
    let saved = core(cx).setting(key).ok().flatten();
    px(saved
        .and_then(|width| width.parse().ok())
        .unwrap_or(default))
}

impl Focusable for AccountView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.thread {
            Some((pane, _)) => pane.read(cx).composer(cx),
            None => self.main_focus(cx),
        }
    }
}

impl Render for AccountView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let thread = self.thread.as_ref().map(|(pane, _)| pane.clone());
        let is_wide = window.viewport_size().width >= WIDE;
        let (thread, instead) = match is_wide {
            true => (thread, None),
            false => (None, thread),
        };
        let list = self.instead.as_ref().map(|instead| match instead {
            Instead::Unreads(view, _) => view.clone().into_any_element(),
            Instead::Feed(view, _) => view.clone().into_any_element(),
            Instead::Threads(view, _) => view.clone().into_any_element(),
            Instead::MyFiles(view, _) => view.clone().into_any_element(),
            Instead::PersonMessages(view, _) => view.clone().into_any_element(),
            Instead::Search(view, _) => view.clone().into_any_element(),
            Instead::Page(view, _) => view.clone().into_any_element(),
        });
        let instead = instead.map(IntoElement::into_any_element).or(list);
        let content = match &self.parts {
            _ if instead.is_some() => div().size_full().children(instead).into_any_element(),
            Some(parts) => v_flex()
                .size_full()
                .child(div().flex_1().min_h_0().child(parts.timeline.clone()))
                .when(parts.timeline.read(cx).shows_messages(), |view| {
                    view.child(parts.composer.clone())
                })
                .into_any_element(),
            None => v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .text_color(cx.theme().muted_foreground)
                .child("Pick a channel or a conversation.")
                .into_any_element(),
        };
        h_resizable("account")
            .child(
                resizable_panel()
                    .size(self.sidebar_width)
                    .size_range(px(200.)..px(400.))
                    .child(self.sidebar.clone()),
            )
            .child(resizable_panel().child(content))
            .children(thread.map(|thread| {
                let divider = cx.theme().border;
                resizable_panel()
                    .size(self.thread_width)
                    .size_range(px(320.)..px(600.))
                    .child(
                        div()
                            .size_full()
                            .border_l_1()
                            .border_color(divider)
                            .child(thread),
                    )
            }))
            .on_resize(|state, _, cx| {
                let sizes = state.read(cx).sizes().clone();
                for (key, width) in [(SIDEBAR_WIDTH, sizes.first()), (THREAD_WIDTH, sizes.get(2))] {
                    if let Some(width) = width {
                        let width = f32::from(*width).to_string();
                        log_error(core(cx).set_setting(key, &width));
                    }
                }
            })
    }
}
