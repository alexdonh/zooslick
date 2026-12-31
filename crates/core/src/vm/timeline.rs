// Which events change a message list, and how, follows zulip-flutter,
// `lib/model/message_list.dart` and `lib/model/message.dart`.
// Copyright Kandra Labs, Inc., and contributors.
// Licensed under the Apache License, Version 2.0; see NOTICE.
// Changed: rewritten in Rust; each list keeps its own messages, and events that come during a
// request are applied again to its result.

use std::{
    collections::{HashMap, HashSet},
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
    task::JoinSet,
    time::{Instant, sleep},
};
use url::Url;
use zooslick_api::{
    Anchor, Client, Error, EventData, FlagOp, Message, MessagePage, Narrow, Range, Reaction,
    ReactionType, Submessage, TopicsPolicy, VisibilityPolicy, can_hide_previews,
};

use super::{
    MoveOptions, Poll, StatusEmoji, TodoList, absolute,
    diff::{ListDiff, diff},
    fold,
    people::status_emoji,
    person,
    poll::poll,
    threads::{self, ThreadLevel},
    todo::todo,
};
use crate::{
    AbortOnDrop,
    content::{Block, emoji_from_code, mark_alert_words, parse},
    store::{
        Conversation, Store, TopicKey,
        cache::saved_messages,
        outbox::{self, Outbox, Step, Unsent},
    },
    sync::Live,
    thread::reply::{Start, thread_of},
};

/// Messages per request and direction. Small in tests, to have more pages.
const PAGE: u32 = if cfg!(test) { 5 } else { 100 };
/// Messages by one person within this many seconds share a header.
const GROUP: i64 = 5 * 60;
/// Requests at a time for the first messages of threads.
const LOOKUPS: usize = 4;
/// After so many pages with hardly any rows, only the person can ask for more.
const THIN_PAGES: u32 = 5;
/// How many of those who answered to show.
const PEOPLE: usize = 5;
const SEEN_DELAY: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum TimelineTarget {
    /// An empty topic means the channel: its main messages, and the first message of each
    /// thread.
    Topic { channel_id: u64, topic: String },
    /// Everyone but us; empty for messages to self.
    Dm { user_ids: Vec<u64> },
    /// The thread that starts from a main message with the first reply. Becomes a topic then,
    /// or when someone else starts it.
    NewThread {
        channel_id: u64,
        message_id: u64,
        /// What the person wants to call it; empty for a name taken from the message.
        name: String,
    },
}

impl TimelineTarget {
    /// `None` for a new thread, which a message alone does not describe.
    pub(crate) fn of(place: Conversation) -> Option<Self> {
        match place {
            Conversation::Topic(channel_id, topic) => Some(Self::Topic {
                channel_id,
                topic: topic.name,
            }),
            Conversation::Dm(user_ids) => Some(Self::Dm { user_ids }),
            Conversation::NewThread(_) => None,
        }
    }

    pub(crate) fn place(&self, self_id: u64) -> Conversation {
        match self {
            Self::Topic { channel_id, topic } => Conversation::topic(*channel_id, &**topic),
            Self::Dm { user_ids } => Conversation::dm(user_ids.clone(), self_id),
            Self::NewThread { message_id, .. } => Conversation::NewThread(*message_id),
        }
    }

    /// If it is a whole channel.
    pub(crate) fn channel(&self) -> Option<u64> {
        match self {
            Self::Topic { channel_id, topic } if topic.is_empty() => Some(*channel_id),
            _ => None,
        }
    }

