//! Unreads overview (matching Zulip's inbox) and recent conversations across channels and DMs.

use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use tokio::{runtime::Runtime, sync::Notify};
use url::Url;
use zooslick_api::{Anchor, Client, EventData, Message, Narrow, Range};

use super::{
    Availability, ListDiff, StatusEmoji, TimelineTarget,
    diff::Listener,
    people::status_emoji,
    person,
    sidebar::dm_name,
    threads::split_name,
    timeline::{fetch, waiting_out_limits},
    topic_move,
};
use crate::{
    AbortOnDrop, Core, Error, Result, content,
    store::{Conversation, Count, Store},
    sync::Live,
};

/// Conversations per page of recent conversations.
const PAGE: usize = 30;
const MESSAGES: u32 = 100;
/// Messages per request when their ids are known.
const IDS: usize = 100;
/// Requests for one page when one busy conversation dominates the timeline.
const TRIES: u32 = 5;
/// Characters of the latest message shown in recent conversations.
const PREVIEW: usize = 200;

/// All unmuted unread messages grouped by conversation, matching the Zulip web app's inbox.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct UnreadOverview {
    /// Total unmuted unread messages across DMs and subscribed channels.
    pub total: u32,
    /// Unread mentions inside those conversations.
    pub mentions: u32,
    /// The server omitted older unreads beyond its limit.
    pub old_missing: bool,
    /// Unmuted direct message conversations with unreads, newest first.
    pub dms: Vec<UnreadDm>,
    /// Subscribed channels with at least one unmuted unread topic, ordered as in the sidebar.
    pub channels: Vec<UnreadChannel>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct UnreadDm {
    /// Everyone but us; empty for messages to self.
    pub user_ids: Vec<u64>,
    pub name: String,
    pub avatar_url: Option<String>,
    pub is_bot: bool,
    pub availability: Option<Availability>,
    pub status_emoji: Option<StatusEmoji>,
    pub unread: u32,
    pub mentions: u32,
    pub latest_message_id: u64,
}

