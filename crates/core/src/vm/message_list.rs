//! Lists of messages from many conversations that stay up to date, the newest message first.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use tokio::{runtime::Runtime, sync::Notify};
use url::Url;
use zooslick_api::{Anchor, Client, EventData, Message, MessagePage, Narrow, Range};

use super::{
    ListDiff, ReactionRow, SearchHit, ThreadLevel,
    diff::Listener,
    search::hit_with,
    threads::level,
    timeline::{fetch, reactions, waiting_out_limits},
    topic_move,
};
use crate::{
    AbortOnDrop, Core, Error, Result,
    content::{Block, parse},
    store::{Conversation, Store, TopicKey, has_mention, is_mention},
    sync::Live,
};

const PAGE: usize = 30;
/// Messages per request when only their ids are known.
const IDS: usize = 100;
/// Requests for one page: many messages can have only reactions of our own.
const TRIES: u32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum MessageScope {
    /// Every unmuted message across subscribed channels and direct messages (`in:home`).
    All,
    /// Those that mention us, by name or with everyone else.
    Mentions,
    /// Our own that others reacted to.
    Reactions,
    /// What others wrote in threads that we follow.
    Followed,
    /// [`Self::Mentions`], [`Self::Followed`] and [`Self::Reactions`] together.
    Activity,
    /// Those of [`Self::Activity`] that we did not read.
    UnreadActivity,
    /// Those that we saved for later. Zulip calls them starred.
    Saved,
    /// Those that we wrote.
    Sent,
    /// Messages sent by one specific person.
    Sender(u64),
}

