// Which events change a message list, and how, follows zulip-flutter,
// `lib/model/message_list.dart` and `lib/model/message.dart`.
// Copyright Kandra Labs, Inc., and contributors.
// Licensed under the Apache License, Version 2.0; see NOTICE.
// Changed: rewritten in Rust; each list keeps its own messages, and events that come during a
// request are applied again to its result.

use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use chrono::{Datelike, TimeZone};
use serde::{Deserialize, Serialize};
use tokio::{
    runtime::Runtime,
    sync::{Notify, mpsc},
    time::{Instant, sleep},
};
use url::Url;
use zoolip_api::{
    Anchor, Client, Error, EventData, FlagOp, Message, MessagePage, Narrow, Range, Reaction,
    ReactionType,
};

use super::{
    absolute,
    diff::{ListDiff, diff},
    person,
};
use crate::{
    AbortOnDrop,
    content::{Block, emoji_from_code, mark_alert_words, parse},
    store::{
        Conversation, Store,
        outbox::{self, Outbox, Step, Unsent},
    },
    sync::Live,
};

/// Messages per request and direction. Small in tests, to have more pages.
const PAGE: u32 = if cfg!(test) { 5 } else { 100 };
/// Messages by one person within this many seconds share a header.
const GROUP: i64 = 5 * 60;
const SEEN_DELAY: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimelineTarget {
    /// An empty topic means the channel's main messages.
    Topic { channel_id: u64, topic: String },
    /// Everyone but us; empty for messages to self.
    Dm { user_ids: Vec<u64> },
}

impl TimelineTarget {
    pub(crate) fn place(&self, self_id: u64) -> Conversation {
        match self {
            Self::Topic { channel_id, topic } => Conversation::topic(*channel_id, &**topic),
            Self::Dm { user_ids } => Conversation::dm(user_ids.clone(), self_id),
        }
    }