impl UnreadDm {
    pub fn target(&self) -> TimelineTarget {
        TimelineTarget::Dm {
            user_ids: self.user_ids.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct UnreadChannel {
    pub channel_id: u64,
    pub name: String,
    pub color: String,
    pub is_private: bool,
    pub is_pinned: bool,
    pub is_muted: bool,
    pub unread: u32,
    pub mentions: u32,
    /// Unmuted topics with unread messages, newest first.
    pub topics: Vec<UnreadTopic>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct UnreadTopic {
    pub channel_id: u64,
    /// Raw topic name; empty for the channel's main messages.
    pub topic: String,
    /// Display name: resolved prefix removed, or the realm's empty topic display name.
    pub name: String,
    pub is_empty: bool,
    pub is_resolved: bool,
    pub unread: u32,
    pub mentions: u32,
    pub latest_message_id: u64,
}

impl UnreadTopic {
    pub fn target(&self) -> TimelineTarget {
        TimelineTarget::Topic {
            channel_id: self.channel_id,
            topic: self.topic.clone(),
        }
    }
}

/// Builds the unreads overview from the store. Counts match Zulip's `home_unread_messages`.
pub(crate) fn overview(store: &Store, realm: &Url) -> UnreadOverview {
    let mut dms = vec![];
    let mut by_channel: HashMap<u64, Vec<UnreadTopic>> = HashMap::new();

    for (place, latest_message_id) in store.unreads.places() {
        if store.is_muted(place) {
            continue;
        }
        let Count { unread, mentions } = store.unreads.count(place);
        if unread == 0 {
            continue;
        }
        match place {
            Conversation::Dm(others) => {
                let single = match others.as_slice() {
                    [] => Some(store.user_id),
                    [id] => Some(*id),
                    _ => None,
                };
                let user = single.and_then(|id| store.users.by_id.get(&id));
                dms.push(UnreadDm {
                    user_ids: others.clone(),
                    name: dm_name(store, others),
                    avatar_url: single.map(|id| person(store, realm, id, "", None).1),
                    is_bot: user.is_some_and(|u| u.is_bot),
                    availability: single.and_then(|id| store.availability(id)),
                    status_emoji: single.and_then(|id| status_emoji(store, realm, id)),
                    unread,
                    mentions,
                    latest_message_id,
                });
            }
            Conversation::Topic(channel_id, topic) => {
                if !store.channels.subscribed.contains_key(channel_id)
                    || !store.channels.by_id.contains_key(channel_id)
                {
                    continue;
                }
                let (name, is_empty, is_resolved) = topic_display(store, &topic.name);
                by_channel
                    .entry(*channel_id)
                    .or_default()
                    .push(UnreadTopic {
                        channel_id: *channel_id,
                        topic: topic.name.clone(),
                        name,
                        is_empty,
                        is_resolved,
                        unread,
                        mentions,
                        latest_message_id,
                    });
            }
            Conversation::NewThread(_) => {}
        }
    }

    dms.sort_by_key(|dm| Reverse(dm.latest_message_id));

    let folder_order: HashMap<u64, (i64, u64)> = store
        .channels
        .folders
        .values()
        .filter(|folder| !folder.is_archived)
        .map(|folder| (folder.id, (folder.order, folder.id)))
        .collect();

    let mut channels = Vec::with_capacity(by_channel.len());
    for (channel_id, mut topics) in by_channel {
        let Some(channel) = store.channels.by_id.get(&channel_id) else {
            continue;
        };
        let Some(subscribed) = store.channels.subscribed.get(&channel_id) else {
            continue;
        };
        topics.sort_by_key(|topic| Reverse(topic.latest_message_id));
        let unread = topics.iter().map(|t| t.unread).sum();
        let mentions = topics.iter().map(|t| t.mentions).sum();
        channels.push(UnreadChannel {
            channel_id,
            name: channel.name.clone(),
            color: subscribed.settings.color.clone(),
            is_private: channel.invite_only,
            is_pinned: subscribed.settings.pin_to_top,
            is_muted: subscribed.settings.is_muted,
            unread,
            mentions,
            topics,
        });
    }

    // Pinned first, then active folders in order, then other channels; alphabetical inside each.
    channels.sort_by_cached_key(|channel| {
        let folder = store
            .channels
            .by_id
            .get(&channel.channel_id)
            .and_then(|c| c.folder_id)
            .and_then(|id| folder_order.get(&id).copied());
        let bucket = if channel.is_pinned {
            (0u8, 0i64, 0u64)
        } else if let Some((order, id)) = folder {
            (1u8, order, id)
        } else {
            (2u8, 0i64, 0u64)
        };
        (bucket, channel.name.to_lowercase(), channel.channel_id)
    });

    let total =
        dms.iter().map(|d| d.unread).sum::<u32>() + channels.iter().map(|c| c.unread).sum::<u32>();
    let mentions = dms.iter().map(|d| d.mentions).sum::<u32>()
        + channels.iter().map(|c| c.mentions).sum::<u32>();

    UnreadOverview {
        total,
        mentions,
        old_missing: store.unreads.old_missing,
        dms,
        channels,
    }
}

fn topic_display(store: &Store, topic: &str) -> (String, bool, bool) {
    if topic.is_empty() {
        let fallback = store.realm.settings.realm_empty_topic_display_name.trim();
        let name = if fallback.is_empty() {
            "general chat".to_owned()
        } else {
            fallback.to_owned()
        };
        (name, true, false)
    } else {
        let (name, is_resolved) = split_name(topic);
        (name.to_owned(), false, is_resolved)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecentRow {
    Conversation(Box<RecentConversation>),
    Loading,
    LoadMore { failed: bool },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RecentKey {
    Topic(u64, String),
    Dm(Vec<u64>),
    End,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum RecentPlace {
    Topic {
        channel_id: u64,
        channel_name: String,
        channel_color: String,
        is_private: bool,
        topic: String,
        name: String,
        is_empty: bool,
        is_resolved: bool,
    },
    Dm {
        user_ids: Vec<u64>,
        name: String,
        avatar_url: Option<String>,
        is_bot: bool,
        availability: Option<Availability>,
        status_emoji: Option<StatusEmoji>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct RecentConversation {
    pub place: RecentPlace,
    pub unread: u32,
    pub mentions: u32,
    pub last_message_id: u64,
    /// In [`Core::recent_dms`], "You", or empty if the name of the place says it.
    pub sender_name: String,
    /// Of the sender.
    pub avatar_url: String,
    /// Empty if it is not known, like `timestamp` 0.
    pub text: String,
    pub timestamp: i64,
}

impl RecentConversation {
    pub fn target(&self) -> TimelineTarget {
        match &self.place {
            RecentPlace::Topic {
                channel_id, topic, ..
            } => TimelineTarget::Topic {
                channel_id: *channel_id,
                topic: topic.clone(),
            },
            RecentPlace::Dm { user_ids, .. } => TimelineTarget::Dm {
                user_ids: user_ids.clone(),
            },
        }
    }
}

impl RecentRow {
    pub fn key(&self) -> RecentKey {
        match self {
            Self::Conversation(row) => match &row.place {
                RecentPlace::Topic {
                    channel_id, topic, ..
                } => RecentKey::Topic(*channel_id, topic.to_lowercase()),
                RecentPlace::Dm { user_ids, .. } => RecentKey::Dm(user_ids.clone()),
            },
            Self::Loading | Self::LoadMore { .. } => RecentKey::End,
        }
    }
}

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

fn entry(message: &Message, self_id: u64, realm: &Url) -> Option<(Conversation, Last)> {
    let place = Conversation::of(message, self_id).ok()?;
    let last = Last {
        id: message.id,
        sender_id: message.sender_id,
        sender_name: message.sender_full_name.clone(),
        avatar_url: message.avatar_url.clone(),
        timestamp: message.timestamp,
        text: preview(&message.content, realm),
    };
    Some((place, last))
}

fn insert_latest(known: &mut HashMap<Conversation, Last>, place: Conversation, last: Last) {
    match known.get(&place) {
        Some(old) if old.id > last.id => {}
        _ => {
            // Re-insert so a topic's latest spelling is kept.
            known.remove(&place);
            known.insert(place, last);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    All,
    More,
}

struct Page {
    items: Vec<(Conversation, Last)>,
    next: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RecentScope {
    All,
    /// The store knows all of them, but not what was written last.
    Dms,
}

pub(crate) struct RecentListState {
    scope: RecentScope,
    self_id: u64,
    realm: Url,
    known: HashMap<Conversation, Last>,
    next: Option<u64>,
    wanted: Option<Part>,
    running: Option<Part>,
    failed: Option<Part>,
    during_load: Vec<(Conversation, Last)>,
    /// Last messages that the server does not have, as they were deleted.
    gone: HashSet<u64>,
    wake: Arc<Notify>,
    listener: Listener<RecentRow>,
}

impl RecentListState {
    fn new(
        scope: RecentScope,
        self_id: u64,
        realm: Url,
    ) -> (Self, async_channel::Receiver<Vec<ListDiff<RecentRow>>>) {
        let (listener, updates) = Listener::new();
        let state = Self {
            scope,
            self_id,
            realm,
            known: HashMap::new(),
            next: None,
            wanted: Some(Part::All),
            running: None,
            failed: None,
            during_load: vec![],
            gone: HashSet::new(),
            wake: Arc::default(),
            listener,
        };
        (state, updates)
    }

    pub fn reload(&mut self) {
        self.wanted = Some(Part::All);
        self.failed = None;
        self.gone.clear();
    }

    /// Direct messages, the latest first, with the ids of their last messages.
    fn dms<'a>(&self, store: &'a Store) -> Vec<(&'a Vec<u64>, u64)> {
        let dms = store.recent_dms.iter().map(|(ids, last)| (ids, *last));
        let mut dms: Vec<_> = dms.filter(|(ids, _)| !store.is_dm_muted(ids)).collect();
        dms.sort_by_key(|(_, last)| Reverse(*last));
        dms
    }

    /// Last messages of direct messages to ask for.
    fn missing(&self, store: &Store, part: Part) -> Vec<u64> {
        let dms = self.dms(store).into_iter().filter(|(ids, last)| {
            let known = self.known.get(&Conversation::Dm((*ids).clone()));
            let is_known = part == Part::More && known.is_some_and(|known| known.id >= *last);
            !is_known && !self.gone.contains(last)
        });
        dms.map(|(_, last)| last).take(IDS).collect()
    }

    fn finish_dms(&mut self, asked: &[u64], messages: Option<Vec<Message>>, store: &Store) {
        let page = messages.map(|messages| {
            let found: HashSet<_> = messages.iter().map(|m| m.id).collect();
            let gone = asked.iter().filter(|id| !found.contains(id));
            self.gone.extend(gone);
            let messages = messages.iter();
            let items = messages.filter_map(|m| entry(m, self.self_id, &self.realm));
            Page {
                items: items.collect(),
                next: None,
            }
        });
        self.finish(page);
        // any id will do
        self.next = self.missing(store, Part::More).first().copied();
    }

    pub fn retry(&mut self) {
        if let Some(part) = self.failed.take() {
            self.wanted.get_or_insert(part);
        }
    }

    fn more(&mut self) {
        if self.failed.is_some() {
            self.retry();
        } else if self.next.is_some() && self.running.is_none() {
            self.wanted.get_or_insert(Part::More);
        }
    }

    fn next_load(&mut self) -> Option<(Part, Option<u64>)> {
        if self.running.is_some() {
            return None;
        }
        let part = self.wanted.take()?;
        self.running = Some(part);
        self.during_load.clear();
        let before = match part {
            Part::All => None,
            Part::More => self.next,
        };
        Some((part, before))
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
        let fresh = self.during_load.drain(..);
        for (place, last) in page.items.into_iter().chain(fresh) {
            insert_latest(&mut self.known, place, last);
        }
        self.next = page.next;
    }

    pub fn apply(&mut self, event: &EventData, store: &Store) {
        match event {
            EventData::Message { message, .. } => {
                let Some((place, last)) = entry(message, self.self_id, &self.realm) else {
                    return;
                };
                if self.scope == RecentScope::Dms && !matches!(place, Conversation::Dm(_)) {
                    return;
                }
                if !store.is_muted(&place) {
                    if self.running.is_some() {
                        self.during_load.push((place.clone(), last.clone()));
                    }
                    insert_latest(&mut self.known, place, last);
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
                    if moved.whole
                        && let Some(last) = self.known.remove(&moved.from)
                    {
                        insert_latest(&mut self.known, moved.to.place(self.self_id), last);
                    }
                    self.reload();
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

    fn rows(&self, store: &Store) -> Vec<RecentRow> {
        let items: Vec<(Conversation, u64, Option<&Last>)> = match self.scope {
            RecentScope::All => {
                let known = self.known.iter();
                let known = known.filter(|(place, _)| !store.is_muted(place));
                let mut items: Vec<_> = known.collect();
                items.sort_by_key(|(_, last)| Reverse(last.id));
                let items = items.into_iter();
                items
                    .map(|(place, last)| (place.clone(), last.id, Some(last)))
                    .collect()
            }
            RecentScope::Dms => {
                let dms = self.dms(store).into_iter().map(|(ids, last)| {
                    let place = Conversation::Dm(ids.clone());
                    let known = self.known.get(&place);
                    (place, last, known)
                });
                dms.collect()
            }
        };

        let mut rows: Vec<_> = items
            .into_iter()
            .filter_map(|(place, last_message_id, last)| {
                let place = &place;
                let place_row = match place {
                    Conversation::Topic(channel_id, topic) => {
                        let channel = store.channels.by_id.get(channel_id)?;
                        let subscribed = store.channels.subscribed.get(channel_id)?;
                        let (name, is_empty, is_resolved) = topic_display(store, &topic.name);
                        RecentPlace::Topic {
                            channel_id: *channel_id,
                            channel_name: channel.name.clone(),
                            channel_color: subscribed.settings.color.clone(),
                            is_private: channel.invite_only,
                            topic: topic.name.clone(),
                            name,
                            is_empty,
                            is_resolved,
                        }
                    }
                    Conversation::Dm(others) => {
                        let single = match others.as_slice() {
                            [] => Some(store.user_id),
                            [id] => Some(*id),
                            _ => None,
                        };
                        let user = single.and_then(|id| store.users.by_id.get(&id));
                        RecentPlace::Dm {
                            user_ids: others.clone(),
                            name: dm_name(store, others),
                            avatar_url: single.map(|id| person(store, &self.realm, id, "", None).1),
                            is_bot: user.is_some_and(|u| u.is_bot),
                            availability: single.and_then(|id| store.availability(id)),
                            status_emoji: single
                                .and_then(|id| status_emoji(store, &self.realm, id)),
                        }
                    }
                    Conversation::NewThread(_) => return None,
                };
                let Count { unread, mentions } = store.unreads.count(place);
                let Some(last) = last else {
                    return Some(RecentRow::Conversation(Box::new(RecentConversation {
                        place: place_row,
                        unread,
                        mentions,
                        last_message_id,
                        sender_name: String::new(),
                        avatar_url: String::new(),
                        text: String::new(),
                        timestamp: 0,
                    })));
                };
                let (mut sender_name, avatar_url) = person(
                    store,
                    &self.realm,
                    last.sender_id,
                    &last.sender_name,
                    last.avatar_url.as_deref(),
                );
                if self.scope == RecentScope::Dms {
                    if last.sender_id == store.user_id {
                        sender_name = "You".into();
                    } else if matches!(place, Conversation::Dm(others) if others.len() < 2) {
                        // the row has their name already
                        sender_name.clear();
                    }
                }
                let is_hidden = store.users.muted.contains(&last.sender_id);
                Some(RecentRow::Conversation(Box::new(RecentConversation {
                    place: place_row,
                    unread,
                    mentions,
                    last_message_id,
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
                })))
            })
            .collect();

        let part = self.running.or(self.wanted);
        if self.failed.is_some() {
            rows.push(RecentRow::LoadMore { failed: true });
        } else if part == Some(Part::More) || part.is_some() && rows.is_empty() {
            rows.push(RecentRow::Loading);
        } else if self.next.is_some() {
            rows.push(RecentRow::LoadMore { failed: false });
        }
        rows
    }

    pub fn publish(&mut self, store: &Store) {
        if self.wanted.is_some() {
            self.wake.notify_one();
        }
        let rows = self.rows(store);
        self.listener.publish(&rows, RecentRow::key);
    }
}

/// An open list of recent conversations. Drop it when no longer shown.
pub struct RecentList {
    id: u64,
    live: Arc<Live>,
    updates: async_channel::Receiver<Vec<ListDiff<RecentRow>>>,
    _task: AbortOnDrop<()>,
}

impl RecentList {
    fn open(
        rt: &Runtime,
        client: Client,
        live: Arc<Live>,
        scope: RecentScope,
        self_id: u64,
    ) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let (mut state, updates) = RecentListState::new(scope, self_id, client.realm().clone());
        let wake = state.wake.clone();
        {
            let live = &mut *live.lock();
            if let Some(store) = &live.store {
                state.publish(store);
            }
            live.recent_lists.insert(id, state);
        }
        let task = rt.spawn(load(client, live.clone(), id, self_id, wake));
        Self {
            id,
            live,
            updates,
            _task: AbortOnDrop(task),
        }
    }

    pub fn updates(&self) -> async_channel::Receiver<Vec<ListDiff<RecentRow>>> {
        self.updates.clone()
    }

    pub fn load_more(&self) {
        let live = &mut *self.live.lock();
        if let (Some(state), Some(store)) = (live.recent_lists.get_mut(&self.id), &live.store) {
            state.more();
            state.publish(store);
        }
    }
}

impl Drop for RecentList {
    fn drop(&mut self) {
        self.live.lock().recent_lists.remove(&self.id);
    }
}

async fn load(client: Client, live: Arc<Live>, id: u64, self_id: u64, wake: Arc<Notify>) {
    loop {
        let next = {
            let live = &mut *live.lock();
            let Some(state) = live.recent_lists.get_mut(&id) else {
                return;
            };
            let store = live.store.as_ref().filter(|_| !live.is_saved);
            store.and_then(|store| {
                let (part, before) = state.next_load()?;
                let is_dms = state.scope == RecentScope::Dms;
                Some((before, is_dms.then(|| state.missing(store, part))))
            })
        };
        let Some((before, dms)) = next else {
            wake.notified().await;
            continue;
        };
        if let Some(ids) = dms {
            let messages = match &ids[..] {
                [] => Ok(vec![]),
                ids => waiting_out_limits(|| client.messages_by_id(ids)).await,
            };
            if let Err(e) = &messages {
                tracing::warn!("cannot load the last direct messages: {e}");
            }
            let live = &mut *live.lock();
            if let (Some(state), Some(store)) = (live.recent_lists.get_mut(&id), &live.store) {
                state.finish_dms(&ids, messages.ok(), store);
                state.publish(store);
            }
            continue;
        }
        let page = fetch_recent(&client, self_id, before).await;
        if let Err(e) = &page {
            tracing::warn!("cannot load recent conversations: {e}");
        }
        let live = &mut *live.lock();
        if let (Some(state), Some(store)) = (live.recent_lists.get_mut(&id), &live.store) {
            state.finish(page.ok());
            state.publish(store);
        }
    }
}

async fn fetch_recent(
    client: &Client,
    self_id: u64,
    before: Option<u64>,
) -> zooslick_api::Result<Page> {
    let narrow = Narrow::default().term("in", "home");
    let mut range = Range {
        anchor: before.map_or(Anchor::Newest, Anchor::Id),
        include_anchor: before.is_none(),
        num_before: MESSAGES,
        num_after: 0,
    };
    let mut known = HashMap::new();
    let mut next = None;
    for _ in 0..TRIES {
        let page = fetch(client, &narrow, &range).await?;
        let oldest = page.messages.first().map(|message| message.id);
        for (place, last) in page
            .messages
            .iter()
            .filter_map(|message| entry(message, self_id, client.realm()))
        {
            insert_latest(&mut known, place, last);
        }
        next = oldest.filter(|_| !page.found_oldest);
        let Some(oldest) = next else {
            break;
        };
        if known.len() >= PAGE {
            break;
        }
        range.anchor = Anchor::Id(oldest);
        range.include_anchor = false;
    }
    Ok(Page {
        items: known.into_iter().collect(),
        next,
    })
}

impl Core {
    /// All unmuted unread messages grouped by conversation, matching the Zulip web app's inbox.
    pub fn unreads(&self, account_id: i64) -> Result<UnreadOverview> {
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            Ok(overview(store, live.realm()))
        })?
    }

    /// Live list of recent conversations (channel topics and DMs), newest first.
    pub fn recent_conversations(&self, account_id: i64) -> Result<RecentList> {
        self.recent(account_id, RecentScope::All)
    }

    /// Live list of all direct messages, the latest first. What was written last comes a moment
    /// later.
    pub fn recent_dms(&self, account_id: i64) -> Result<RecentList> {
        self.recent(account_id, RecentScope::Dms)
    }

    fn recent(&self, account_id: i64, scope: RecentScope) -> Result<RecentList> {
        let self_id = self.session.user_id(account_id)?;
        let connections = self.connections.lock();
        let connection = connections.get(&account_id).ok_or(Error::NotConnected)?;
        let (client, live) = (connection.client.clone(), connection.live.clone());
        Ok(RecentList::open(&self.rt, client, live, scope, self_id))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use zooslick_api::Event;

    use super::*;
    use crate::store::tests::snapshot;

    const ME: u64 = 8;
    const BOB: u64 = 9;
    const CAROL: u64 = 10;
    const SANDBOX: u64 = 2;
    const GENERAL: u64 = 3;

    fn realm() -> Url {
        "https://zulip.example/".parse().unwrap()
    }

    fn apply(store: &mut Store, mut json: Value) {
        json["id"] = 0.into();
        let event = Event::from_json(json).unwrap().data;
        store.apply(event).unwrap();
    }

    fn msg(id: u64, channel: Option<(u64, &str)>, dm: Option<&[u64]>, flags: &[&str]) -> Value {
        let mut message = json!({
            "id": id,
            "type": if channel.is_some() { "stream" } else { "private" },
            "sender_id": BOB,
            "timestamp": id as i64,
            "sender_full_name": "Bob",
            "avatar_url": null,
            "content": format!("<p>message {id}</p>"),
            "subject": "",
            "reactions": [],
            "submessages": [],
            "display_recipient": "x",
        });
        if let Some((channel_id, topic)) = channel {
            message["stream_id"] = channel_id.into();
            message["subject"] = topic.into();
        }
        if let Some(others) = dm {
            let all: Vec<_> = others
                .iter()
                .chain([&ME])
                .map(|id| json!({"id": id, "full_name": "x"}))
                .collect();
            message["display_recipient"] = all.into();
        }
        json!({"type": "message", "flags": flags, "message": message})
    }

    #[test]
    fn overview_matches_store_counts_and_respects_muting_and_order() {
        let mut s = snapshot();
        s.unread_msgs = Default::default();
        let mut store = Store::new(s);
        // Pin sandbox so it orders ahead of general.
        apply(
            &mut store,
            json!({"type": "subscription", "op": "update", "stream_id": SANDBOX,
                "property": "pin_to_top", "value": true}),
        );
        // Mute a topic in general and mute Carol.
        apply(
            &mut store,
            json!({"type": "user_topic", "stream_id": GENERAL, "topic_name": "quiet",
                "visibility_policy": 1, "last_updated": 0}),
        );
        apply(
            &mut store,
            json!({"type": "muted_users", "muted_users": [{"id": CAROL, "timestamp": 0}]}),
        );
        for event in [
            msg(10, Some((GENERAL, "")), None, &[]),
            msg(11, Some((GENERAL, "✔ done")), None, &["mentioned"]),
            msg(12, Some((GENERAL, "quiet")), None, &["mentioned"]),
            msg(13, Some((SANDBOX, "deploy")), None, &[]),
            msg(14, None, Some(&[BOB]), &[]),
            msg(15, None, Some(&[CAROL]), &["mentioned"]),
            msg(16, None, Some(&[BOB, CAROL]), &[]),
        ] {
            apply(&mut store, event);
        }

        let got = overview(&store, &realm());
        // Must match Store::counts().all.unread (which mirrors Zulip's home_unread_messages).
        assert_eq!(got.total, store.counts().all.unread);
        assert_eq!(got.total, 5);
        // Muted mentions are excluded from inbox rows.
        assert_eq!(got.mentions, 1);

        // DMs newest first, Carol muted so excluded; group DM with Bob+Carol stays.
        let dm_names: Vec<_> = got
            .dms
            .iter()
            .map(|d| (d.name.as_str(), d.unread))
            .collect();
        assert_eq!(dm_names, [("Bob, Carol", 1), ("Bob", 1)]);

        // Pinned sandbox first, then general.
        let ch_names: Vec<_> = got
            .channels
            .iter()
            .map(|c| (c.name.as_str(), c.unread))
            .collect();
        assert_eq!(ch_names, [("sandbox", 1), ("general", 2)]);

        // In general: newest topic first; resolved prefix stripped; empty topic uses display name.
        let topics: Vec<_> = got.channels[1]
            .topics
            .iter()
            .map(|t| (t.name.as_str(), t.is_empty, t.is_resolved, t.unread))
            .collect();
        assert_eq!(
            topics,
            [("done", false, true, 1), ("general chat", true, false, 1)]
        );

        // Mute general; follow "done" -> only "done" remains visible in inbox!
        apply(
            &mut store,
            json!({"type": "subscription", "op": "update", "stream_id": GENERAL,
                "property": "is_muted", "value": true}),
        );
        apply(
            &mut store,
            json!({"type": "user_topic", "stream_id": GENERAL, "topic_name": "✔ done",
                "visibility_policy": 3, "last_updated": 1}),
        );
        let got = overview(&store, &realm());
        assert_eq!(got.total, store.counts().all.unread);
        assert_eq!(got.total, 4);
        assert_eq!(got.channels[1].topics.len(), 1);
        assert_eq!(got.channels[1].topics[0].name, "done");

        // Unsubscribing from general excludes even a followed topic from inbox.
        apply(
            &mut store,
            json!({"type": "subscription", "op": "remove",
                "subscriptions": [{"stream_id": GENERAL, "name": "general"}]}),
        );
        let got = overview(&store, &realm());
        assert_eq!(got.total, store.counts().all.unread);
        assert_eq!(got.total, 3);
        assert_eq!(got.channels.len(), 1);
    }

    #[test]
    fn recent_conversations_deduplicates_orders_and_updates_live() {
        let mut s = snapshot();
        s.unread_msgs = Default::default();
        let mut store = Store::new(s);
        let (mut state, updates) = RecentListState::new(RecentScope::All, ME, realm());
        let (part, before) = state.next_load().unwrap();
        assert_eq!((part, before), (Part::All, None));

        let parse_msg =
            |v: Value| -> Message { serde_json::from_value(v["message"].clone()).unwrap() };
        let m1 = parse_msg(msg(1, Some((GENERAL, "")), None, &[]));
        let m2 = parse_msg(msg(2, Some((GENERAL, "alpha")), None, &[]));
        let m3 = parse_msg(msg(3, Some((GENERAL, "ALPHA")), None, &[]));
        let m4 = parse_msg(msg(4, None, Some(&[BOB]), &[]));
        let mut items = HashMap::new();
        for m in [&m1, &m2, &m3, &m4] {
            let (place, last) = entry(m, ME, &realm()).unwrap();
            insert_latest(&mut items, place, last);
        }
        state.finish(Some(Page {
            items: items.into_iter().collect(),
            next: None,
        }));
        state.publish(&store);
        let mut list = vec![];
        while let Ok(diffs) = updates.try_recv() {
            super::super::apply(&mut list, diffs);
        }
        let labels = |rows: &[RecentRow]| -> Vec<String> {
            rows.iter()
                .filter_map(|row| match row {
                    RecentRow::Conversation(c) => Some(match &c.place {
                        RecentPlace::Topic {
                            channel_name, name, ..
                        } => format!("#{channel_name}/{name} ({})", c.last_message_id),
                        RecentPlace::Dm { name, .. } => format!("@{name} ({})", c.last_message_id),
                    }),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(
            labels(&list),
            [
                "@Bob (4)",
                "#general/ALPHA (3)",
                "#general/general chat (1)",
            ]
        );

        // Live new message moves general main chat to the top.
        let ev = msg(9, Some((GENERAL, "")), None, &[]);
        let mut ev_full = ev.clone();
        ev_full["id"] = 1.into();
        let data = Event::from_json(ev_full).unwrap().data;
        store.apply(data.clone()).unwrap();
        state.apply(&data, &store);
        state.publish(&store);
        while let Ok(diffs) = updates.try_recv() {
            super::super::apply(&mut list, diffs);
        }
        assert_eq!(
            labels(&list),
            [
                "#general/general chat (9)",
                "@Bob (4)",
                "#general/ALPHA (3)",
            ]
        );
    }

    #[test]
    fn dms_show_at_once_and_get_their_last_messages() {
        let mut s = snapshot();
        s.unread_msgs = Default::default();
        let mut store = Store::new(s);
        store.recent_dms.clear();
        store.recent_dms.insert(vec![BOB], 5);
        store.recent_dms.insert(vec![CAROL], 7);
        store.recent_dms.insert(vec![BOB, CAROL], 6);
        let (mut state, updates) = RecentListState::new(RecentScope::Dms, ME, realm());
        let mut list = vec![];
        let mut shown = |state: &mut RecentListState, store: &Store| -> Vec<String> {
            state.publish(store);
            while let Ok(diffs) = updates.try_recv() {
                super::super::apply(&mut list, diffs);
            }
            let rows = list.iter().map(|row| match row {
                RecentRow::Conversation(c) => match &c.place {
                    RecentPlace::Dm { name, .. } => format!("{name}|{}|{}", c.sender_name, c.text),
                    RecentPlace::Topic { .. } => "topic".into(),
                },
                RecentRow::Loading => "loading".into(),
                RecentRow::LoadMore { failed } => format!("more {failed}"),
            });
            rows.collect()
        };
        assert_eq!(
            shown(&mut state, &store),
            ["Carol||", "Bob, Carol||", "Bob||"]
        );

        let (part, _) = state.next_load().unwrap();
        let ids = state.missing(&store, part);
        assert_eq!(ids, [7, 6, 5]);
        let message = |id, dm: &[u64], sender: u64| -> Message {
            let mut json = msg(id, None, Some(dm), &[])["message"].clone();
            json["sender_id"] = sender.into();
            serde_json::from_value(json).unwrap()
        };
        // 7 was deleted
        let found = vec![message(6, &[BOB, CAROL], BOB), message(5, &[BOB], ME)];
        state.finish_dms(&ids, Some(found), &store);
        assert_eq!(state.next, None);
        assert_eq!(
            shown(&mut state, &store),
            ["Carol||", "Bob, Carol|Bob|message 6", "Bob|You|message 5"]
        );

        for event in [
            msg(8, None, Some(&[BOB]), &[]),
            msg(9, Some((GENERAL, "")), None, &[]),
        ] {
            let mut event = event;
            event["id"] = 0.into();
            let data = Event::from_json(event).unwrap().data;
            store.apply(data.clone()).unwrap();
            state.apply(&data, &store);
        }
        assert_eq!(
            shown(&mut state, &store),
            ["Bob||message 8", "Carol||", "Bob, Carol|Bob|message 6"]
        );
        // offline the names stay
        state.reload();
        let (part, _) = state.next_load().unwrap();
        let ids = state.missing(&store, part);
        state.finish_dms(&ids, None, &store);
        assert_eq!(shown(&mut state, &store).last().unwrap(), "more true");
    }

    #[test]
    fn live_unreads_match_server_and_mark_topic_read() {
        use std::time::{Duration, Instant};

        use futures_executor::block_on;
        use zooslick_api::{Destination, NewMessage};

        use crate::tests::{core_with, live_account};

        if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
            return;
        }
        let core = core_with(Default::default());
        let (alice, bob) = (live_account(&core, "alice"), live_account(&core, "bob"));
        core.connect(bob).unwrap();
        let wait_connected = |account: i64| {
            let end = Instant::now() + Duration::from_secs(20);
            loop {
                if let Ok(ov) = core.unreads(account) {
                    return ov;
                }
                assert!(Instant::now() < end, "never connected");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let initial = wait_connected(bob);

        // Compare our overview total against a fresh `/register` snapshot for Bob.
        let bob_client = core.session.client(bob).unwrap().unwrap();
        let snap = block_on(core.run(async move { Ok(bob_client.register().await?) })).unwrap();
        let expected_from_snap = Store::new(snap).counts().all.unread;
        assert_eq!(initial.total, expected_from_snap);

        // Alice sends a message in a fresh topic in sandbox (2); Bob sees it in unreads & recent.
        let topic = format!(
            "unreads-{}",
            std::time::UNIX_EPOCH.elapsed().unwrap().as_millis()
        );
        let alice_client = core.session.client(alice).unwrap().unwrap();
        let topic_send = topic.clone();
        let msg_id = block_on(core.run(async move {
            let msg = NewMessage {
                to: Destination::Channel {
                    stream_id: SANDBOX,
                    topic: &topic_send,
                },
                content: "unread check",
                queue_id: "",
                local_id: "",
                idempotency_key: "",
            };
            Ok(alice_client.send_message(msg).await?.id)
        }))
        .unwrap();

        let wait_for = |pred: &dyn Fn(&UnreadOverview) -> bool| {
            let end = Instant::now() + Duration::from_secs(20);
            loop {
                let ov = core.unreads(bob).unwrap();
                if pred(&ov) {
                    return ov;
                }
                assert!(Instant::now() < end, "condition not met: {ov:#?}");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        wait_for(&|ov| {
            ov.channels
                .iter()
                .any(|c| c.channel_id == SANDBOX && c.topics.iter().any(|t| t.topic == topic))
        });

        // Mark only this topic read and verify it disappears from unreads.
        block_on(core.mark_topic_read(bob, SANDBOX, topic.clone())).unwrap();
        wait_for(&|ov| {
            !ov.channels
                .iter()
                .any(|c| c.channel_id == SANDBOX && c.topics.iter().any(|t| t.topic == topic))
        });

        // Recent conversations includes the new topic.
        let recent = core.recent_conversations(bob).unwrap();
        let mut rows = vec![];
        let end = Instant::now() + Duration::from_secs(20);
        let mut found = false;
        while Instant::now() < end {
            while let Ok(diffs) = recent.updates().try_recv() {
                super::super::apply(&mut rows, diffs);
            }
            if rows.iter().any(|r| {
                matches!(
                    r,
                    RecentRow::Conversation(c)
                        if matches!(&c.place, RecentPlace::Topic { channel_id, topic: t, .. }
                            if *channel_id == SANDBOX && *t == topic)
                )
            }) {
                found = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(found, "topic not found in recent conversations: {rows:#?}");

        // Clean up the message.
        let alice_client = core.session.client(alice).unwrap().unwrap();
        block_on(core.run(async move { Ok(alice_client.delete_message(msg_id).await?) })).unwrap();
    }
}