/// Why a message is in [`MessageScope::Activity`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ActivityKind {
    Mention,
    /// In a thread that we follow.
    Thread,
    Reaction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MessageListRow {
    Message(Box<ListedMessage>),
    Loading,
    /// Call [`MessageList::load_more`] when the person asks.
    LoadMore {
        failed: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedMessage {
    pub message: SearchHit,
    pub is_unread: bool,
    pub reactions: Vec<ReactionRow>,
    /// `None` in lists that have only one kind.
    pub kind: Option<ActivityKind>,
}

impl MessageListRow {
    fn key(&self) -> Option<u64> {
        match self {
            Self::Message(row) => Some(row.message.message_id),
            Self::Loading | Self::LoadMore { .. } => None,
        }
    }
}

struct Known {
    message: Message,
    content: Arc<Vec<Block>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// The first page, in place of everything there is.
    All,
    More,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Job {
    /// Messages before this one, or the newest.
    Page(Part, Option<u64>),
    Ids(Vec<u64>),
}

#[derive(Default)]
struct Answer {
    messages: Vec<Message>,
    /// Where the next page starts, if there is one.
    next: Option<u64>,
}

pub(crate) struct MessageListState {
    scope: MessageScope,
    self_id: u64,
    realm: Url,
    known: BTreeMap<u64, Known>,
    next: Option<u64>,
    /// How many to show of a list whose ids are all known.
    limit: usize,
    wanted: Option<Part>,
    /// Events say that these changed, or may belong here now.
    stale: BTreeSet<u64>,
    /// No need to ask for these again.
    others: HashSet<u64>,
    is_running: bool,
    failed: bool,
    /// Came while a request ran, which may not know them.
    fresh: BTreeSet<u64>,
    deleted: HashSet<u64>,
    wake: Arc<Notify>,
    listener: Listener<MessageListRow>,
}

impl MessageScope {
    fn has_mentions(self) -> bool {
        matches!(self, Self::Mentions | Self::Activity)
    }

    fn has_reactions(self) -> bool {
        matches!(self, Self::Reactions | Self::Activity)
    }

    fn has_followed(self) -> bool {
        matches!(self, Self::Followed | Self::Activity)
    }

    /// The store knows the ids of all of them.
    fn is_listed(self) -> bool {
        matches!(self, Self::Saved | Self::UnreadActivity)
    }

    /// The newest first; empty unless [`Self::is_listed`].
    fn listed(self, store: &Store) -> Vec<u64> {
        match self {
            Self::Saved => store.starred.iter().rev().copied().collect(),
            Self::UnreadActivity => {
                let places = store.unreads.places().map(|(place, _)| place);
                let followed = places.filter(|place| is_followed(store, place));
                let followed = followed.flat_map(|place| store.unreads.messages(place));
                let ids: BTreeSet<_> = followed.chain(store.unreads.mentioning()).collect();
                ids.into_iter().rev().collect()
            }
            _ => vec![],
        }
    }
}

fn is_followed(store: &Store, place: &Conversation) -> bool {
    match place {
        Conversation::Topic(id, topic) => level(store, *id, topic) == ThreadLevel::Followed,
        _ => false,
    }
}

fn is_in_followed(store: &Store, self_id: u64, message: &Message) -> bool {
    Conversation::of(message, self_id).is_ok_and(|place| is_followed(store, &place))
}

fn kind(self_id: u64, message: &Message, is_followed: bool) -> Option<ActivityKind> {
    let is_ours = message.sender_id == self_id;
    if has_mention(&message.flags) {
        Some(ActivityKind::Mention)
    } else if is_ours && message.reactions.iter().any(|r| r.user_id != self_id) {
        Some(ActivityKind::Reaction)
    } else if !is_ours && is_followed {
        Some(ActivityKind::Thread)
    } else {
        None
    }
}

fn belongs(scope: MessageScope, self_id: u64, message: &Message, is_followed: bool) -> bool {
    match scope {
        MessageScope::All => true,
        MessageScope::Mentions => has_mention(&message.flags),
        MessageScope::Reactions => {
            let by_others = message.reactions.iter().any(|r| r.user_id != self_id);
            message.sender_id == self_id && by_others
        }
        MessageScope::Followed => message.sender_id != self_id && is_followed,
        MessageScope::Activity => kind(self_id, message, is_followed).is_some(),
        // the store knows
        MessageScope::Saved | MessageScope::UnreadActivity => true,
        MessageScope::Sent => message.sender_id == self_id,
        MessageScope::Sender(user_id) => message.sender_id == user_id,
    }
}

/// What can change without an event for the message itself.
fn is_visible(scope: MessageScope, self_id: u64, store: &Store, message: &Message) -> bool {
    match scope {
        MessageScope::All => {
            Conversation::of(message, self_id).is_ok_and(|place| !store.is_muted(&place))
        }
        MessageScope::Followed | MessageScope::Activity => belongs(
            scope,
            self_id,
            message,
            is_in_followed(store, self_id, message),
        ),
        _ => true,
    }
}

impl MessageListState {
    fn new(
        scope: MessageScope,
        self_id: u64,
        realm: Url,
    ) -> (Self, async_channel::Receiver<Vec<ListDiff<MessageListRow>>>) {
        let (listener, updates) = Listener::new();
        let state = Self {
            scope,
            self_id,
            realm,
            known: BTreeMap::new(),
            next: None,
            limit: PAGE,
            wanted: Some(Part::All),
            stale: BTreeSet::new(),
            others: HashSet::new(),
            is_running: false,
            failed: false,
            fresh: BTreeSet::new(),
            deleted: HashSet::new(),
            wake: Arc::default(),
            listener,
        };
        (state, updates)
    }

    pub fn reload(&mut self) {
        self.failed = false;
        self.others.clear();
        self.wanted = Some(Part::All);
    }

    /// Tries again what failed.
    pub fn retry(&mut self) {
        self.failed = false;
    }

    fn more(&mut self, store: &Store) {
        if self.failed {
            self.retry();
        } else if self.scope.is_listed() {
            if self.scope.listed(store).len() > self.limit {
                self.limit += PAGE;
            }
        } else if self.next.is_some() && !self.is_running {
            self.wanted.get_or_insert(Part::More);
        }
    }

    /// Of those to show, the ones that we do not have.
    fn missing(&self, store: &Store) -> impl Iterator<Item = u64> {
        let listed = self.scope.listed(store).into_iter();
        listed
            .take(self.limit)
            .filter(|id| !self.known.contains_key(id) && !self.others.contains(id))
    }

    fn next_job(&self, store: &Store) -> Option<Job> {
        if self.is_running || self.failed {
            return None;
        }
        match self.wanted {
            Some(Part::More) => return Some(Job::Page(Part::More, self.next)),
            Some(Part::All) if !self.scope.is_listed() => {
                return Some(Job::Page(Part::All, None));
            }
            _ => {}
        }
        let again = self.wanted.is_some().then(|| self.known.keys().copied());
        let stale = self
            .stale
            .iter()
            .copied()
            .chain(again.into_iter().flatten());
        let ids: BTreeSet<_> = stale.chain(self.missing(store)).collect();
        // the newest are on top
        let ids: Vec<_> = ids.into_iter().rev().take(IDS).collect();
        (!ids.is_empty()).then_some(Job::Ids(ids))
    }

    fn start(&mut self, store: &Store) -> Option<Job> {
        let job = self.next_job(store);
        match &job {
            Some(Job::Page(..)) => self.wanted = None,
            Some(Job::Ids(ids)) => {
                if self.wanted.take().is_some() {
                    // more than one request holds, in turn
                    self.stale.extend(self.known.keys());
                }
                self.stale.retain(|id| !ids.contains(id));
            }
            None => {
                // nothing is listed
                self.wanted = self.wanted.filter(|_| self.is_running || self.failed);
                return None;
            }
        }
        self.is_running = true;
        self.fresh.clear();
        job
    }

    fn finish(&mut self, job: Job, answer: Option<Answer>, store: &Store) {
        self.is_running = false;
        let Some(answer) = answer else {
            // unless a new snapshot wants everything anyway
            if self.wanted.is_none() {
                self.failed = true;
                match job {
                    Job::Page(part, _) => self.wanted = Some(part),
                    Job::Ids(ids) => self.stale.extend(ids),
                }
            }
            return;
        };
        match job {
            Job::Page(part, _) => {
                if part == Part::All {
                    self.known.retain(|id, _| self.fresh.contains(id));
                }
                self.next = answer.next;
            }
            Job::Ids(ids) => {
                for id in ids {
                    self.known.remove(&id);
                    let found = answer.messages.iter().find(|m| m.id == id);
                    // others can still react to ours
                    if found.is_none_or(|m| m.sender_id != self.self_id) {
                        self.others.insert(id);
                    }
                }
            }
        }
        for message in answer.messages {
            self.add(message, store);
        }
    }

    fn add(&mut self, message: Message, store: &Store) {
        let is_followed =
            self.scope.has_followed() && is_in_followed(store, self.self_id, &message);
        if self.deleted.contains(&message.id)
            || !belongs(self.scope, self.self_id, &message, is_followed)
        {
            return;
        }
        let content = Arc::new(parse(&message.content, &self.realm));
        self.others.remove(&message.id);
        self.known.insert(message.id, Known { message, content });
    }

    /// `store` has the event already.
    pub fn apply(&mut self, event: &EventData, store: &Store) {
        match event {
            EventData::Message { message, flags, .. } => {
                let mut message = (*message).clone();
                message.flags.clone_from(flags);
                // a list by ids asks for what it misses
                if !self.scope.is_listed() && is_visible(self.scope, self.self_id, store, &message)
                {
                    self.fresh.insert(message.id);
                    self.add(message, store);
                }
            }
            EventData::UpdateMessage {
                message_id,
                message_ids,
                flags,
                ..
            } => {
                let is_new = self.scope.has_mentions() && has_mention(flags);
                let changed = message_ids.iter().chain([message_id]);
                let known = changed.filter(|id| self.known.contains_key(id));
                self.stale.extend(known);
                self.stale.extend(is_new.then_some(message_id));
                if self.scope.has_followed() && topic_move(event).is_some() {
                    self.reload();
                }
            }
            EventData::UserTopic { user_topic } => {
                let topic = TopicKey::new(&*user_topic.topic_name);
                let place = Conversation::Topic(user_topic.stream_id, topic);
                if self.scope.has_followed() && is_followed(store, &place) {
                    self.reload();
                }
            }
            EventData::DeleteMessage { message_ids, .. } => {
                self.known.retain(|id, _| !message_ids.contains(id));
                self.stale.retain(|id| !message_ids.contains(id));
                self.deleted.extend(message_ids);
            }
            EventData::FlagsAdded { flag, messages, .. }
            | EventData::FlagsRemoved { flag, messages, .. } => {
                if self.scope.has_mentions() && is_mention(flag) {
                    self.stale.extend(messages);
                }
                if self.scope == MessageScope::Saved && flag == "starred" {
                    self.others.retain(|id| !messages.contains(id));
                    let starred = |id: &u64| store.starred.contains(id);
                    self.known.retain(|id, _| starred(id));
                    self.stale.retain(starred);
                }
            }
            // the event does not say whose message it is
            EventData::ReactionAdded { message_id, .. }
            | EventData::ReactionRemoved { message_id, .. } => {
                let is_ours = self.scope.has_reactions() && !self.others.contains(message_id);
                if is_ours || self.known.contains_key(message_id) {
                    self.stale.insert(*message_id);
                }
            }
            _ => {}
        }
    }

    fn rows(&self, store: &Store) -> Vec<MessageListRow> {
        let listed = self.scope.listed(store);
        let shown: HashSet<_> = listed.iter().copied().collect();
        let known = self.known.iter().rev();
        let known = known.filter(|(id, known)| {
            (!self.scope.is_listed() || shown.contains(id))
                && is_visible(self.scope, self.self_id, store, &known.message)
        });
        let rows = known.filter_map(|(id, known)| {
            let Known { message, content } = known;
            let kind = match self.scope {
                MessageScope::Activity | MessageScope::UnreadActivity => {
                    let is_followed = is_in_followed(store, self.self_id, message);
                    kind(self.self_id, message, is_followed)
                }
                _ => None,
            };
            Some(MessageListRow::Message(Box::new(ListedMessage {
                message: hit_with(store, &self.realm, message, content.clone())?,
                is_unread: store.unreads.is_unread(*id) == Some(true),
                reactions: reactions(&self.realm, &message.reactions, store),
                kind,
            })))
        });
        let mut rows: Vec<_> = rows.collect();
        let is_missing = self.missing(store).next().is_some();
        let has_more = match self.scope.is_listed() {
            true => listed.len() > self.limit,
            false => self.next.is_some(),
        };
        if self.failed {
            rows.push(MessageListRow::LoadMore { failed: true });
        } else if is_missing
            || self.wanted == Some(Part::More)
            || rows.is_empty() && (self.is_running || self.next_job(store).is_some())
        {
            rows.push(MessageListRow::Loading);
        } else if has_more {
            rows.push(MessageListRow::LoadMore { failed: false });
        }
        rows
    }

    /// Sends what changed, and starts requests that are wanted.
    pub fn publish(&mut self, store: &Store) {
        if self.next_job(store).is_some() {
            self.wake.notify_one();
        }
        let rows = self.rows(store);
        self.listener.publish(&rows, MessageListRow::key);
    }
}

/// An open list. Drop it when it is no longer shown.
pub struct MessageList {
    id: u64,
    live: Arc<Live>,
    updates: async_channel::Receiver<Vec<ListDiff<MessageListRow>>>,
    _task: AbortOnDrop<()>,
}

impl Core {
    /// The channel of the result ends when the account is disconnected or connected again.
    pub fn message_list(&self, account_id: i64, scope: MessageScope) -> Result<MessageList> {
        let self_id = self.session.user_id(account_id)?;
        let connections = self.connections.lock();
        let connection = connections.get(&account_id).ok_or(Error::NotConnected)?;
        let (client, live) = (connection.client.clone(), connection.live.clone());
        Ok(MessageList::open(&self.rt, client, live, scope, self_id))
    }
}

impl MessageList {
    fn open(
        rt: &Runtime,
        client: Client,
        live: Arc<Live>,
        scope: MessageScope,
        self_id: u64,
    ) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let (mut state, updates) = MessageListState::new(scope, self_id, client.realm().clone());
        let wake = state.wake.clone();
        {
            let live = &mut *live.lock();
            if let Some(store) = &live.store {
                state.publish(store);
            }
            live.message_lists.insert(id, state);
        }
        let task = rt.spawn(load(client, live.clone(), id, wake));
        Self {
            id,
            live,
            updates,
            _task: AbortOnDrop(task),
        }
    }

    /// The first update holds the first rows. For one listener only.
    pub fn updates(&self) -> async_channel::Receiver<Vec<ListDiff<MessageListRow>>> {
        self.updates.clone()
    }

    pub fn load_more(&self) {
        let live = &mut *self.live.lock();
        if let (Some(state), Some(store)) = (live.message_lists.get_mut(&self.id), &live.store) {
            state.more(store);
            state.publish(store);
        }
    }
}

impl Drop for MessageList {
    fn drop(&mut self) {
        self.live.lock().message_lists.remove(&self.id);
    }
}

async fn load(client: Client, live: Arc<Live>, id: u64, wake: Arc<Notify>) {
    loop {
        let next = {
            let live = &mut *live.lock();
            let Some(state) = live.message_lists.get_mut(&id) else {
                return;
            };
            // events tell what changes only once there is a store
            let store = live.store.as_ref().filter(|_| !live.is_saved);
            let job = store.and_then(|store| state.start(store));
            job.map(|job| (job, state.scope, state.self_id))
        };
        let Some((job, scope, self_id)) = next else {
            wake.notified().await;
            continue;
        };
        let answer = match &job {
            Job::Page(_, before) => page(&client, scope, self_id, *before).await,
            Job::Ids(ids) => {
                let messages = waiting_out_limits(|| client.messages_by_id(ids)).await;
                messages.map(|messages| Answer {
                    messages,
                    next: None,
                })
            }
        };
        if let Err(e) = &answer {
            tracing::warn!("cannot load messages: {e}");
        }
        let live = &mut *live.lock();
        if let (Some(state), Some(store)) = (live.message_lists.get_mut(&id), &live.store) {
            state.finish(job, answer.ok(), store);
            state.publish(store);
        }
    }
}

async fn page(
    client: &Client,
    scope: MessageScope,
    self_id: u64,
    before: Option<u64>,
) -> zooslick_api::Result<Answer> {
    let narrow = Narrow::default;
    let mentions = || narrow().term("is", "mentioned");
    let followed = || narrow().term("is", "followed");
    let reactions = || narrow().term("sender", self_id).term("has", "reaction");
    // Zulip cannot look for one or the other in one request
    let narrows = match scope {
        MessageScope::All => vec![narrow().term("in", "home")],
        MessageScope::Mentions => vec![mentions()],
        MessageScope::Reactions => vec![reactions()],
        MessageScope::Followed => vec![followed()],
        MessageScope::Activity => vec![mentions(), followed(), reactions()],
        MessageScope::Saved => vec![narrow().term("is", "starred")],
        // the store knows them all
        MessageScope::UnreadActivity => vec![],
        MessageScope::Sent => vec![narrow().term("sender", self_id)],
        MessageScope::Sender(user_id) => vec![narrow().term("sender", user_id)],
    };
    let mut answer = Answer {
        messages: vec![],
        next: before,
    };
    for _ in 0..TRIES {
        let range = Range {
            anchor: answer.next.map_or(Anchor::Newest, Anchor::Id),
            include_anchor: answer.next.is_none(),
            num_before: PAGE as u32,
            num_after: 0,
        };
        let pages = match &narrows[..] {
            [a, b, c] => {
                let (a, b, c) = tokio::try_join!(
                    fetch(client, a, &range),
                    fetch(client, b, &range),
                    fetch(client, c, &range)
                )?;
                vec![a, b, c]
            }
            [one] => vec![fetch(client, one, &range).await?],
            _ => vec![],
        };
        let (messages, next) = merge(pages);
        answer.next = next;
        let messages = messages.into_iter();
        answer
            .messages
            .extend(messages.filter(|m| belongs(scope, self_id, m, true)));
        if answer.next.is_none() || answer.messages.len() >= PAGE / 2 {
            break;
        }
    }
    Ok(answer)
}

/// One page of several, and where the next one starts. Leaves out what is older than the end of
/// one that goes on: its own messages from that time are not known yet.
fn merge(pages: Vec<MessagePage>) -> (Vec<Message>, Option<u64>) {
    let unfinished = pages.iter().filter(|page| !page.found_oldest);
    let next = unfinished
        .filter_map(|page| page.messages.first().map(|m| m.id))
        .max();
    let messages = pages.into_iter().flat_map(|page| page.messages);
    let messages = messages.filter(|m| next.is_none_or(|next| m.id >= next));
    let messages: BTreeMap<_, _> = messages.map(|m| (m.id, m)).collect();
    (messages.into_values().collect(), next)
}

#[cfg(test)]
mod tests;
