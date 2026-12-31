//! Lists of threads, the one with the latest message first.

use std::{
    cmp::Reverse,
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use tokio::{runtime::Runtime, sync::Notify};
use url::Url;
use zooslick_api::{
    Anchor, Client, EventData, Message, MoveMessage, Narrow, PropagateMode, Range, VisibilityPolicy,
};

use super::{
    ListDiff, TimelineTarget, diff::Listener, person, timeline::fetch,
    timeline::waiting_out_limits, topic_move,
};
use crate::{
    AbortOnDrop, Core, Error, Result, content,
    store::{Conversation, Count, Store, TopicKey, outbox},
    sync::Live,
    thread::name::new_name,
};

const RESOLVED: &str = "✔ ";
/// Threads per page.
const PAGE: usize = 30;
const MESSAGES: u32 = 100;
/// Requests for one page: a few threads can have all the latest messages.
const TRIES: u32 = 5;
/// Characters of a message to show.
const PREVIEW: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ThreadScope {
    /// Those that we follow, in all channels.
    Followed,
    Channel(u64),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ThreadLevel {
    /// As the channel.
    #[default]
    Default,
    Followed,
    Muted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ThreadsRow {
    Thread(ThreadItem),
    Loading,
    /// Call [`ThreadList::load_more`] when the person asks.
    LoadMore {
        failed: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ThreadItem {
    pub channel_id: u64,
    pub channel_name: String,
    /// As the server knows it.
    pub topic: String,
    /// Without the mark of a resolved thread.
    pub name: String,
    pub is_resolved: bool,
    pub level: ThreadLevel,
    pub unread: u32,
    pub mentions: u32,
    /// Of the last message.
    pub sender_name: String,
    pub avatar_url: String,
    pub text: String,
    pub timestamp: i64,
}

impl ThreadItem {
    pub fn target(&self) -> TimelineTarget {
        TimelineTarget::Topic {
            channel_id: self.channel_id,
            topic: self.topic.clone(),
        }
    }
}

/// Tells rows apart, whatever they show.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ThreadsKey {
    Thread(u64, String),
    End,
}

impl ThreadsRow {
    pub fn key(&self) -> ThreadsKey {
        match self {
            Self::Thread(row) => {
                let topic = TopicKey::new(&*row.topic);
                ThreadsKey::Thread(row.channel_id, topic.folded().to_owned())
            }
            Self::Loading | Self::LoadMore { .. } => ThreadsKey::End,
        }
    }
}

/// What a person sees of a thread besides its messages, and may do with it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ThreadState {
    /// Without the mark of a resolved thread.
    pub name: String,
    pub is_resolved: bool,
    pub level: ThreadLevel,
    pub can_rename: bool,
    pub can_resolve: bool,
}

/// Its name, and whether it is resolved.
pub(crate) fn split_name(topic: &str) -> (&str, bool) {
    match topic.strip_prefix(RESOLVED) {
        // more than one mark means the same
        Some(name) => (name.trim_start_matches(['✔', ' ']), true),
        None => (topic, false),
    }
}

pub(crate) fn level(store: &Store, channel_id: u64, topic: &TopicKey) -> ThreadLevel {
    let policy = store
        .channels
        .topic_policies
        .get(&(channel_id, topic.clone()));
    match policy {
        Some(VisibilityPolicy::Followed) => ThreadLevel::Followed,
        Some(VisibilityPolicy::Muted) => ThreadLevel::Muted,
        _ => ThreadLevel::Default,
    }
}

/// Threads of a channel with replies that we did not read. The first message is not a reply.
pub(crate) fn with_new_replies(store: &Store, channel_id: u64) -> u32 {
    let threads = store.unreads.places().filter(|(place, last)| match place {
        Conversation::Topic(id, topic) => {
            *id == channel_id
                && !topic.name.is_empty()
                && !store.is_muted(place)
                && store.thread_roots.get(channel_id, topic) != Some(*last)
        }
        _ => false,
    });
    threads.count() as u32
}

pub(crate) fn followed_with_unread(store: &Store) -> u32 {
    let threads = store.unreads.places().filter(|(place, _)| match place {
        Conversation::Topic(id, topic) => level(store, *id, topic) == ThreadLevel::Followed,
        _ => false,
    });
    threads.count() as u32
}

type Key = (u64, TopicKey);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Last {
    id: u64,
    sender_id: u64,
    sender_name: String,
    avatar_url: Option<String>,
    timestamp: i64,
    text: String,
}

fn preview(html: &str, realm: &Url) -> String {
    let text = content::plain_text(&content::parse(html, realm));
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().take(PREVIEW).collect()
}

/// `None` for messages that are in no thread.
fn thread(message: &Message, realm: &Url) -> Option<(Key, Last)> {
    let channel = message.stream_id.filter(|_| !message.subject.is_empty())?;
    let last = Last {
        id: message.id,
        sender_id: message.sender_id,
        sender_name: message.sender_full_name.clone(),
        avatar_url: message.avatar_url.clone(),
        timestamp: message.timestamp,
        text: preview(&message.content, realm),
    };
    Some(((channel, TopicKey::new(&*message.subject)), last))
}

fn add(known: &mut HashMap<Key, Last>, key: Key, last: Last) {
    match known.get_mut(&key) {
        Some(old) if old.id > last.id => {}
        // also a new spelling of the topic
        _ => {
            known.remove(&key);
            known.insert(key, last);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// The first page, in place of everything there is.
    All,
    More,
}

/// The next page of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Rest {
    /// Followed threads with messages before this one.
    Before(Option<u64>),
    /// The last messages of the channel's other threads, the newest first.
    Messages(Vec<u64>),
    None,
}

#[derive(Debug)]
struct Page {
    threads: Vec<(Key, Last)>,
    rest: Rest,
}

pub(crate) struct ThreadListState {
    scope: ThreadScope,
    realm: Url,
    known: HashMap<Key, Last>,
    rest: Rest,
    wanted: Option<Part>,
    running: Option<Part>,
    failed: Option<Part>,
    /// Messages that came while a request ran, which may not know them.
    during_load: Vec<(Key, Last)>,
    wake: Arc<Notify>,
    listener: Listener<ThreadsRow>,
}

impl ThreadListState {
    fn new(
        scope: ThreadScope,
        realm: Url,
    ) -> (Self, async_channel::Receiver<Vec<ListDiff<ThreadsRow>>>) {
        let (listener, updates) = Listener::new();
        let state = Self {
            scope,
            realm,
            known: HashMap::new(),
            rest: Rest::None,
            wanted: Some(Part::All),
            running: None,
            failed: None,
            during_load: vec![],
            wake: Arc::default(),
            listener,
        };
        (state, updates)
    }

    pub fn reload(&mut self) {
        self.wanted = Some(Part::All);
        self.failed = None;
    }

    /// Tries again what failed.
    pub fn retry(&mut self) {
        if let Some(part) = self.failed.take() {
            self.wanted.get_or_insert(part);
        }
    }

    fn more(&mut self) {
        if self.failed.is_some() {
            self.retry();
        } else if self.rest != Rest::None && self.running.is_none() {
            self.wanted.get_or_insert(Part::More);
        }
    }

    /// Where the wanted page starts; `None` for the first one.
    fn next_load(&mut self) -> Option<(Part, Rest)> {
        if self.running.is_some() {
            return None;
        }
        let part = self.wanted.take()?;
        self.running = Some(part);
        self.during_load.clear();
        Some((part, self.rest.clone()))
    }

    fn finish(&mut self, page: Option<Page>) {
        let Some(part) = self.running.take() else {
            return;
        };
        let Some(page) = page else {
            self.failed = self.wanted.is_none().then_some(part);
            return;
        };
        if part == Part::All {
            self.known.clear();
        }
        let new = self.during_load.drain(..);
        for (key, last) in page.threads.into_iter().chain(new) {
            add(&mut self.known, key, last);
        }
        self.rest = page.rest;
    }

    /// `store` has the event already.
    pub fn apply(&mut self, event: &EventData, store: &Store) {
        match event {
            EventData::Message { message, .. } => {
                let Some((key, last)) = thread(message, &self.realm) else {
                    return;
                };
                if self.shows(store, &key) {
                    if self.running.is_some() {
                        self.during_load.push((key.clone(), last.clone()));
                    }
                    add(&mut self.known, key, last);
                }
            }
            EventData::UserTopic { user_topic } => {
                let key = (user_topic.stream_id, TopicKey::new(&*user_topic.topic_name));
                if self.scope == ThreadScope::Followed
                    && self.shows(store, &key)
                    && !self.known.contains_key(&key)
                {
                    self.reload();
                }
            }
            EventData::UpdateMessage {
                message_id,
                rendered_content,
                ..
            } => {
                if let Some(html) = rendered_content {
                    let during = self.during_load.iter_mut().map(|(_, last)| last);
                    let all = self.known.values_mut().chain(during);
                    for last in all.filter(|last| last.id == *message_id) {
                        last.text = preview(html, &self.realm);
                    }
                }
                if let Some(moved) = topic_move(event) {
                    self.moved(&moved.from, &moved.to, moved.whole);
                }
            }
            EventData::DeleteMessage { message_ids, .. }
                if self.running.is_some()
                    || self.known.values().any(|l| message_ids.contains(&l.id)) =>
            {
                self.known.retain(|_, last| !message_ids.contains(&last.id));
                self.reload();
            }
            _ => {}
        }
    }

    fn moved(&mut self, from: &Conversation, to: &TimelineTarget, whole: bool) {
        let concerns = |channel: u64| match self.scope {
            ThreadScope::Followed => true,
            ThreadScope::Channel(id) => id == channel,
        };
        let (Conversation::Topic(from, old), Conversation::Topic(to, new)) = (from, to.place(0))
        else {
            return;
        };
        if !concerns(*from) && !concerns(to) {
            return;
        }
        let old = (*from, old.clone());
        // shows the new name at once; what else changed comes with the page
        if whole
            && !new.name.is_empty()
            && concerns(to)
            && let Some(last) = self.known.remove(&old)
        {
            add(&mut self.known, (to, new), last);
        }
        self.reload();
    }

    fn shows(&self, store: &Store, (channel, topic): &Key) -> bool {
        match self.scope {
            ThreadScope::Followed => level(store, *channel, topic) == ThreadLevel::Followed,
            ThreadScope::Channel(id) => id == *channel,
        }
    }

    fn rows(&self, store: &Store) -> Vec<ThreadsRow> {
        let known = self.known.iter();
        let mut threads: Vec<_> = known.filter(|(key, _)| self.shows(store, key)).collect();
        threads.sort_by_key(|(_, last)| Reverse(last.id));
        let rows = threads.into_iter().map(|((channel_id, topic), last)| {
            let place = Conversation::Topic(*channel_id, topic.clone());
            let Count { unread, mentions } = store.unreads.count(&place);
            let (name, is_resolved) = split_name(&topic.name);
            let channel = store.channels.by_id.get(channel_id);
            let (sender_name, avatar_url) = person(
                store,
                &self.realm,
                last.sender_id,
                &last.sender_name,
                last.avatar_url.as_deref(),
            );
            let is_hidden = store.users.muted.contains(&last.sender_id);
            ThreadsRow::Thread(ThreadItem {
                channel_id: *channel_id,
                channel_name: channel.map_or("Unknown channel", |c| &c.name).to_owned(),
                topic: topic.name.clone(),
                name: name.to_owned(),
                is_resolved,
                level: level(store, *channel_id, topic),
                unread,
                mentions,
                sender_name: if is_hidden {
                    "Muted person".into()
                } else {
                    sender_name
                },
                avatar_url,
                text: if is_hidden {
                    String::new()
                } else {
                    last.text.clone()
                },
                timestamp: last.timestamp,
            })
        });
        let mut rows: Vec<_> = rows.collect();
        let part = self.running.or(self.wanted);
        if self.failed.is_some() {
            rows.push(ThreadsRow::LoadMore { failed: true });
        } else if part == Some(Part::More) || part.is_some() && rows.is_empty() {
            rows.push(ThreadsRow::Loading);
        } else if self.rest != Rest::None {
            rows.push(ThreadsRow::LoadMore { failed: false });
        }
        rows
    }

    /// Sends what changed, and starts requests that are wanted.
    pub fn publish(&mut self, store: &Store) {
        if self.wanted.is_some() {
            self.wake.notify_one();
        }
        let rows = self.rows(store);
        self.listener.publish(&rows, ThreadsRow::key);
    }
}

/// An open list. Drop it when it is no longer shown.
pub struct ThreadList {
    id: u64,
    live: Arc<Live>,
    updates: async_channel::Receiver<Vec<ListDiff<ThreadsRow>>>,
    _task: AbortOnDrop<()>,
}

impl ThreadList {
    fn open(rt: &Runtime, client: Client, live: Arc<Live>, scope: ThreadScope) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let (mut state, updates) = ThreadListState::new(scope, client.realm().clone());
        let wake = state.wake.clone();
        {
            let live = &mut *live.lock();
            if let Some(store) = &live.store {
                state.publish(store);
            }
            live.thread_lists.insert(id, state);
        }
        let task = rt.spawn(load(client, live.clone(), id, scope, wake));
        Self {
            id,
            live,
            updates,
            _task: AbortOnDrop(task),
        }
    }

    /// The first update holds the first rows. For one listener only.
    pub fn updates(&self) -> async_channel::Receiver<Vec<ListDiff<ThreadsRow>>> {
        self.updates.clone()
    }

    pub fn load_more(&self) {
        let live = &mut *self.live.lock();
        if let (Some(state), Some(store)) = (live.thread_lists.get_mut(&self.id), &live.store) {
            state.more();
            state.publish(store);
        }
    }
}

impl Drop for ThreadList {
    fn drop(&mut self) {
        self.live.lock().thread_lists.remove(&self.id);
    }
}

async fn load(client: Client, live: Arc<Live>, id: u64, scope: ThreadScope, wake: Arc<Notify>) {
    loop {
        let next = {
            let live = &mut *live.lock();
            let Some(state) = live.thread_lists.get_mut(&id) else {
                return;
            };
            // events tell what changes only once there is a store
            let store = live.store.as_ref().filter(|_| !live.is_saved);
            store.and_then(|_| state.next_load())
        };
        let Some((part, rest)) = next else {
            wake.notified().await;
            continue;
        };
        let page = match (scope, part) {
            (ThreadScope::Followed, _) => {
                let before = match rest {
                    Rest::Before(id) if part == Part::More => id,
                    _ => None,
                };
                followed(&client, before).await
            }
            (ThreadScope::Channel(channel), _) => {
                let rest = match rest {
                    Rest::Messages(ids) if part == Part::More => Some(ids),
                    _ => None,
                };
                in_channel(&client, channel, rest).await
            }
        };
        if let Err(e) = &page {
            tracing::warn!("cannot load threads: {e}");
        }
        let live = &mut *live.lock();
        if let (Some(state), Some(store)) = (live.thread_lists.get_mut(&id), &live.store) {
            state.finish(page.ok());
            state.publish(store);
        }
    }
}

async fn followed(client: &Client, before: Option<u64>) -> zooslick_api::Result<Page> {
    let narrow = Narrow::default().term("is", "followed");
    let mut range = Range {
        anchor: before.map_or(Anchor::Newest, Anchor::Id),
        include_anchor: before.is_none(),
        num_before: MESSAGES,
        num_after: 0,
    };
    let mut known = HashMap::new();
    let mut rest = Rest::None;
    for _ in 0..TRIES {
        let page = fetch(client, &narrow, &range).await?;
        let oldest = page.messages.first().map(|message| message.id);
        let threads = page.messages.iter();
        for (key, last) in threads.filter_map(|message| thread(message, client.realm())) {
            add(&mut known, key, last);
        }
        rest = match oldest {
            Some(_) if !page.found_oldest => Rest::Before(oldest),
            _ => Rest::None,
        };
        let Rest::Before(Some(oldest)) = rest else {
            break;
        };
        if known.len() >= PAGE {
            break;
        }
        range.anchor = Anchor::Id(oldest);
        range.include_anchor = false;
    }
    Ok(Page {
        threads: known.into_iter().collect(),
        rest,
    })
}

async fn in_channel(
    client: &Client,
    channel_id: u64,
    rest: Option<Vec<u64>>,
) -> zooslick_api::Result<Page> {
    let mut ids = match rest {
        Some(ids) => ids,
        None => {
            let topics = waiting_out_limits(|| client.topics(channel_id)).await?;
            let topics = topics.into_iter().filter(|topic| !topic.name.is_empty());
            topics.map(|topic| topic.max_id).collect()
        }
    };
    let later = ids.split_off(ids.len().min(PAGE));
    let messages = match ids.is_empty() {
        true => vec![],
        false => waiting_out_limits(|| client.messages_by_id(&ids)).await?,
    };
    let threads = messages.iter();
    Ok(Page {
        threads: threads
            .filter_map(|message| thread(message, client.realm()))
            .collect(),
        rest: match later.is_empty() {
            true => Rest::None,
            false => Rest::Messages(later),
        },
    })
}

/// Follows the threads that others start from our messages, if the server does not.
pub(crate) async fn follow_ours(client: Client, live: Arc<Live>, wanted: Arc<Notify>) {
    loop {
        wanted.notified().await;
        loop {
            let next = live.lock().started.first().cloned();
            let Some(thread @ (channel_id, topic, ids)) = &next else {
                break;
            };
            let channel_id = *channel_id;
            let messages = match waiting_out_limits(|| client.messages_by_id(ids)).await {
                Ok(messages) => messages,
                Err(e) => {
                    tracing::warn!("cannot look at a new thread: {e}");
                    vec![]
                }
            };
            let key = (channel_id, TopicKey::new(&**topic));
            let is_wanted = {
                let live = &mut *live.lock();
                // else someone chose something meanwhile, maybe on another device
                let is_open = live.started.contains(thread);
                live.started.retain(|other| other != thread);
                let store = live.store.as_ref().filter(|_| is_open);
                store.is_some_and(|store| {
                    messages.iter().any(|m| m.sender_id == store.user_id)
                        && !store.channels.topic_policies.contains_key(&key)
                })
            };
            let follow = VisibilityPolicy::Followed;
            if is_wanted
                && let Err(e) = client.set_topic_visibility(channel_id, topic, follow).await
            {
                tracing::warn!("cannot follow a thread: {e}");
            }
        }
    }
}

impl Core {
    /// The channel of the result ends when the account is disconnected or connected again.
    pub fn threads(&self, account_id: i64, scope: ThreadScope) -> Result<ThreadList> {
        let connections = self.connections.lock();
        let connection = connections.get(&account_id).ok_or(Error::NotConnected)?;
        let (client, live) = (connection.client.clone(), connection.live.clone());
        Ok(ThreadList::open(&self.rt, client, live, scope))
    }

    /// `None` for what is not a thread, or not yet.
    pub fn thread_state(
        &self,
        account_id: i64,
        target: &TimelineTarget,
    ) -> Result<Option<ThreadState>> {
        let TimelineTarget::Topic { channel_id, topic } = target else {
            return Ok(None);
        };
        if topic.is_empty() {
            return Ok(None);
        }
        self.read_live(account_id, |live| {
            let store = live.store.as_ref()?;
            let channel = store.channels.by_id.get(channel_id)?;
            let (name, is_resolved) = split_name(topic);
            let now = outbox::now();
            Some(ThreadState {
                name: name.to_owned(),
                is_resolved,
                level: level(store, *channel_id, &TopicKey::new(&**topic)),
                can_rename: store.can_create_topic(channel)
                    && store.can_move_to_topic(channel, now, now),
                can_resolve: store.can_resolve(channel),
            })
        })
    }

    pub async fn set_thread_level(
        &self,
        account_id: i64,
        channel_id: u64,
        topic: String,
        level: ThreadLevel,
    ) -> Result<()> {
        let client = self.client(account_id)?;
        let policy = match level {
            ThreadLevel::Default => VisibilityPolicy::None,
            ThreadLevel::Followed => VisibilityPolicy::Followed,
            ThreadLevel::Muted => VisibilityPolicy::Muted,
        };
        self.run(async move {
            Ok(client
                .set_topic_visibility(channel_id, &topic, policy)
                .await?)
        })
        .await
    }

    /// The server writes a notice about it into the thread.
    pub async fn resolve_thread(
        &self,
        account_id: i64,
        channel_id: u64,
        topic: String,
        is_resolved: bool,
    ) -> Result<()> {
        let (name, _) = split_name(&topic);
        let new = match is_resolved {
            true => format!("{RESOLVED}{name}"),
            false => name.to_owned(),
        };
        self.rename_topic(account_id, channel_id, topic, new).await
    }

    /// A resolved thread stays resolved. An empty name changes nothing; that of another thread
    /// is refused.
    pub async fn rename_thread(
        &self,
        account_id: i64,
        channel_id: u64,
        topic: String,
        name: String,
    ) -> Result<()> {
        let client = self.client(account_id)?;
        let topics = self.run(async move { Ok(client.topics(channel_id).await?) });
        let topics = topics.await?.into_iter();
        let topics: Vec<_> = topics.map(|topic| TopicKey::new(topic.name)).collect();
        let new = self.read_live(account_id, |live| {
            let realm = &live.store.as_ref().ok_or(Error::NotConnected)?.realm;
            let max_length = realm.limits.max_topic_length;
            let empty_topic = &realm.settings.realm_empty_topic_display_name;
            new_name(&topic, &name, &topics, max_length, empty_topic)
        })??;
        match new {
            Some(new) => self.rename_topic(account_id, channel_id, topic, new).await,
            None => Ok(()),
        }
    }

    async fn rename_topic(
        &self,
        account_id: i64,
        channel_id: u64,
        topic: String,
        new: String,
    ) -> Result<()> {
        if new == topic {
            return Ok(());
        }
        let client = self.client(account_id)?;
        self.run(async move {
            // any message will do; how old the others may be is up to the server
            let narrow = Narrow::default().channel(channel_id).topic(&topic);
            let range = Range {
                anchor: Anchor::Newest,
                include_anchor: true,
                num_before: 1,
                num_after: 0,
            };
            let page = client.messages(&narrow, &range).await?;
            let message = page.messages.last().ok_or(Error::EmptyThread)?;
            let to = MoveMessage {
                topic: Some(&new),
                stream_id: None,
                propagate_mode: PropagateMode::ChangeAll,
                notify_old_thread: false,
                notify_new_thread: false,
            };
            Ok(client.move_message(message.id, to).await?)
        })
        .await
    }
}

#[cfg(test)]
mod tests;