    /// Of a channel only the main messages.
    pub(crate) fn narrow(&self, self_id: u64) -> Narrow {
        let all = Narrow::default();
        match self {
            Self::Topic { channel_id, topic } => all.channel(*channel_id).topic(topic),
            Self::Dm { user_ids } if user_ids.is_empty() => all.dm(&[self_id]),
            Self::Dm { user_ids } => all.dm(user_ids),
            Self::NewThread { message_id, .. } => all.term("id", *message_id),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum TimelineStart {
    /// The newest message if all are read.
    FirstUnread,
    Newest,
    Message(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineUpdate {
    /// The message that this thread started from could not be moved, so the thread is a new
    /// topic with a quote of it.
    pub is_linked: bool,
    /// Of a thread.
    pub level: ThreadLevel,
    /// In a channel: threads with replies that are unread.
    pub new_replies: u32,
    /// These messages were saved on this device, and the server did not answer yet.
    pub is_outdated: bool,
    /// Changes when the whole topic is renamed or moved.
    pub target: TimelineTarget,
    pub diffs: Vec<ListDiff<Row>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(clippy::large_enum_variant)] // nearly all rows are messages
pub enum Row {
    /// More is on its way.
    Loading,
    /// There are older messages. Call [`Timeline::load_older`] when this comes into view, but
    /// after a failure only when the person asks. The same if it is `paused`: there were many
    /// messages, but hardly any to show here.
    LoadOlder {
        failed: bool,
        paused: bool,
    },
    /// The same at the other end, with [`Timeline::load_newer`].
    LoadNewer {
        failed: bool,
        paused: bool,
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
    pub sender_is_bot: bool,
    pub avatar_url: String,
    /// Next to the name.
    pub sender_status: Option<StatusEmoji>,
    /// Seconds since 1970.
    pub timestamp: i64,
    /// Show the sender: the message does not just continue the one above.
    pub show_header: bool,
    pub content: Vec<Block>,
    /// Shown in place of the content.
    pub poll: Option<Poll>,
    /// Shown in place of the content.
    pub todo: Option<TodoList>,
    /// Written with `/me`: the content continues the sender's name.
    pub is_me_message: bool,
    pub reactions: Vec<ReactionRow>,
    pub edited: bool,
    /// We want to see only its first line.
    pub collapsed: bool,
    /// We hid the previews of its links, which are not in `content`.
    pub hides_previews: bool,
    pub starred: bool,
    pub unread: bool,
    /// The message mentions us, by name or with everyone else.
    pub mentions_us: bool,
    /// We muted the sender; hide the message until asked.
    pub sender_muted: bool,
    /// In a channel, for the first message of a thread.
    pub thread: Option<ThreadRow>,
}

/// The answers to a message, which are not in the channel themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ThreadRow {
    pub topic: String,
    pub replies: u32,
    /// False if there can be more, newer ones.
    pub is_exact: bool,
    /// Seconds since 1970. `None` without replies or if there can be newer ones.
    pub last_reply: Option<i64>,
    /// Some of those who answered, the first ones first.
    pub people: Vec<ThreadPerson>,
    pub unread: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ThreadPerson {
    pub user_id: u64,
    pub name: String,
    pub avatar_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct OutboxRow {
    /// It failed because it cannot start a thread, so offer
    /// [`send_in_channel`](crate::Core::send_in_channel).
    pub can_go_to_channel: bool,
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Allowed {
    pub edit: bool,
    pub delete: bool,
    /// See who read it.
    pub readers: bool,
    /// See how it was before.
    pub versions: bool,
    /// See [`Timeline::move_options`].
    pub relocate: bool,
    pub report: bool,
    pub mark_unread: bool,
    pub collapse: bool,
    /// It has previews of links that we can hide or show.
    pub previews: bool,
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
        // they may be somewhere else, or gone
        if state.is_outdated() {
            return;
        }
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
            let item = &state.items[state.find(message_id).ok()?];
            let message = &item.message;
            let (sender, sent, now) = (message.sender_id, message.timestamp, outbox::now());
            let channel = message.stream_id;
            let channel = channel.and_then(|id| store.channels.by_id.get(&id));
            let has_topics = |channel| store.topics_policy(channel) != TopicsPolicy::EmptyTopicOnly;
            let settings = &store.realm.settings;
            Some(Allowed {
                relocate: channel.is_some_and(|channel| {
                    has_topics(channel) && store.can_move_to_topic(channel, sent, now)
                        || store.can_move_out(channel, sent, now)
                }),
                report: settings.realm_moderation_request_channel_id > 0,
                mark_unread: channel.is_none_or(|channel| {
                    store.channels.subscribed.contains_key(&channel.stream_id)
                }),
                collapse: !message.is_me_message,
                previews: can_hide_previews(store.feature_level)
                    && item.content.iter().any(is_preview),
                edit: store.can_edit(sender, sent, now),
                delete: store.can_delete(message.stream_id, sender, sent, now),
                readers: store.realm.settings.realm_enable_read_receipts,
                versions: match &*store
                    .realm
                    .settings
                    .realm_message_edit_history_visibility_policy
                {
                    "none" => false,
                    "moves" => message.last_moved_timestamp.is_some(),
                    _ => message
                        .last_edit_timestamp
                        .or(message.last_moved_timestamp)
                        .is_some(),
                },
            })
        };
        allowed().unwrap_or_default()
    }

    /// `None` if it has to stay.
    pub fn move_options(&self, message_id: u64) -> Option<MoveOptions> {
        let live = self.live.lock();
        let (store, state) = (live.store.as_ref()?, live.timelines.get(&self.id)?);
        let message = &state.items[state.find(message_id).ok()?].message;
        let channel = store.channels.by_id.get(&message.stream_id?)?;
        let can_leave = store.can_move_out(channel, message.timestamp, outbox::now());
        let channels = store.channels.by_id.values();
        let mut channels: Vec<_> = channels
            .filter(|c| c.stream_id == channel.stream_id || can_leave && store.can_send(c))
            .map(|c| (c.stream_id, c.name.clone()))
            .collect();
        channels.sort_by_cached_key(|(_, name)| fold(name));
        Some(MoveOptions {
            channel_id: channel.stream_id,
            topic: message.subject.clone(),
            channels,
        })
    }

    /// To a message of this conversation that may not be loaded.
    pub fn go_to(&self, message_id: u64) {
        self.request(|state| {
            state.reload();
            state.anchor = Anchor::Id(message_id);
        });
    }

    /// Where to answer a message in a thread. `None` where there are no threads.
    pub fn thread(&self, message_id: u64) -> Option<TimelineTarget> {
        let live = self.live.lock();
        let (store, state) = (live.store.as_ref()?, live.timelines.get(&self.id)?);
        let message = &state.items[state.find(message_id).ok()?].message;
        if let Some(thread) = thread_of(message) {
            return Some(thread);
        }
        let channel = store.channels.by_id.get(&message.stream_id?)?;
        let has_threads = store.topics_policy(channel) != TopicsPolicy::EmptyTopicOnly;
        (has_threads && store.can_send(channel)).then(|| TimelineTarget::NewThread {
            channel_id: channel.stream_id,
            message_id,
            name: String::new(),
        })
    }

    /// What the thread that starts here will be called if nobody names it. Another number may
    /// follow if there is such a thread already.
    pub fn new_thread_name(&self) -> Option<String> {
        let live = self.live.lock();
        let (store, state) = (live.store.as_ref()?, live.timelines.get(&self.id)?);
        let TimelineTarget::NewThread { message_id, .. } = state.target else {
            return None;
        };
        let message = &state.items[state.find(message_id).ok()?].message;
        Some(Start::new(store, live.realm(), message, "", &[]).name)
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
        show_saved(&live, id, client.realm());
        let load = {
            let live = &mut *live.lock();
            let Some(state) = live.timelines.get_mut(&id) else {
                return;
            };
            let store = live.store.as_ref().filter(|_| !live.is_saved);
            store.and_then(|store| state.next_load(store))
        };
        let Some(load) = load else {
            wanted.notified().await;
            continue;
        };
        let page = async {
            // parsing takes a while, so it comes before the lock
            let mut page = match load.part {
                Part::Roots => Page::default(),
                _ => load.parse(
                    fetch(&client, &load.narrow, &load.range).await?,
                    client.realm(),
                ),
            };
            if let Some(channel) = load.channel {
                let topics = {
                    let live = live.lock();
                    let state = live.timelines.get(&id).zip(live.store.as_ref());
                    state.map(|(state, store)| state.unknown_roots(Some((load.part, &page)), store))
                };
                page.roots = find_roots(&client, channel, topics.unwrap_or_default()).await?;
            }
            Ok::<_, Error>(page)
        };
        let page = page.await;
        if let Err(e) = &page {
            tracing::warn!("cannot load messages: {e}");
        }
        let live = &mut *live.lock();
        if let (Some(state), Some(store)) = (live.timelines.get_mut(&id), &mut live.store) {
            let is_ok = page.is_ok();
            state.finish(load.part, page.ok(), store);
            state.publish(store, &live.outbox);
            if is_ok && state.is_complete() {
                let messages = state.items.iter().map(|item| &item.message);
                let place = state.place(store);
                live.cache.save(&place, messages, state.found_oldest, store);
            }
        }
    }
}

/// What an earlier run or connection left, while the server does not answer.
fn show_saved(live: &Live, id: u64, realm: &Url) {
    let (session, account_id, place, since, self_id, words) = {
        let live = &mut *live.lock();
        let is_live = live.is_live();
        let (Some(state), Some(store)) = (live.timelines.get_mut(&id), &live.store) else {
            return;
        };
        if state.loaded || state.asked_saved || is_live && state.all != Failed {
            return;
        }
        state.asked_saved = true;
        let place = state.place(store);
        let channel = match place {
            Conversation::Topic(channel, _) => Some(channel),
            _ => None,
        };
        (
            live.cache.session().clone(),
            live.cache.account_id(),
            place,
            store.kept_since(channel, outbox::now()),
            store.user_id,
            store.alert_words.clone(),
        )
    };
    // reading and parsing take a while, so they come between the locks
    let messages = saved_messages(&session, account_id, &place, since).into_iter();
    let items = messages.map(|message| Item::new(message, realm, self_id, &words));
    let items = items.collect();
    let live = &mut *live.lock();
    if let (Some(state), Some(store)) = (live.timelines.get_mut(&id), &mut live.store)
        && state.place(store) == place
    {
        state.show_saved(items, store);
        state.publish(store, &live.outbox);
    }
}

/// The character, or else the address of the image.
pub(super) fn emoji_look(
    store: &Store,
    realm: &Url,
    kind: ReactionType,
    code: &str,
) -> (Option<String>, Option<String>) {
    match kind {
        ReactionType::RealmEmoji => {
            let emoji = store.realm.emoji.get(code);
            (None, emoji.map(|e| absolute(realm, &e.source_url)))
        }
        // the only one there is
        ReactionType::ZulipExtraEmoji => {
            let path = format!("/static/generated/emoji/images/emoji/unicode/{code}.png");
            (None, Some(absolute(realm, &path)))
        }
        ReactionType::UnicodeEmoji => (emoji_from_code(code), None),
        ReactionType::Unknown => (None, None),
    }
}

pub(super) fn reactions(realm: &Url, reactions: &[Reaction], store: &Store) -> Vec<ReactionRow> {
    let name = |id| person(store, realm, id, "Someone", None).0;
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
        let (emoji, image_url) = emoji_look(store, realm, r.reaction_type, &r.emoji_code);
        groups.push(ReactionRow {
            kind: r.reaction_type,
            name: r.emoji_name.clone(),
            code: r.emoji_code.clone(),
            emoji,
            image_url,
            user_ids: vec![r.user_id],
            names: vec![name(r.user_id)],
            mine,
        });
    }
    groups
}

pub(super) async fn fetch(
    client: &Client,
    narrow: &Narrow,
    range: &Range,
) -> Result<MessagePage, Error> {
    waiting_out_limits(|| client.messages(narrow, range)).await
}

pub(super) async fn waiting_out_limits<T, F: Future<Output = Result<T, Error>>>(
    request: impl Fn() -> F,
) -> Result<T, Error> {
    loop {
        match request().await {
            Err(Error::RateLimited { retry_after }) => {
                // lists come after what the person does, which shares the limit
                let wait = retry_after.unwrap_or_default();
                sleep(wait.max(Duration::from_secs(1))).await;
            }
            answer => return answer,
        }
    }
}

/// Asks for the first message of each topic.
async fn find_roots(
    client: &Client,
    channel: u64,
    topics: Vec<TopicKey>,
) -> Result<Vec<(TopicKey, u64)>, Error> {
    let mut topics = topics.into_iter();
    let mut roots = vec![];
    let mut running: JoinSet<Result<_, Error>> = JoinSet::new();
    loop {
        while running.len() < LOOKUPS
            && let Some(topic) = topics.next()
        {
            let client = client.clone();
            running.spawn(async move {
                let narrow = Narrow::default().channel(channel).topic(&topic.name);
                let range = Range {
                    anchor: Anchor::Oldest,
                    include_anchor: true,
                    num_before: 0,
                    num_after: 1,
                };
                let page = fetch(&client, &narrow, &range).await?;
                Ok(page.messages.first().map(|first| (topic, first.id)))
            });
        }
        match running.join_next().await {
            Some(Ok(root)) => roots.extend(root?),
            Some(Err(e)) => std::panic::resume_unwind(e.into_panic()),
            None => return Ok(roots),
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
    /// Only the first messages of threads that became unknown.
    Roots,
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
    /// Set if it needs [`Page::roots`].
    channel: Option<u64>,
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
            roots: vec![],
        }
    }
}

#[derive(Default)]
struct Page {
    items: Vec<Item>,
    found_oldest: bool,
    found_newest: bool,
    /// The answers to [`TimelineState::unknown_roots`].
    roots: Vec<(TopicKey, u64)>,
}

#[derive(Clone, Debug)]
struct Item {
    message: Message,
    topic: TopicKey,
    content: Vec<Block>,
    /// Changes with everything the row shows.
    version: u64,
}

impl Item {
    fn new(message: Message, realm: &Url, self_id: u64, alert_words: &[String]) -> Self {
        let mut item = Self {
            topic: TopicKey::new(&*message.subject),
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
    /// Written with `/me`, or with a thread below.
    is_alone: bool,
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
        thread: Option<Thread>,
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
    More { failed: bool, paused: bool },
}

/// [`ThreadRow`] without what takes time to look up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Thread {
    topic: String,
    replies: u32,
    is_exact: bool,
    last_reply: Option<i64>,
    people: Vec<u64>,
    unread: u32,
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
    pub target: TimelineTarget,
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
    roots: Progress,
    is_linked: bool,
    /// Pages in a row that brought hardly any rows, at each end.
    thin_older: u32,
    thin_newer: u32,
    during_load: Vec<EventData>,
    /// Whether there are saved messages is known.
    asked_saved: bool,

    first_unread: Option<u64>,
    /// Those that need no marking as read: it is under way, or the person made them unread.
    seen: HashSet<u64>,
    /// The others who type, and until when to believe it.
    typing: Vec<(u64, Instant)>,
    typing_changed: Arc<Notify>,
    last_version: u64,
    day: fn(i64) -> i32,

    entries: Vec<Entry>,
    /// With [`TimelineUpdate::level`], `new_replies` and `is_outdated`.
    sent: Option<(TimelineTarget, ThreadLevel, u32, bool)>,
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
            roots: Idle,
            is_linked: false,
            thin_older: 0,
            thin_newer: 0,
            during_load: vec![],
            asked_saved: false,
            first_unread: None,
            seen: HashSet::new(),
            typing: vec![],
            typing_changed: Arc::default(),
            last_version: 0,
            day: local_day,
            entries: vec![],
            sent: None,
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
        self.sent = Some((self.target.clone(), ThreadLevel::Default, 0, false));
        // fails only when nobody listens
        let _ = self.updates.try_send(TimelineUpdate {
            is_linked: self.is_linked,
            level: ThreadLevel::Default,
            new_replies: 0,
            is_outdated: false,
            target: self.target.clone(),
            diffs: vec![ListDiff::Reset(vec![Row::Loading])],
        });
    }

    /// Loads everything again, but keeps what is there until that has come.
    // ponytail: brings two pages; someone far up in a long topic loses their place. Fetch only
    // the missing messages if that is a nuisance
    /// A new thread has started.
    pub fn redirect(&mut self, to: TimelineTarget, is_linked: bool) {
        self.target = to;
        self.is_linked = is_linked;
        self.reload();
    }

    pub fn reload(&mut self) {
        if self.loaded {
            self.anchor = match self.items.get(self.items.len() / 2) {
                Some(middle) if !self.found_newest => Anchor::Id(middle.message.id),
                _ => Anchor::Newest,
            };
        }
        self.all = Wanted;
    }

    /// Until the first page comes. What is there then is replaced.
    fn show_saved(&mut self, items: Vec<Item>, store: &mut Store) {
        let is_there = |id| items.iter().any(|item| item.message.id == id);
        if self.loaded || matches!(self.anchor, Anchor::Id(id) if !is_there(id)) {
            return;
        }
        if let Some(channel) = self.target.channel() {
            for item in items.iter().filter(|item| !item.topic.name.is_empty()) {
                let topic = item.topic.clone();
                store.thread_roots.guess(channel, topic, item.message.id);
            }
        }
        self.items.clear();
        items.into_iter().for_each(|item| self.insert(item));
    }

    fn is_outdated(&self) -> bool {
        !self.loaded && !self.items.is_empty()
    }

    /// Everything from the first message here to the newest one is there.
    fn is_complete(&self) -> bool {
        self.loaded && self.all == Idle && self.found_newest
    }

    /// Tries again what failed.
    pub fn retry(&mut self) {
        for progress in [
            &mut self.all,
            &mut self.older,
            &mut self.newer,
            &mut self.roots,
        ] {
            if *progress == Failed {
                *progress = Wanted;
            }
        }
    }

    fn want(&mut self, older: bool) {
        if self.all == Failed {
            self.all = Wanted;
        }
        if self.roots == Failed {
            self.roots = Wanted;
        }
        let (part, found, thin) = if older {
            (&mut self.older, self.found_oldest, &mut self.thin_older)
        } else {
            (&mut self.newer, self.found_newest, &mut self.thin_newer)
        };
        if self.loaded && !found && matches!(part, Idle | Failed) {
            *part = Wanted;
            if *thin >= THIN_PAGES {
                *thin = 0;
            }
        }
    }

    fn is_running(&self) -> bool {
        [self.all, self.older, self.newer, self.roots].contains(&Running)
    }

    fn next_load(&mut self, store: &Store) -> Option<Load> {
        if self.is_running() {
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
        } else if self.roots == Wanted {
            (Part::Roots, &mut self.roots)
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
            // makes no such request
            Part::Roots => (Anchor::Newest, 0, 0),
        };
        let channel = self.target.channel();
        let anchor = match anchor {
            // for the server it could be an answer in a thread
            Anchor::FirstUnread if channel.is_some() => {
                let mut unread = store.unreads.messages(&self.place(store));
                edge(unread.next())
            }
            anchor => anchor,
        };
        let narrow = match channel {
            Some(channel) => Narrow::default().channel(channel),
            None => self.target.narrow(store.user_id),
        };
        Some(Load {
            part,
            narrow,
            range: Range {
                anchor,
                include_anchor: part == Part::All,
                num_before,
                num_after,
            },
            channel,
            self_id: store.user_id,
            alert_words: store.alert_words.clone(),
        })
    }

    /// `None` for a request that failed.
    fn finish(&mut self, part: Part, page: Option<Page>, store: &mut Store) {
        let events = std::mem::take(&mut self.during_load);
        if self.all == Wanted {
            // it was for another topic or an earlier snapshot
            (self.older, self.newer, self.roots) = (Idle, Idle, Idle);
            return;
        }
        let progress = match part {
            Part::All => &mut self.all,
            Part::Older => &mut self.older,
            Part::Newer => &mut self.newer,
            Part::Roots => &mut self.roots,
        };
        let Some(page) = page else {
            *progress = Failed;
            return;
        };
        *progress = Idle;
        if matches!(self.target, TimelineTarget::NewThread { .. })
            && let Some(thread) = page.items.iter().find_map(|item| thread_of(&item.message))
        {
            // someone started it, and we missed that
            return self.redirect(thread, false);
        }
        let found_no_root = part == Part::Roots && page.roots.is_empty();
        if let Some(channel) = self.target.channel() {
            for (topic, id) in page.roots {
                store.thread_roots.set(channel, topic, id);
            }
        }
        let ends = [page.items.first(), page.items.last()].map(|i| i.map(|i| i.message.id));
        if part == Part::All {
            self.items.clear();
            (self.oldest, self.newest) = (None, None);
            (self.older, self.newer) = (Idle, Idle);
            (self.thin_older, self.thin_newer) = (0, 0);
        }
        let rows_before = self.rows_at(store);
        if matches!(part, Part::All | Part::Older) {
            self.found_oldest = page.found_oldest;
            self.oldest = ends[0].or(self.oldest);
        }
        if matches!(part, Part::All | Part::Newer) {
            self.found_newest = page.found_newest;
            self.newest = ends[1].or(self.newest);
        }
        for item in page.items {
            self.insert(item);
        }
        for event in &events {
            store.thread_roots.apply(event);
            self.change(event, store);
        }
        self.see_roots(store);
        if found_no_root && self.roots == Wanted {
            // the event that explains it is on its way
            self.roots = Failed;
        }
        self.count_rows(part, rows_before, store);
        if !self.loaded {
            self.loaded = true;
            let unread = &store.unreads;
            let main = unread.messages(&self.place(store)).next();
            let mut shown = self.items.iter().filter(|item| self.is_row(item, store));
            let shown = shown.find(|item| self.target.channel().is_some() && !item.has("read"));
            let shown = shown.map(|item| item.message.id);
            self.first_unread = main.into_iter().chain(shown).min();
        }
    }

    /// A channel can have long stretches of answers, which are not shown there.
    fn count_rows(&mut self, part: Part, before: usize, store: &Store) {
        if self.target.channel().is_none() {
            return;
        }
        let is_thin = self.rows_at(store).saturating_sub(before) < PAGE as usize / 5;
        let count = |thin: &mut u32| *thin = if is_thin { *thin + 1 } else { 0 };
        if matches!(part, Part::All | Part::Older) {
            count(&mut self.thin_older);
            let goes_on = 1..THIN_PAGES;
            if !self.found_oldest && self.older == Idle && goes_on.contains(&self.thin_older) {
                self.older = Wanted;
            }
        }
        if part == Part::Newer {
            count(&mut self.thin_newer);
        }
    }

    fn rows_at(&self, store: &Store) -> usize {
        let rows = self.items.iter().filter(|item| self.is_row(item, store));
        rows.count()
    }

    /// In a channel only main messages and those that threads start from.
    fn is_row(&self, item: &Item, store: &Store) -> bool {
        self.target.channel().is_none_or(|channel| {
            let root = store.thread_roots.get(channel, &item.topic);
            item.topic.name.is_empty() || root == Some(item.message.id)
        })
    }

    /// The threads whose first message has to be asked for. With what a request brought, those
    /// that are left after it.
    fn unknown_roots(&self, brought: Option<(Part, &Page)>, store: &Store) -> Vec<TopicKey> {
        let Some(channel) = self.target.channel() else {
            return vec![];
        };
        let (items, found_oldest) = match brought {
            Some((Part::All, page)) => (&[][..], page.found_oldest),
            Some((_, page)) => (&self.items[..], self.found_oldest || page.found_oldest),
            None => (&self.items[..], self.found_oldest),
        };
        // they are all here
        if found_oldest {
            return vec![];
        }
        let new = brought.map_or(&[][..], |(_, page)| &page.items);
        // a page does not wait for those that can be guessed; they are asked for after it
        let can_wait = brought.is_some_and(|(part, _)| part != Part::Roots);
        let roots = &store.thread_roots;
        let is_known = |topic: &TopicKey| {
            roots.is_certain(channel, topic) || can_wait && roots.get(channel, topic).is_some()
        };
        let topics = items.iter().chain(new).map(|item| &item.topic);
        let topics: HashSet<_> = topics
            .filter(|topic| !topic.name.is_empty() && !is_known(topic))
            .collect();
        topics.into_iter().cloned().collect()
    }

    /// Takes the first messages of threads from what is loaded if that is everything, else asks
    /// for them.
    fn see_roots(&mut self, store: &mut Store) {
        let Some(channel) = self.target.channel() else {
            return;
        };
        if self.found_oldest && self.all == Idle {
            // from the end, so that the first one stays
            for item in self.items.iter().rev() {
                if !item.topic.name.is_empty() {
                    let topic = item.topic.clone();
                    store.thread_roots.set(channel, topic, item.message.id);
                }
            }
        } else if self.roots != Running && !self.unknown_roots(None, store).is_empty() {
            self.roots = Wanted;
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
    pub fn apply(&mut self, event: &EventData, store: &mut Store) {
        self.watch_typing(event, store);
        if self.is_running() {
            self.during_load.push(event.clone());
        }
        if self.loaded {
            self.change(event, store);
            if matches!(
                event,
                EventData::Message { .. }
                    | EventData::UpdateMessage { .. }
                    | EventData::DeleteMessage { .. }
            ) {
                self.see_roots(store);
            }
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

    /// Whether it belongs to what is loaded here, shown or not.
    fn covers(&self, place: &Conversation, store: &Store) -> bool {
        match (self.target.channel(), place) {
            (Some(channel), Conversation::Topic(id, _)) => channel == *id,
            _ => *place == self.place(store),
        }
    }

    fn change(&mut self, event: &EventData, store: &Store) {
        match event {
            EventData::Message { message, flags, .. } => {
                if self.find(message.id).is_ok() {
                    // from a page; "mark all as read" from before it was sent can have
                    // changed it here
                    self.each(&[message.id], |item| item.message.flags = flags.clone());
                }
                // it can be older than a page that was made after it
                if self.found_newest
                    && self.is_after_start(message.id)
                    && Conversation::of(message, store.user_id)
                        .is_ok_and(|place| self.covers(&place, store))
                {
                    let mut message = message.clone();
                    message.flags = flags.clone();
                    self.newest = self.newest.max(Some(message.id));
                    self.oldest = self.oldest.or(Some(message.id));
                    let words = &store.alert_words;
                    self.insert(Item::new(message, &self.realm, store.user_id, words));
                }
            }
            EventData::UpdateMessage {
                message_id,
                rendered_content,
                ..
            } => {
                let realm = self.realm.clone();
                self.each(&[*message_id], |item| {
                    amend(&mut item.message, event);
                    if rendered_content.is_some() {
                        item.parse(&realm, store.user_id, &store.alert_words);
                    }
                });
                self.follow_move(event, store);
            }
            EventData::DeleteMessage { message_ids, .. } => self.remove(message_ids),
            EventData::FlagsAdded { messages, all, .. } => {
                let everything: Vec<_>;
                let ids = if *all {
                    everything = self.items.iter().map(|i| i.message.id).collect();
                    &everything
                } else {
                    messages
                };
                self.each(ids, |item| amend(&mut item.message, event));
            }
            EventData::FlagsRemoved { flag, messages, .. } => {
                self.each(messages, |item| amend(&mut item.message, event));
                // "mark as unread from here"
                if flag == "read" {
                    self.seen.extend(messages);
                    let ours = messages.iter().filter(|id| self.find(**id).is_ok());
                    self.first_unread = ours.min().copied().or(self.first_unread);
                }
            }
            EventData::ReactionAdded { message_id, .. }
            | EventData::ReactionRemoved { message_id, .. }
            | EventData::Submessage { message_id, .. } => {
                self.each(&[*message_id], |item| amend(&mut item.message, event));
            }
            // names, pictures, and who is muted
            EventData::UserChanged { person } => {
                let theirs = self.items.iter().map(|i| &i.message);
                let id = person.user_id;
                let theirs = theirs.filter(|m| {
                    m.sender_id == id
                        || m.reactions.iter().any(|r| r.user_id == id)
                        || m.submessages.iter().any(|s| s.sender_id == id)
                });
                let mut ids: Vec<_> = theirs.map(|m| m.id).collect();
                if self.target.channel().is_some() && !ids.is_empty() {
                    // they can be among those who answered
                    ids = self.items.iter().map(|i| i.message.id).collect();
                }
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
        let mut renames = renames(event).into_iter();
        if let Conversation::NewThread(_) = here {
            if let Some((_, to)) = renames.find(|(from, _)| *from == here) {
                self.redirect(to, false);
            }
            return;
        }
        if let TimelineTarget::Topic { channel_id, topic } = &moved.to {
            self.each(moved.message_ids, |item| {
                item.message.stream_id = Some(*channel_id);
                item.message.subject.clone_from(topic);
                item.topic = TopicKey::new(&**topic);
            });
        }
        let from_here = self.covers(&moved.from, store);
        let to_here = self.covers(&moved.to.place(store.user_id), store);
        let is_channel = self.target.channel().is_some();
        match (from_here, to_here) {
            // from one thread to another
            (true, true) if is_channel => {}
            (true, false) if is_channel => self.remove(moved.message_ids),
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

    /// By their first message.
    fn threads(&self, store: &Store) -> HashMap<u64, Thread> {
        let mut threads: HashMap<&TopicKey, Thread> = HashMap::new();
        let mut found = HashMap::new();
        let Some(channel) = self.target.channel() else {
            return found;
        };
        for item in self.items.iter().filter(|i| !i.topic.name.is_empty()) {
            if self.is_row(item, store) {
                let topic = item.topic.name.clone();
                let thread = Thread {
                    topic,
                    is_exact: self.found_newest,
                    ..Thread::default()
                };
                threads.insert(&item.topic, thread);
            } else if let Some(thread) = threads.get_mut(&item.topic) {
                thread.replies += 1;
                thread.last_reply = self.found_newest.then_some(item.message.timestamp);
                let person = item.message.sender_id;
                if thread.people.len() < PEOPLE && !thread.people.contains(&person) {
                    thread.people.push(person);
                }
            }
        }
        for (topic, mut thread) in threads {
            let Some(root) = store.thread_roots.get(channel, topic) else {
                continue;
            };
            let place = Conversation::Topic(channel, topic.clone());
            let policy = store.channels.topic_policies.get(&(channel, topic.clone()));
            if policy != Some(&VisibilityPolicy::Muted) {
                let unread = store.unreads.messages(&place).filter(|id| *id != root);
                thread.unread = unread.count() as u32;
            }
            found.insert(root, thread);
        }
        found
    }

    fn entries(&self, store: &Store, unsent: &[&Unsent]) -> Vec<Entry> {
        let mut out = vec![];
        let end = |progress, thin| match progress {
            Wanted | Running => End::Loading,
            Idle | Failed => End::More {
                failed: progress == Failed,
                paused: thin >= THIN_PAGES,
            },
        };
        let mut threads = self.threads(store);
        if !self.loaded {
            out.push(Entry::Top(end(self.all, 0)));
        } else if !self.found_oldest {
            out.push(Entry::Top(end(self.older, self.thin_older)));
        }
        let mut before = None;
        // Shown only when the place is certain: the message below it is the first unread one,
        // or it is known what comes before.
        let mut unread = self
            .first_unread
            .filter(|id| self.found_oldest || self.oldest.is_some_and(|oldest| oldest <= *id));
        for item in self.items.iter().filter(|item| self.is_row(item, store)) {
            let message = &item.message;
            let id = message.id;
            let thread = threads.remove(&id);
            let line = Line {
                sender_id: message.sender_id,
                timestamp: message.timestamp,
                is_alone: message.is_me_message || thread.is_some(),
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
                thread,
            });
        }
        if self.loaded && self.all == Failed {
            // what was missed is not there
            out.push(Entry::Bottom(end(self.all, 0)));
        } else if self.loaded && !self.found_newest {
            out.push(Entry::Bottom(end(self.newer, self.thin_newer)));
            // they come after messages that are not there yet
            return out;
        }
        for message in unsent {
            let line = Line {
                sender_id: store.user_id,
                timestamp: message.created_at,
                is_alone: message.text.starts_with("/me "),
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
                || last.is_alone
                || line.is_alone
        })
    }

    fn row(&self, entry: &Entry, store: &Store, unsent: &[&Unsent]) -> Row {
        match *entry {
            Entry::Top(End::Loading) | Entry::Bottom(End::Loading) => Row::Loading,
            Entry::Top(End::More { failed, paused }) => Row::LoadOlder { failed, paused },
            Entry::Bottom(End::More { failed, paused }) => Row::LoadNewer { failed, paused },
            Entry::Date(_, timestamp) => Row::DateSeparator { timestamp },
            Entry::Unread(_) => Row::UnreadMarker,
            Entry::Message {
                id,
                show_header,
                ref thread,
                ..
            } => {
                let at = self.find(id).expect("entries are made from the items");
                let item = &self.items[at];
                let message = &item.message;
                let avatar = message.avatar_url.as_deref();
                let hides_previews =
                    item.has("hide_link_previews") && item.content.iter().any(is_preview);
                let mut content = item.content.clone();
                if hides_previews {
                    content.retain(|block| !is_preview(block));
                }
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
                    sender_is_bot: store
                        .users
                        .by_id
                        .get(&message.sender_id)
                        .is_some_and(|user| user.is_bot),
                    avatar_url: avatar,
                    sender_status: status_emoji(store, &self.realm, message.sender_id),
                    timestamp: message.timestamp,
                    show_header,
                    content,
                    poll: poll(message, store),
                    todo: todo(message, store),
                    is_me_message: message.is_me_message,
                    reactions: reactions(&self.realm, &message.reactions, store),
                    edited: message.last_edit_timestamp.is_some(),
                    collapsed: item.has("collapsed"),
                    hides_previews,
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
                    thread: thread.as_ref().map(|thread| self.thread_row(thread, store)),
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
                    can_go_to_channel: message.can_go_to_channel() && self.has_main_messages(store),
                })
            }
        }
    }

    /// Whether the channel of a new thread takes messages without a topic.
    fn has_main_messages(&self, store: &Store) -> bool {
        let TimelineTarget::NewThread { channel_id, .. } = self.target else {
            return false;
        };
        let channel = store.channels.by_id.get(&channel_id);
        channel.is_some_and(|c| store.topics_policy(c) != TopicsPolicy::DisableEmptyTopic)
    }

    fn thread_row(&self, thread: &Thread, store: &Store) -> ThreadRow {
        let people = thread.people.iter().map(|&user_id| {
            let theirs = |item: &&Item| item.message.sender_id == user_id;
            let message = self.items.iter().find(theirs).map(|item| &item.message);
            let known = message.map_or("Someone", |m| &m.sender_full_name);
            let avatar = message.and_then(|m| m.avatar_url.as_deref());
            let (name, avatar_url) = person(store, &self.realm, user_id, known, avatar);
            ThreadPerson {
                user_id,
                name,
                avatar_url,
            }
        });
        ThreadRow {
            topic: thread.topic.clone(),
            replies: thread.replies,
            is_exact: thread.is_exact,
            last_reply: thread.last_reply,
            people: people.collect(),
            unread: thread.unread,
        }
    }

    /// Sends what changed since the last call, and starts requests that are wanted.
    pub fn publish(&mut self, store: &Store, outbox: &Outbox) {
        if [self.all, self.older, self.newer, self.roots].contains(&Wanted) {
            self.wanted.notify_one();
        }
        let place = self.place(store);
        // the timeline may know the message before the outbox does
        let there = |m: &&Unsent| !matches!(m.step, Step::Sent(id) if self.find(id).is_ok());
        let unsent: Vec<_> = outbox.at(&place, store.user_id).filter(there).collect();
        let entries = self.entries(store, &unsent);
        let make = |entry: &Entry| self.row(entry, store, &unsent);
        let diffs = diff(&self.entries, &entries, Entry::id, make);
        self.entries = entries;
        let level = match &place {
            Conversation::Topic(channel, topic) => threads::level(store, *channel, topic),
            _ => ThreadLevel::Default,
        };
        let channel = self.target.channel();
        let new_replies = channel.map_or(0, |id| threads::with_new_replies(store, id));
        let is_outdated = self.is_outdated();
        let now = Some((self.target.clone(), level, new_replies, is_outdated));
        if diffs.is_empty() && self.sent == now {
            return;
        }
        self.sent = now;
        // fails only when nobody listens
        let _ = self.updates.try_send(TimelineUpdate {
            is_linked: self.is_linked,
            level,
            new_replies,
            is_outdated,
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
    pub message_ids: &'a [u64],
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

/// What an event does to a message that it is about, except for moving it.
pub(crate) fn amend(message: &mut Message, event: &EventData) {
    match event {
        EventData::UpdateMessage {
            rendering_only,
            flags,
            edit_timestamp,
            content,
            rendered_content,
            is_me_message,
            ..
        } => {
            message.flags.clone_from(flags);
            if let Some(is_me) = is_me_message {
                message.is_me_message = *is_me;
            }
            if content.is_some() && !rendering_only {
                message.last_edit_timestamp = Some(*edit_timestamp);
            }
            if let Some(html) = rendered_content {
                message.content.clone_from(html);
            }
        }
        EventData::FlagsAdded { flag, .. } => {
            if !message.flags.contains(flag) {
                message.flags.push(flag.clone());
            }
        }
        EventData::FlagsRemoved { flag, .. } => message.flags.retain(|f| f != flag),
        EventData::ReactionAdded { reaction, .. } => {
            if !message.reactions.iter().any(|r| same(r, reaction)) {
                message.reactions.push(reaction.clone());
            }
        }
        EventData::ReactionRemoved { reaction, .. } => {
            message.reactions.retain(|r| !same(r, reaction));
        }
        EventData::Submessage {
            message_id,
            submessage_id,
            sender_id,
            msg_type,
            content,
        } => {
            let steps = &mut message.submessages;
            if !steps.iter().any(|step| step.id == *submessage_id) {
                steps.push(Submessage {
                    id: *submessage_id,
                    message_id: *message_id,
                    sender_id: *sender_id,
                    msg_type: msg_type.clone(),
                    content: content.clone(),
                });
            }
        }
        _ => {}
    }
}

/// The conversations that are somewhere else after this, for what was written there.
pub(crate) fn renames(event: &EventData) -> Vec<(Conversation, TimelineTarget)> {
    let Some(moved) = topic_move(event) else {
        return vec![];
    };
    let is_main = |place: &Conversation| matches!(place, Conversation::Topic(_, topic) if topic.name.is_empty());
    if !is_main(&moved.from) {
        let topic = moved.whole.then_some((moved.from, moved.to));
        return topic.into_iter().collect();
    }
    if is_main(&moved.to.place(0)) {
        return vec![];
    }
    // the channel stays, but threads start
    let threads = moved.message_ids.iter();
    let threads = threads.map(|id| (Conversation::NewThread(*id), moved.to.clone()));
    threads.collect()
}

/// Of a link; the link itself stays. Not pictures, which can be all there is.
fn is_preview(block: &Block) -> bool {
    matches!(block, Block::LinkPreview { .. } | Block::VideoLink { .. })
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