    pub(crate) fn narrow(&self, self_id: u64) -> Narrow {
        let all = Narrow::default();
        match self {
            Self::Topic { channel_id, topic } => all.channel(*channel_id).topic(topic),
            Self::Dm { user_ids } if user_ids.is_empty() => all.dm(&[self_id]),
            Self::Dm { user_ids } => all.dm(user_ids),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimelineStart {
    /// The newest message if all are read.
    FirstUnread,
    Newest,
    Message(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineUpdate {
    /// Changes when the whole topic is renamed or moved.
    pub target: TimelineTarget,
    pub diffs: Vec<ListDiff<Row>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// More is on its way.
    Loading,
    /// There are older messages. Call [`Timeline::load_older`] when this comes into view, but
    /// after a failure only when the person asks.
    LoadOlder {
        failed: bool,
    },
    /// The same at the other end, with [`Timeline::load_newer`].
    LoadNewer {
        failed: bool,
    },
    /// A new day in the local time zone. Seconds since 1970, somewhere in that day.
    DateSeparator {
        timestamp: i64,
    },
    /// Everything below was unread when the timeline was opened.
    UnreadMarker,
    Message(MessageRow),
    /// Written by us and not there yet; always at the end.
    Outbox(OutboxRow),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageRow {
    pub id: u64,
    pub sender_id: u64,
    pub sender_name: String,
    pub avatar_url: String,
    /// Seconds since 1970.
    pub timestamp: i64,
    /// Show the sender: the message does not just continue the one above.
    pub show_header: bool,
    pub content: Vec<Block>,
    /// Written with `/me`: the content continues the sender's name.
    pub is_me_message: bool,
    pub reactions: Vec<ReactionRow>,
    pub edited: bool,
    pub starred: bool,
    pub unread: bool,
    /// The message mentions us, by name or with everyone else.
    pub mentions_us: bool,
    /// We muted the sender; hide the message until asked.
    pub sender_muted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutboxRow {
    pub local_id: i64,
    pub sender_name: String,
    pub avatar_url: String,
    /// Seconds since 1970.
    pub timestamp: i64,
    pub show_header: bool,
    /// Markdown, as it was written.
    pub text: String,
    pub state: OutboxState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutboxState {
    Sending,
    /// The server refused it, for this reason. Offer [`crate::Core::resend_message`] and
    /// [`crate::Core::discard_message`].
    Failed(String),
    /// The answer was lost, so the message may have been sent. Offer the same, and say that
    /// it may then be there twice.
    Unclear,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactionRow {
    pub kind: ReactionType,
    pub name: String,
    pub code: String,
    /// The character, unless it is an image.
    pub emoji: Option<String>,
    pub image_url: Option<String>,
    /// In the order they reacted.
    pub user_ids: Vec<u64>,
    /// The names of the same people.
    pub names: Vec<String>,
    /// We are one of them.
    pub mine: bool,
}

/// An open message list. Drop it when it is no longer shown.
pub struct Timeline {
    id: u64,
    live: Arc<Live>,
    updates: async_channel::Receiver<TimelineUpdate>,
    typing: async_channel::Receiver<Vec<String>>,
    seen: mpsc::UnboundedSender<u64>,
    _tasks: [AbortOnDrop<()>; 3],
}

/// What the person may do with a message right now. The server has the final word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allowed {
    pub edit: bool,
    pub delete: bool,
}

impl Timeline {
    pub(crate) fn open(
        rt: &Runtime,
        client: Client,
        live: Arc<Live>,
        target: TimelineTarget,
        start: TimelineStart,
    ) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let (sender, updates) = async_channel::unbounded();
        let mut state = TimelineState::new(client.realm().clone(), target, start, sender);
        let wanted = state.wanted.clone();
        let typing_changed = state.typing_changed.clone();
        {
            let mut live = live.lock();
            state.start(live.store.as_ref().map(|store| (store, &live.outbox)));
            live.timelines.insert(id, state);
        }
        let (names, typing) = async_channel::unbounded();
        let (seen, ids) = mpsc::unbounded_channel();
        let tasks = [
            rt.spawn(load(client.clone(), live.clone(), id, wanted)),
            rt.spawn(report_typing(live.clone(), id, typing_changed, names)),
            rt.spawn(mark_seen(client, live.clone(), id, ids)),
        ];
        Self {
            id,
            live,
            updates,
            typing,
            seen,
            _tasks: tasks.map(AbortOnDrop),
        }
    }

    /// The first update holds the first rows. For one listener only.
    pub fn updates(&self) -> async_channel::Receiver<TimelineUpdate> {
        self.updates.clone()
    }

    /// The names of the others who are typing, whenever that changes. For one listener only.
    pub fn typing(&self) -> async_channel::Receiver<Vec<String>> {
        self.typing.clone()
    }

    /// Call this with the messages in view, as often as you like. They are marked as read a
    /// moment later, but not again after the person marked them as unread.
    pub fn seen(&self, ids: impl IntoIterator<Item = u64>) {
        let live = &mut *self.live.lock();
        let Some(state) = live.timelines.get_mut(&self.id) else {
            return;
        };
        for id in ids {
            let unread = |at: usize| !state.items[at].has("read");
            if state.find(id).is_ok_and(unread) && state.seen.insert(id) {
                let _ = self.seen.send(id);
            }
        }
    }

    pub fn allowed(&self, message_id: u64) -> Allowed {
        let live = self.live.lock();
        let allowed = || {
            let (store, state) = (live.store.as_ref()?, live.timelines.get(&self.id)?);
            let message = &state.items[state.find(message_id).ok()?].message;
            let (sender, sent, now) = (message.sender_id, message.timestamp, outbox::now());
            Some(Allowed {
                edit: store.can_edit(sender, sent, now),
                delete: store.can_delete(message.stream_id, sender, sent, now),
            })
        };
        allowed().unwrap_or(Allowed {
            edit: false,
            delete: false,
        })
    }

    pub fn load_older(&self) {
        self.request(|state| state.want(true));
    }

    pub fn load_newer(&self) {
        self.request(|state| state.want(false));
    }

    /// Leaves the place in the past that the timeline was opened at.
    pub fn go_to_newest(&self) {
        self.request(|state| {
            state.reload();
            state.anchor = Anchor::Newest;
        });
    }

    fn request(&self, change: impl FnOnce(&mut TimelineState)) {
        let live = &mut *self.live.lock();
        if let Some(state) = live.timelines.get_mut(&self.id) {
            change(state);
            if let Some(store) = &live.store {
                state.publish(store, &live.outbox);
            }
        }
    }
}

impl Drop for Timeline {
    fn drop(&mut self) {
        self.live.lock().timelines.remove(&self.id);
    }
}

/// Makes the requests that a timeline wants, one at a time.
async fn load(client: Client, live: Arc<Live>, id: u64, wanted: Arc<Notify>) {
    loop {
        let load = {
            let live = &mut *live.lock();
            let Some(state) = live.timelines.get_mut(&id) else {
                return;
            };
            live.store.as_ref().and_then(|store| state.next_load(store))
        };
        let Some(load) = load else {
            wanted.notified().await;
            continue;
        };
        let page = loop {
            match client.messages(&load.narrow, &load.range).await {
                Err(Error::RateLimited { retry_after }) => {
                    sleep(retry_after.unwrap_or(Duration::from_secs(1))).await;
                }
                page => break page,
            }
        };
        if let Err(e) = &page {
            tracing::warn!("cannot load messages: {e}");
        }
        // parsing takes a while, so it comes before the lock
        let page = page.ok().map(|page| load.parse(page, client.realm()));
        let live = &mut *live.lock();
        if let (Some(state), Some(store)) = (live.timelines.get_mut(&id), &live.store) {
            state.finish(load.part, page, store);
            state.publish(store, &live.outbox);
        }
    }
}

async fn report_typing(
    live: Arc<Live>,
    id: u64,
    changed: Arc<Notify>,
    names: async_channel::Sender<Vec<String>>,
) {
    let mut last = vec![];
    loop {
        let next = {
            let live = &mut *live.lock();
            let Some(state) = live.timelines.get_mut(&id) else {
                return;
            };
            let now = Instant::now();
            state.typing.retain(|(_, until)| *until > now);
            let people = state.typing.iter().map(|(user, _)| *user);
            let typing: Vec<_> = match &live.store {
                Some(store) => people
                    .map(|user| person(store, &state.realm, user, "Someone", None).0)
                    .collect(),
                None => vec![],
            };
            if typing != last {
                last.clone_from(&typing);
                let _ = names.try_send(typing);
            }
            state.typing.iter().map(|(_, until)| *until).min()
        };
        match next {
            Some(until) => tokio::select! {
                () = changed.notified() => {}
                () = tokio::time::sleep_until(until) => {}
            },
            None => changed.notified().await,
        }
    }
}

/// Collects for a moment, because scrolling brings many messages into view.
async fn mark_seen(
    client: Client,
    live: Arc<Live>,
    id: u64,
    mut seen: mpsc::UnboundedReceiver<u64>,
) {
    while let Some(first) = seen.recv().await {
        sleep(SEEN_DELAY).await;
        let mut ids = vec![first];
        while let Ok(id) = seen.try_recv() {
            ids.push(id);
        }
        if let Err(e) = client.update_flags(&ids, FlagOp::Add, "read").await {
            tracing::warn!("cannot mark messages as read: {e}");
            // the next draw asks again
            if let Some(state) = live.lock().timelines.get_mut(&id) {
                ids.iter().for_each(|id| {
                    state.seen.remove(id);
                });
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// Around the anchor, in place of everything there is.
    All,
    Older,
    Newer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Progress {
    Idle,
    Wanted,
    Running,
    Failed,
}
use Progress::*;

struct Load {
    part: Part,
    narrow: Narrow,
    range: Range,
    self_id: u64,
    alert_words: Vec<String>,
}

impl Load {
    fn parse(&self, page: MessagePage, realm: &Url) -> Page {
        let items = page.messages.into_iter();
        Page {
            items: items
                .map(|m| Item::new(m, realm, self.self_id, &self.alert_words))
                .collect(),
            found_oldest: page.found_oldest,
            found_newest: page.found_newest,
        }
    }
}

struct Page {
    items: Vec<Item>,
    found_oldest: bool,
    found_newest: bool,
}

#[derive(Clone, Debug)]
struct Item {
    message: Message,
    content: Vec<Block>,
    /// Changes with everything the row shows.
    version: u64,
}

impl Item {
    fn new(message: Message, realm: &Url, self_id: u64, alert_words: &[String]) -> Self {
        let mut item = Self {
            message,
            content: vec![],
            version: 0,
        };
        item.parse(realm, self_id, alert_words);
        item
    }

    fn parse(&mut self, realm: &Url, self_id: u64, alert_words: &[String]) {
        self.content = parse(&self.message.content, realm);
        if self.message.sender_id != self_id && self.has("has_alert_word") {
            mark_alert_words(&mut self.content, alert_words);
        }
    }

    fn has(&self, flag: &str) -> bool {
        self.message.flags.iter().any(|f| f == flag)
    }
}

/// What decides whether a line continues the one above.
#[derive(Clone, Copy)]
struct Line {
    sender_id: u64,
    timestamp: i64,
    is_me: bool,
}

/// What a row is made from: cheap to make for all rows, and to compare.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Top(End),
    /// The numbers are the id and the time of the message below.
    Date(u64, i64),
    Unread(u64),
    Message {
        id: u64,
        show_header: bool,
        version: u64,
    },
    Bottom(End),
    Outbox {
        local_id: i64,
        show_header: bool,
        state: OutboxState,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Loading,
    More { failed: bool },
}

impl Entry {
    fn id(&self) -> (u8, u64) {
        match self {
            Self::Top(_) => (0, 0),
            Self::Date(id, _) => (1, *id),
            Self::Unread(id) => (2, *id),
            Self::Message { id, .. } => (3, *id),
            Self::Bottom(_) => (4, 0),
            Self::Outbox { local_id, .. } => (5, *local_id as u64),
        }
    }
}

/// One conversation as far as it is loaded, kept current by events.
///
/// While a request runs, all events are also kept, and applied again to what it brings: the
/// server may have made that answer before the events. Those it already knew change nothing
/// in the end, because every event sets something rather than counting it.
pub(crate) struct TimelineState {
    realm: Url,
    target: TimelineTarget,
    /// For the next [`Part::All`].
    anchor: Anchor,

    /// By id.
    items: Vec<Item>,
    /// The ends of what was fetched. `None` as long as there was no message.
    oldest: Option<u64>,
    newest: Option<u64>,
    found_oldest: bool,
    found_newest: bool,
    loaded: bool,

    all: Progress,
    older: Progress,
    newer: Progress,
    during_load: Vec<EventData>,

    first_unread: Option<u64>,
    /// Those that need no marking as read: it is under way, or the person made them unread.
    seen: HashSet<u64>,
    /// The others who type, and until when to believe it.
    typing: Vec<(u64, Instant)>,
    typing_changed: Arc<Notify>,
    last_version: u64,
    day: fn(i64) -> i32,

    entries: Vec<Entry>,
    sent_target: Option<TimelineTarget>,
    updates: async_channel::Sender<TimelineUpdate>,
    wanted: Arc<Notify>,
}

impl TimelineState {
    fn new(
        realm: Url,
        target: TimelineTarget,
        start: TimelineStart,
        updates: async_channel::Sender<TimelineUpdate>,
    ) -> Self {
        Self {
            realm,
            target,
            anchor: match start {
                TimelineStart::FirstUnread => Anchor::FirstUnread,
                TimelineStart::Newest => Anchor::Newest,
                TimelineStart::Message(id) => Anchor::Id(id),
            },
            items: vec![],
            oldest: None,
            newest: None,
            found_oldest: false,
            found_newest: false,
            loaded: false,
            all: Wanted,
            older: Idle,
            newer: Idle,
            during_load: vec![],
            first_unread: None,
            seen: HashSet::new(),
            typing: vec![],
            typing_changed: Arc::default(),
            last_version: 0,
            day: local_day,
            entries: vec![],
            sent_target: None,
            updates,
            wanted: Arc::default(),
        }
    }

    /// Shows that it loads, even when there is no snapshot yet.
    fn start(&mut self, known: Option<(&Store, &Outbox)>) {
        if let Some((store, outbox)) = known {
            return self.publish(store, outbox);
        }
        self.entries = vec![Entry::Top(End::Loading)];
        self.sent_target = Some(self.target.clone());
        // fails only when nobody listens
        let _ = self.updates.try_send(TimelineUpdate {
            target: self.target.clone(),
            diffs: vec![ListDiff::Reset(vec![Row::Loading])],
        });
    }

    /// Loads everything again, but keeps what is there until that has come.
    // ponytail: brings two pages; someone far up in a long topic loses their place. Fetch only
    // the missing messages if that is a nuisance
    pub fn reload(&mut self) {
        if self.loaded {
            self.anchor = match self.items.get(self.items.len() / 2) {
                Some(middle) if !self.found_newest => Anchor::Id(middle.message.id),
                _ => Anchor::Newest,
            };
        }
        self.all = Wanted;
    }

    /// Tries again what failed.
    pub fn retry(&mut self) {
        for progress in [&mut self.all, &mut self.older, &mut self.newer] {
            if *progress == Failed {
                *progress = Wanted;
            }
        }
    }

    fn want(&mut self, older: bool) {
        if self.all == Failed {
            self.all = Wanted;
        }
        let (part, found) = if older {
            (&mut self.older, self.found_oldest)
        } else {
            (&mut self.newer, self.found_newest)
        };
        if self.loaded && !found && matches!(part, Idle | Failed) {
            *part = Wanted;
        }
    }

    fn next_load(&mut self, store: &Store) -> Option<Load> {
        if [self.all, self.older, self.newer].contains(&Running) {
            return None;
        }
        let (part, progress) = if self.all == Wanted {
            (Part::All, &mut self.all)
        } else if self.all == Failed {
            return None;
        } else if self.older == Wanted {
            (Part::Older, &mut self.older)
        } else if self.newer == Wanted {
            (Part::Newer, &mut self.newer)
        } else {
            return None;
        };
        *progress = Running;
        self.during_load.clear();
        let edge = |id: Option<u64>| id.map_or(Anchor::Newest, Anchor::Id);
        let (anchor, num_before, num_after) = match part {
            Part::All => (self.anchor, PAGE, PAGE),
            Part::Older => (edge(self.oldest), PAGE, 0),
            Part::Newer => (edge(self.newest), 0, PAGE),
        };
        let narrow = self.target.narrow(store.user_id);
        Some(Load {
            part,
            narrow,
            range: Range {
                anchor,
                include_anchor: part == Part::All,
                num_before,
                num_after,
            },
            self_id: store.user_id,
            alert_words: store.alert_words.clone(),
        })
    }

    /// `None` for a request that failed.
    fn finish(&mut self, part: Part, page: Option<Page>, store: &Store) {
        let events = std::mem::take(&mut self.during_load);
        if self.all == Wanted {
            // it was for another topic or an earlier snapshot
            (self.older, self.newer) = (Idle, Idle);
            return;
        }
        let progress = match part {
            Part::All => &mut self.all,
            Part::Older => &mut self.older,
            Part::Newer => &mut self.newer,
        };
        let Some(page) = page else {
            *progress = Failed;
            return;
        };
        *progress = Idle;
        let ends = [page.items.first(), page.items.last()].map(|i| i.map(|i| i.message.id));
        if part == Part::All {
            self.items.clear();
            (self.oldest, self.newest) = (None, None);
            (self.older, self.newer) = (Idle, Idle);
        }
        if part != Part::Newer {
            self.found_oldest = page.found_oldest;
            self.oldest = ends[0].or(self.oldest);
        }
        if part != Part::Older {
            self.found_newest = page.found_newest;
            self.newest = ends[1].or(self.newest);
        }
        for item in page.items {
            self.insert(item);
        }
        for event in &events {
            self.change(event, store);
        }
        if !self.loaded {
            self.loaded = true;
            let unread = &store.unreads;
            self.first_unread = unread.messages(&self.place(store)).next();
        }
    }

    pub fn place(&self, store: &Store) -> Conversation {
        self.target.place(store.user_id)
    }

    /// The last loaded message of each person.
    pub fn senders(&self) -> impl Iterator<Item = (u64, u64)> {
        let messages = self.items.iter().map(|item| &item.message);
        messages.map(|message| (message.sender_id, message.id))
    }

    fn is_after_start(&self, id: u64) -> bool {
        self.found_oldest || self.oldest.is_none_or(|oldest| id >= oldest)
    }

    fn version(&mut self) -> u64 {
        self.last_version += 1;
        self.last_version
    }

    fn find(&self, id: u64) -> Result<usize, usize> {
        self.items.binary_search_by_key(&id, |i| i.message.id)
    }

    /// Does nothing if the message is there already.
    fn insert(&mut self, mut item: Item) {
        if let Err(at) = self.find(item.message.id) {
            item.version = self.version();
            self.items.insert(at, item);
        }
    }

    /// Changes those of the messages that are there.
    fn each(&mut self, ids: &[u64], change: impl Fn(&mut Item)) {
        for id in ids {
            if let Ok(at) = self.find(*id) {
                let version = self.version();
                change(&mut self.items[at]);
                self.items[at].version = version;
            }
        }
    }

    fn remove(&mut self, ids: &[u64]) {
        let ids: HashSet<_> = ids.iter().collect();
        self.items.retain(|i| !ids.contains(&i.message.id));
    }

    /// `store` has seen the event already.
    pub fn apply(&mut self, event: &EventData, store: &Store) {
        self.watch_typing(event, store);
        if [self.all, self.older, self.newer].contains(&Running) {
            self.during_load.push(event.clone());
        }
        if self.loaded {
            self.change(event, store);
        } else {
            // the first request must ask for the right topic
            self.follow_move(event, store);
        }
    }

    fn watch_typing(&mut self, event: &EventData, store: &Store) {
        let (user_id, place, starts) = match event {
            EventData::TypingStarted {
                sender,
                recipients,
                stream_id,
                topic,
            }
            | EventData::TypingStopped {
                sender,
                recipients,
                stream_id,
                topic,
            } => {
                let place = match (recipients, stream_id, topic) {
                    (Some(all), ..) => {
                        let all = all.iter().map(|user| user.user_id).collect();
                        Conversation::dm(all, store.user_id)
                    }
                    (None, Some(channel), Some(topic)) => Conversation::topic(*channel, &**topic),
                    _ => return,
                };
                let starts = matches!(event, EventData::TypingStarted { .. });
                (sender.user_id, place, starts)
            }
            // sent, so no longer typing
            EventData::Message { message, .. } => match Conversation::of(message, store.user_id) {
                Ok(place) => (message.sender_id, place, false),
                Err(_) => return,
            },
            _ => return,
        };
        if place != self.place(store)
            || user_id == store.user_id
            || store.users.muted.contains(&user_id)
        {
            return;
        }
        let limits = &store.realm.limits;
        let expiry = limits.server_typing_started_expiry_period_milliseconds;
        let until = Instant::now() + Duration::from_millis(expiry);
        let known = self.typing.iter().position(|(id, _)| *id == user_id);
        match (known, starts) {
            (Some(at), true) => self.typing[at].1 = until,
            (Some(at), false) => {
                self.typing.remove(at);
            }
            (None, true) => self.typing.push((user_id, until)),
            (None, false) => return,
        }
        self.typing_changed.notify_one();
    }

    fn change(&mut self, event: &EventData, store: &Store) {
        match event {
            EventData::Message { message, flags, .. } => {
                // it can be older than a page that was made after it
                if self.found_newest
                    && self.is_after_start(message.id)
                    && Conversation::of(message, store.user_id).ok() == Some(self.place(store))
                {
                    let mut message = message.clone();
                    message.flags = flags.clone();
                    self.newest = self.newest.max(Some(message.id));
                    self.oldest = self.oldest.or(Some(message.id));
                    let words = &store.alert_words;
                    if self.find(message.id).is_ok() {
                        // from a page; "mark all as read" from before it was sent can have
                        // changed it here
                        self.each(&[message.id], |item| item.message.flags = flags.clone());
                    } else {
                        self.insert(Item::new(message, &self.realm, store.user_id, words));
                    }
                }
            }
            EventData::UpdateMessage {
                message_id,
                rendering_only,
                flags,
                edit_timestamp,
                content,
                rendered_content,
                is_me_message,
                ..
            } => {
                let realm = self.realm.clone();
                self.each(&[*message_id], |item| {
                    item.message.flags = flags.clone();
                    if let Some(is_me) = is_me_message {
                        item.message.is_me_message = *is_me;
                    }
                    if content.is_some() && !rendering_only {
                        item.message.last_edit_timestamp = Some(*edit_timestamp);
                    }
                    if let Some(html) = rendered_content {
                        item.message.content = html.clone();
                        item.parse(&realm, store.user_id, &store.alert_words);
                    }
                });
                self.follow_move(event, store);
            }
            EventData::DeleteMessage { message_ids, .. } => self.remove(message_ids),
            EventData::FlagsAdded {
                flag,
                messages,
                all,
            } => {
                let everything: Vec<_>;
                let ids = if *all {
                    everything = self.items.iter().map(|i| i.message.id).collect();
                    &everything
                } else {
                    messages
                };
                self.each(ids, |item| {
                    if !item.has(flag) {
                        item.message.flags.push(flag.clone());
                    }
                });
            }
            EventData::FlagsRemoved { flag, messages, .. } => {
                self.each(messages, |item| item.message.flags.retain(|f| f != flag));
                // "mark as unread from here"
                if flag == "read" {
                    self.seen.extend(messages);
                    let ours = messages.iter().filter(|id| self.find(**id).is_ok());
                    self.first_unread = ours.min().copied().or(self.first_unread);
                }
            }
            EventData::ReactionAdded {
                message_id,
                reaction,
            } => self.each(&[*message_id], |item| {
                if !item.message.reactions.iter().any(|r| same(r, reaction)) {
                    item.message.reactions.push(reaction.clone());
                }
            }),
            EventData::ReactionRemoved {
                message_id,
                reaction,
            } => self.each(&[*message_id], |item| {
                item.message.reactions.retain(|r| !same(r, reaction));
            }),
            // names, pictures, and who is muted
            EventData::UserChanged { person } => {
                let theirs = self.items.iter().map(|i| &i.message);
                let id = person.user_id;
                let theirs = theirs
                    .filter(|m| m.sender_id == id || m.reactions.iter().any(|r| r.user_id == id));
                let ids: Vec<_> = theirs.map(|m| m.id).collect();
                self.each(&ids, |_| {});
            }
            EventData::MutedUsers { .. } => {
                let ids: Vec<_> = self.items.iter().map(|i| i.message.id).collect();
                self.each(&ids, |_| {});
            }
            _ => {}
        }
    }

    fn follow_move(&mut self, event: &EventData, store: &Store) {
        let Some(moved) = topic_move(event) else {
            return;
        };
        let here = self.place(store);
        let to_here = moved.to.place(store.user_id) == here;
        match (moved.from == here, to_here) {
            (true, true) if moved.whole => self.target = moved.to,
            (true, false) if moved.whole => {
                self.target = moved.to;
                self.reload();
            }
            (true, false) => self.remove(moved.message_ids),
            (false, true) => {
                let loaded = |id: &&u64| {
                    self.is_after_start(**id)
                        && (self.found_newest || self.newest.is_some_and(|newest| **id <= newest))
                };
                let mut ids = moved.message_ids.iter().filter(loaded);
                if ids.any(|id| self.find(*id).is_err()) {
                    self.reload();
                }
            }
            _ => {}
        }
    }

    fn entries(&self, self_id: u64, unsent: &[&Unsent]) -> Vec<Entry> {
        let mut out = vec![];
        let end = |progress| match progress {
            Wanted | Running => End::Loading,
            Idle | Failed => End::More {
                failed: progress == Failed,
            },
        };
        if !self.loaded {
            out.push(Entry::Top(end(self.all)));
        } else if !self.found_oldest {
            out.push(Entry::Top(end(self.older)));
        }
        let mut before = None;
        // Shown only when the place is certain: the message below it is the first unread one,
        // or it is known what comes before.
        let mut unread = self
            .first_unread
            .filter(|id| self.found_oldest || self.oldest.is_some_and(|oldest| oldest <= *id));
        for item in &self.items {
            let message = &item.message;
            let id = message.id;
            let line = Line {
                sender_id: message.sender_id,
                timestamp: message.timestamp,
                is_me: message.is_me_message,
            };
            let mut show_header = self.start_line(&mut out, &mut before, line, id);
            if unread.is_some_and(|unread| unread <= id) {
                unread = None;
                out.push(Entry::Unread(id));
                show_header = true;
            }
            out.push(Entry::Message {
                id,
                show_header,
                version: item.version,
            });
        }
        if self.loaded && self.all == Failed {
            // what was missed is not there
            out.push(Entry::Bottom(end(self.all)));
        } else if self.loaded && !self.found_newest {
            out.push(Entry::Bottom(end(self.newer)));
            // they come after messages that are not there yet
            return out;
        }
        for message in unsent {
            let line = Line {
                sender_id: self_id,
                timestamp: message.created_at,
                is_me: message.text.starts_with("/me "),
            };
            // from the other end, away from the ids of messages
            let id = u64::MAX - message.local_id as u64;
            let show_header = self.start_line(&mut out, &mut before, line, id);
            out.push(Entry::Outbox {
                local_id: message.local_id,
                show_header,
                state: match &message.step {
                    Step::Queued | Step::Sending | Step::Sent(_) => OutboxState::Sending,
                    Step::Failed(reason) => OutboxState::Failed(reason.clone()),
                    Step::Unclear => OutboxState::Unclear,
                },
            });
        }
        out
    }

    /// Puts a new day before the line if it is one, and says whether the line needs a header.
    fn start_line(
        &self,
        out: &mut Vec<Entry>,
        before: &mut Option<Line>,
        line: Line,
        id: u64,
    ) -> bool {
        let last = before.replace(line);
        if last.is_none_or(|last| (self.day)(last.timestamp) != (self.day)(line.timestamp)) {
            out.push(Entry::Date(id, line.timestamp));
            return true;
        }
        last.is_none_or(|last| {
            last.sender_id != line.sender_id
                || line.timestamp.abs_diff(last.timestamp) > GROUP as u64
                || last.is_me
                || line.is_me
        })
    }

    fn row(&self, entry: &Entry, store: &Store, unsent: &[&Unsent]) -> Row {
        match *entry {
            Entry::Top(End::Loading) | Entry::Bottom(End::Loading) => Row::Loading,
            Entry::Top(End::More { failed }) => Row::LoadOlder { failed },
            Entry::Bottom(End::More { failed }) => Row::LoadNewer { failed },
            Entry::Date(_, timestamp) => Row::DateSeparator { timestamp },
            Entry::Unread(_) => Row::UnreadMarker,
            Entry::Message {
                id, show_header, ..
            } => {
                let at = self.find(id).expect("entries are made from the items");
                let item = &self.items[at];
                let message = &item.message;
                let avatar = message.avatar_url.as_deref();
                let (name, avatar) = person(
                    store,
                    &self.realm,
                    message.sender_id,
                    &message.sender_full_name,
                    avatar,
                );
                Row::Message(MessageRow {
                    id,
                    sender_id: message.sender_id,
                    sender_name: name,
                    avatar_url: avatar,
                    timestamp: message.timestamp,
                    show_header,
                    content: item.content.clone(),
                    is_me_message: message.is_me_message,
                    reactions: self.reactions(&message.reactions, store),
                    edited: message.last_edit_timestamp.is_some(),
                    starred: item.has("starred"),
                    unread: !item.has("read"),
                    mentions_us: [
                        "mentioned",
                        "stream_wildcard_mentioned",
                        "topic_wildcard_mentioned",
                    ]
                    .iter()
                    .any(|flag| item.has(flag)),
                    sender_muted: store.users.muted.contains(&message.sender_id),
                })
            }
            Entry::Outbox {
                local_id,
                show_header,
                ref state,
            } => {
                let message = unsent.iter().find(|m| m.local_id == local_id);
                let message = message.expect("entries are made from the unsent messages");
                let (sender_name, avatar_url) = person(store, &self.realm, store.user_id, "", None);
                Row::Outbox(OutboxRow {
                    local_id,
                    sender_name,
                    avatar_url,
                    timestamp: message.created_at,
                    show_header,
                    text: message.text.clone(),
                    state: state.clone(),
                })
            }
        }
    }

    fn reactions(&self, reactions: &[Reaction], store: &Store) -> Vec<ReactionRow> {
        let name = |id| person(store, &self.realm, id, "Someone", None).0;
        let mut groups: Vec<ReactionRow> = vec![];
        for r in reactions {
            let mine = r.user_id == store.user_id;
            let known = groups
                .iter_mut()
                .find(|group| group.kind == r.reaction_type && group.code == r.emoji_code);
            if let Some(group) = known {
                group.user_ids.push(r.user_id);
                group.names.push(name(r.user_id));
                group.mine |= mine;
                continue;
            }
            let image = match r.reaction_type {
                ReactionType::RealmEmoji => {
                    let emoji = store.realm.emoji.get(&r.emoji_code);
                    emoji.map(|e| absolute(&self.realm, &e.source_url))
                }
                // the only one there is
                ReactionType::ZulipExtraEmoji => Some(absolute(
                    &self.realm,
                    &format!(
                        "/static/generated/emoji/images/emoji/unicode/{}.png",
                        r.emoji_code
                    ),
                )),
                ReactionType::UnicodeEmoji | ReactionType::Unknown => None,
            };
            let unicode = r.reaction_type == ReactionType::UnicodeEmoji;
            groups.push(ReactionRow {
                kind: r.reaction_type,
                name: r.emoji_name.clone(),
                code: r.emoji_code.clone(),
                emoji: unicode.then(|| emoji_from_code(&r.emoji_code)).flatten(),
                image_url: image,
                user_ids: vec![r.user_id],
                names: vec![name(r.user_id)],
                mine,
            });
        }
        groups
    }

    /// Sends what changed since the last call, and starts requests that are wanted.
    pub fn publish(&mut self, store: &Store, outbox: &Outbox) {
        if [self.all, self.older, self.newer].contains(&Wanted) {
            self.wanted.notify_one();
        }
        let place = self.place(store);
        // the timeline may know the message before the outbox does
        let there = |m: &&Unsent| !matches!(m.step, Step::Sent(id) if self.find(id).is_ok());
        let unsent: Vec<_> = outbox.at(&place, store.user_id).filter(there).collect();
        let entries = self.entries(store.user_id, &unsent);
        let make = |entry: &Entry| self.row(entry, store, &unsent);
        let diffs = diff(&self.entries, &entries, Entry::id, make);
        self.entries = entries;
        if diffs.is_empty() && self.sent_target.as_ref() == Some(&self.target) {
            return;
        }
        self.sent_target = Some(self.target.clone());
        // fails only when nobody listens
        let _ = self.updates.try_send(TimelineUpdate {
            target: self.target.clone(),
            diffs,
        });
    }
}

pub(crate) struct TopicMove<'a> {
    pub from: Conversation,
    pub to: TimelineTarget,
    /// The topic itself and not just some of its messages. One message moved out is a new
    /// thread; more of them are the topic.
    pub whole: bool,
    message_ids: &'a [u64],
}

pub(crate) fn topic_move(event: &EventData) -> Option<TopicMove<'_>> {
    let EventData::UpdateMessage {
        message_ids,
        stream_id: Some(channel),
        new_stream_id,
        orig_subject: Some(old_topic),
        subject,
        propagate_mode,
        ..
    } = event
    else {
        return None;
    };
    Some(TopicMove {
        from: Conversation::topic(*channel, old_topic),
        to: TimelineTarget::Topic {
            channel_id: new_stream_id.unwrap_or(*channel),
            topic: subject.as_ref().unwrap_or(old_topic).clone(),
        },
        whole: matches!(
            propagate_mode.as_deref(),
            Some("change_all" | "change_later")
        ),
        message_ids,
    })
}

fn same(a: &Reaction, b: &Reaction) -> bool {
    (a.user_id, &a.emoji_code, a.reaction_type) == (b.user_id, &b.emoji_code, b.reaction_type)
}

/// Follows the clock changes of the device's time zone.
fn local_day(timestamp: i64) -> i32 {
    let time = chrono::Local.timestamp_opt(timestamp, 0).single();
    time.map_or(0, |time| time.num_days_from_ce())
}

#[cfg(test)]
mod tests;
