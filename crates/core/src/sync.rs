//! Keeps an account in step with its server: one snapshot, then events, for as long as the
//! app runs.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use async_channel::TrySendError;
use tokio::{
    sync::{Notify, watch},
    time::{Instant, sleep, sleep_until},
};
use url::Url;
use zooslick_api::{Client, Effect, Error, Event, EventData, PresenceUpdate, Result, Snapshot};

use crate::{
    AbortOnDrop, Core, content, presence, push,
    session::Session,
    store::{
        Conversation, EmojiNames, Store, TopicKey,
        cache::{self, Cache},
        emoji,
        outbox::{self, Outbox, Unsent},
    },
    thread::reply::Thread,
    vm::{
        SidebarRow, Timeline, TimelineStart, TimelineState, TimelineTarget,
        accounts::{Accounts, Status},
        composer::Composers,
        diff::Listener,
        drafts::{DraftSync, sync_drafts},
        emoji::{EmojiUse, emoji_depend_on},
        message_list::MessageListState,
        planned::Planned,
        renames,
        sidebar::{self, SidebarFilter},
        threads::{ThreadListState, follow_ours},
        unreads::RecentListState,
    },
};

/// The server sends a heartbeat every minute, so a longer silence means a dead connection.
const POLL_TIMEOUT: Duration = Duration::from_secs(90);
/// Short interruptions are not worth telling anyone.
const QUIET: Duration = Duration::from_secs(5);
const MIN_BACKOFF: Duration = Duration::from_millis(100);
const MAX_BACKOFF: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ConnectionState {
    /// Loading everything, at first or because the server dropped our event queue.
    Connecting,
    Live,
    /// No contact for some seconds. Tries again by itself.
    Reconnecting,
    /// The key is no longer valid; the person has to sign in again. Nothing is deleted.
    LoggedOut,
    UnsupportedServer {
        feature_level: u32,
    },
}

pub(crate) struct Connection {
    _tasks: [AbortOnDrop<()>; 7],
    wake: Arc<Notify>,
    pub client: Client,
    pub live: Arc<Live>,
}

/// By account. Lock this before any [`Live`].
#[derive(Default)]
pub(crate) struct Connections(Mutex<HashMap<i64, Connection>>);

impl Connections {
    pub fn lock(&self) -> MutexGuard<'_, HashMap<i64, Connection>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let mut live = self.live.lock();
        // ends their channels
        live.timelines.clear();
        live.sidebars.clear();
        live.dm_lists.clear();
        live.planned.close();
        live.drafts.close();
        live.thread_lists.clear();
        live.message_lists.clear();
        live.recent_lists.clear();
        live.watchers.clear();
        live.is_closed = true;
        live.accounts.set(live.account_id, None);
        live.composers.publish(live.account_id, None);
    }
}

/// What the event loop writes and the view models read.
pub(crate) struct Live(Mutex<LiveData>);

pub(crate) struct LiveData {
    /// `None` until the first snapshot. Keeps the last state while offline.
    pub store: Option<Store>,
    /// The store is from an earlier run, as the server did not answer yet.
    pub is_saved: bool,
    pub cache: Cache,
    /// Belongs to the snapshot in `store`.
    queue_id: String,
    state: Option<ConnectionState>,
    account_id: i64,
    realm: Url,
    pub accounts: Arc<Accounts>,
    composers: Arc<Composers>,
    /// The event loop can run on for a moment after the connection is gone.
    is_closed: bool,
    pub outbox: Outbox,
    /// Threads that we answered in.
    pub to_follow: Vec<(u64, String)>,
    /// Unread messages that the person was told about.
    pub noticed: Vec<u64>,
    /// The newest message that the server has told of. Of later ones we know nothing.
    pub newest: u64,
    emoji_url: String,
    emoji_wanted: Arc<Notify>,
    /// Empty until it has come.
    pub emoji: Arc<EmojiNames>,
    pub emoji_use: EmojiUse,
    /// Those who show emoji to choose from.
    pub emoji_watchers: Vec<async_channel::Sender<()>>,
    /// For [`presence::keep`].
    presence_wanted: Arc<Notify>,
    /// For [`push::keep`].
    push_wanted: Arc<Notify>,
    /// See [`Core::changes`].
    watchers: Vec<async_channel::Sender<()>>,
    /// The open ones, by a number of our own.
    pub timelines: HashMap<u64, TimelineState>,
    pub thread_lists: HashMap<u64, ThreadListState>,
    pub message_lists: HashMap<u64, MessageListState>,
    pub recent_lists: HashMap<u64, RecentListState>,
    /// Threads that started from main messages, with these: channel, topic, messages.
    pub started: Vec<(u64, String, Vec<u64>)>,
    started_some: Arc<Notify>,
    pub sidebars: Vec<Listener<SidebarRow>>,
    pub dm_lists: Vec<Listener<SidebarRow>>,
    pub sidebar_filter: SidebarFilter,
    pub planned: Planned,
    pub drafts: DraftSync,
    /// Keys of sections.
    pub collapsed: HashSet<String>,
}

impl Live {
    fn new(
        account_id: i64,
        realm: Url,
        accounts: Arc<Accounts>,
        composers: Arc<Composers>,
        outbox: Outbox,
    ) -> Self {
        Self(Mutex::new(LiveData {
            store: None,
            is_saved: false,
            cache: Cache::new(composers.session().clone(), account_id),
            queue_id: String::new(),
            state: None,
            account_id,
            realm,
            accounts,
            composers,
            is_closed: false,
            outbox,
            to_follow: vec![],
            noticed: vec![],
            newest: 0,
            emoji_url: String::new(),
            emoji_wanted: Arc::default(),
            emoji: Arc::default(),
            emoji_use: EmojiUse::default(),
            emoji_watchers: vec![],
            presence_wanted: Arc::default(),
            push_wanted: Arc::default(),
            watchers: vec![],
            timelines: HashMap::new(),
            thread_lists: HashMap::new(),
            message_lists: HashMap::new(),
            recent_lists: HashMap::new(),
            started: vec![],
            started_some: Arc::default(),
            sidebars: vec![],
            dm_lists: vec![],
            sidebar_filter: SidebarFilter::default(),
            planned: Planned::default(),
            drafts: DraftSync::default(),
            collapsed: HashSet::new(),
        }))
    }

    /// Never hold this across an await.
    pub fn lock(&self) -> MutexGuard<'_, LiveData> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Those who want to know. A full channel tells them already.
fn tell(watchers: &mut Vec<async_channel::Sender<()>>) {
    watchers.retain(|watcher| !matches!(watcher.try_send(()), Err(TrySendError::Closed(_))));
}

impl LiveData {
    fn update(&mut self, update: &Update) -> std::result::Result<(), String> {
        let Self {
            store,
            outbox,
            timelines,
            thread_lists,
            message_lists,
            recent_lists,
            composers,
            ..
        } = self;
        match update {
            Update::State(state) => {
                self.state = Some(*state);
                if *state == ConnectionState::Live {
                    timelines.values_mut().for_each(TimelineState::retry);
                    thread_lists.values_mut().for_each(ThreadListState::retry);
                    message_lists.values_mut().for_each(MessageListState::retry);
                    recent_lists.values_mut().for_each(RecentListState::retry);
                    outbox.wake();
                }
            }
            Update::Snapshot(snapshot) => {
                let old = store.take().map(|store| store.thread_roots);
                let mut new = Store::new((**snapshot).clone());
                new.thread_roots = old.unwrap_or_default().doubted();
                *store = Some(new);
                self.is_saved = false;
                // -1 without any
                self.newest = u64::try_from(snapshot.max_message_id).unwrap_or(0);
                self.queue_id.clone_from(&snapshot.queue_id);
                self.emoji_url.clone_from(&snapshot.server_emoji_data_url);
                self.emoji_wanted.notify_one();
                self.presence_wanted.notify_one();
                self.push_wanted.notify_one();
                outbox.new_queue();
                timelines.values_mut().for_each(TimelineState::reload);
                thread_lists.values_mut().for_each(ThreadListState::reload);
                message_lists
                    .values_mut()
                    .for_each(MessageListState::reload);
                recent_lists.values_mut().for_each(RecentListState::reload);
                self.emoji_changed();
            }
            Update::Event(event) => {
                let store = store.as_mut().ok_or("event before snapshot")?;
                outbox.event(&event.data);
                composers.event(self.account_id, &event.data);
                store.apply(event.data.clone())?;
                for timeline in timelines.values_mut() {
                    timeline.apply(&event.data, store);
                }
                for list in thread_lists.values_mut() {
                    list.apply(&event.data, store);
                }
                for list in message_lists.values_mut() {
                    list.apply(&event.data, store);
                }
                for list in recent_lists.values_mut() {
                    list.apply(&event.data, store);
                }
                self.cache.event(&event.data, store);
                if let EventData::Message { message, .. } = &event.data {
                    self.newest = self.newest.max(message.id);
                }
                self.notify(&event.data);
                self.look_for_ours(&event.data);
                if emoji_depend_on(&event.data) {
                    self.emoji_changed();
                }
                if matches!(
                    event.data,
                    EventData::DeviceRemoved { .. } | EventData::DeviceChanged { .. }
                ) {
                    self.push_wanted.notify_one();
                }
                self.after_sending();
            }
        }
        let concerns_drafts = match update {
            Update::State(_) => false,
            Update::Snapshot(_) => true,
            Update::Event(event) => matches!(
                event.data,
                EventData::DraftsAdded { .. }
                    | EventData::DraftChanged { .. }
                    | EventData::DraftRemoved { .. }
                    | EventData::UserSettingChanged { .. }
            ),
        };
        if concerns_drafts {
            self.reconcile_drafts();
        }
        self.withdraw_notices();
        let is_frequent = matches!(
            update,
            Update::Event(Event {
                data: EventData::Heartbeat { .. }
                    | EventData::TypingStarted { .. }
                    | EventData::TypingStopped { .. },
                ..
            })
        );
        if !is_frequent {
            tell(&mut self.watchers);
        }
        self.publish();
        Ok(())
    }

    /// Shows what an earlier run knew until the server answers.
    fn start_from(&mut self, saved: Store) {
        self.store = Some(saved);
        self.is_saved = true;
        // not in step with the server's, which could be older than what was written here since
        self.read_drafts();
        self.emoji_changed();
        tell(&mut self.watchers);
        self.publish();
    }

    /// To ask the server for more: events tell what changes only after a snapshot of now.
    pub fn current_store(&self) -> Option<&Store> {
        self.store.as_ref().filter(|_| !self.is_saved)
    }

    pub fn set_presences(&mut self, update: PresenceUpdate) {
        if let Some(store) = &mut self.store {
            store.presences.update(update);
            tell(&mut self.watchers);
            self.publish();
        }
    }

    fn reconcile_drafts(&mut self) {
        let Some(store) = &self.store else {
            return;
        };
        let (drafts, account_id) = (&mut self.drafts, self.account_id);
        let result = self
            .composers
            .change_drafts(account_id, |db| drafts.reconcile(db, account_id, store));
        if let Err(e) = result {
            tracing::error!("cannot keep drafts in step with the server: {e}");
        }
        self.read_drafts();
    }

    pub fn account_id(&self) -> i64 {
        self.account_id
    }

    pub fn session(&self) -> &Arc<Session> {
        self.composers.session()
    }

    pub fn is_live(&self) -> bool {
        !self.is_closed && self.state == Some(ConnectionState::Live)
    }

    pub fn realm(&self) -> &Url {
        &self.realm
    }

    pub fn publish(&mut self) {
        if self.is_closed {
            return;
        }
        let counts = self.store.as_ref().map(Store::counts).unwrap_or_default();
        let status = Status {
            state: self.state,
            has_unread: counts.all.unread > 0,
            badge: counts.badge,
        };
        self.accounts.set(self.account_id, Some(status));
        if let Some(store) = &self.store {
            if !self.sidebars.is_empty() {
                let rows = {
                    let drafts = self.drafts.count(store);
                    sidebar::rows(
                        store,
                        &counts,
                        &self.realm,
                        &self.collapsed,
                        &self.sidebar_filter,
                        drafts,
                    )
                };
                let sidebars = &mut self.sidebars;
                sidebars.retain_mut(|sidebar| sidebar.publish(&rows, SidebarRow::key));
            }
            if !self.dm_lists.is_empty() {
                let rows = sidebar::dm_rows(store, &counts, &self.realm);
                let rows: Vec<_> = rows.map(SidebarRow::Dm).collect();
                let lists = &mut self.dm_lists;
                lists.retain_mut(|list| list.publish(&rows, SidebarRow::key));
            }
            for timeline in self.timelines.values_mut() {
                timeline.publish(store, &self.outbox);
            }
            for list in self.thread_lists.values_mut() {
                list.publish(store);
            }
            for list in self.message_lists.values_mut() {
                list.publish(store);
            }
            for list in self.recent_lists.values_mut() {
                list.publish(store);
            }
        }
        if let Some(store) = &self.store {
            self.planned.publish(store, &self.realm);
            self.drafts.publish(store, &self.realm);
        }
        self.composers.publish(self.account_id, Some(self));
    }

    /// The event does not say who wrote the messages that were moved.
    fn look_for_ours(&mut self, event: &EventData) {
        if let EventData::UserTopic { user_topic } = event {
            let key = TopicKey::new(&*user_topic.topic_name);
            self.started.retain(|(channel, topic, _)| {
                *channel != user_topic.stream_id || TopicKey::new(&**topic) != key
            });
        }
        let mut threads: HashMap<(u64, String), Vec<u64>> = HashMap::new();
        for (from, to) in renames(event) {
            if let (Conversation::NewThread(id), TimelineTarget::Topic { channel_id, topic }) =
                (from, to)
            {
                threads.entry((channel_id, topic)).or_default().push(id);
            }
        }
        for ((channel_id, topic), mut ids) in threads {
            // ponytail: enough unless someone moves a whole channel
            ids.truncate(100);
            self.started.push((channel_id, topic, ids));
            self.started_some.notify_one();
        }
    }

    /// False when only the person can bring the connection back.
    pub fn is_signed_in(&self) -> bool {
        use ConnectionState::*;
        !matches!(self.state, Some(LoggedOut | UnsupportedServer { .. }))
    }

    /// Who wrote there and their last message, as far as an open timeline shows it.
    pub fn senders(&self, target: &TimelineTarget) -> HashMap<u64, u64> {
        let Some(store) = &self.store else {
            return HashMap::new();
        };
        let place = target.place(store.user_id);
        let timelines = self.timelines.values();
        let here = timelines.filter(|timeline| timeline.place(store) == place);
        // by id, so the last one stays
        here.flat_map(TimelineState::senders).collect()
    }

    pub fn emoji_changed(&mut self) {
        tell(&mut self.emoji_watchers);
        // the list of names can still arrive after the end
        if !self.is_closed {
            self.composers.publish(self.account_id, Some(self));
        }
    }

    pub fn emoji_url(&self) -> &str {
        &self.emoji_url
    }

    /// With the event queue, the feature level and our user id.
    pub fn next_message(&mut self) -> Option<(Unsent, String, u32, u64)> {
        let store = self.store.as_ref().filter(|_| self.is_live());
        let store = store?;
        let (level, self_id) = (store.feature_level, store.user_id);
        let has_keys = level >= zooslick_api::IDEMPOTENCY_KEYS;
        let next = self.outbox.next(has_keys, &self.queue_id, outbox::now());
        self.publish();
        Some((next?, self.queue_id.clone(), level, self_id))
    }

    /// See [`Outbox::found_thread`].
    pub fn found_thread(
        &mut self,
        message: &Unsent,
        thread: std::result::Result<Thread, (Effect, String)>,
    ) -> std::result::Result<(), Option<Duration>> {
        if let Ok(Thread::Exists(to)) = &thread {
            // the event can be on its way, or never come
            self.redirect(&message.target.place(0), to, false);
        }
        let result = self.outbox.found_thread(message.local_id, thread);
        self.publish();
        result
    }

    /// Shows what is open for a new thread, and what was written there, in the topic.
    fn redirect(&mut self, new: &Conversation, to: &TimelineTarget, is_linked: bool) {
        for timeline in self.timelines.values_mut() {
            if timeline.target.place(0) == *new {
                timeline.redirect(to.clone(), is_linked);
            }
        }
        self.composers.rename(self.account_id, new, to);
    }

    /// What follows from the messages that the server has now.
    fn after_sending(&mut self) {
        let Some(store) = &self.store else {
            return;
        };
        let (mut started, mut copies) = (vec![], vec![]);
        for (message, id) in self.outbox.take_sent() {
            let (channel_id, topic) = match &message.target {
                TimelineTarget::Topic { channel_id, topic } => (*channel_id, topic),
                TimelineTarget::NewThread {
                    channel_id, name, ..
                } => (*channel_id, name),
                TimelineTarget::Dm { .. } => continue,
            };
            if topic.is_empty() {
                continue;
            }
            let to = TimelineTarget::Topic {
                channel_id,
                topic: topic.clone(),
            };
            if message.also_in_channel {
                let place = to.place(store.user_id);
                let channels = &store.channels;
                let link = content::address(&self.realm, channels, store.user_id, &place, id);
                let text = format!(
                    "{}
[Reply in a thread]({link})",
                    message.text
                );
                copies.push((outbox::main_messages(channel_id), text));
            }
            let key = (channel_id, TopicKey::new(&**topic));
            // what the person chose stays
            if !store.channels.topic_policies.contains_key(&key) {
                self.to_follow.push((channel_id, topic.clone()));
            }
            if let new @ Conversation::NewThread(_) = message.target.place(0) {
                started.push((new, to));
            }
        }
        for (new, to) in started {
            self.outbox.redirect(&new, &to);
            self.redirect(&new, &to, true);
        }
        for (target, text) in copies {
            let added = self
                .outbox
                .add(target, text, false, outbox::now(), |_| Ok(()));
            if let Err(e) = added {
                tracing::error!("cannot send a reply to the channel too: {e}");
            }
        }
    }

    /// See [`Outbox::answered`].
    pub fn message_answered(
        &mut self,
        message: &Unsent,
        answer: std::result::Result<u64, (Effect, String)>,
    ) -> std::result::Result<(), Option<Duration>> {
        let store = self.store.as_ref();
        let has_events = store.is_none_or(|store| match &message.target {
            TimelineTarget::Topic { channel_id, .. }
            | TimelineTarget::NewThread { channel_id, .. } => {
                store.channels.subscribed.contains_key(channel_id)
            }
            TimelineTarget::Dm { .. } => true,
        });
        if answer.is_ok()
            && !has_events
            && let Some(store) = store
        {
            let place = message.target.place(store.user_id);
            for timeline in self.timelines.values_mut() {
                if timeline.place(store) == place {
                    timeline.reload();
                }
            }
        }
        let queue = &self.queue_id;
        let result = self
            .outbox
            .answered(message.local_id, answer, queue, has_events);
        self.after_sending();
        self.publish();
        result
    }
}

impl Core {
    /// Connects an account, replacing its earlier connection. The channel reports every change
    /// of state and closes when the connection ends for good.
    pub fn connect(
        &self,
        account_id: i64,
    ) -> crate::Result<async_channel::Receiver<ConnectionState>> {
        let (states, receiver) = async_channel::unbounded();
        // held until the new one is in place, so that two calls cannot mix
        let mut connections = self.connections();
        let Some(client) = self.session.client(account_id)? else {
            connections.remove(&account_id);
            let status = Status {
                state: Some(ConnectionState::LoggedOut),
                has_unread: false,
                badge: 0,
            };
            self.accounts.set(account_id, Some(status));
            let _ = states.try_send(ConnectionState::LoggedOut);
            return Ok(receiver);
        };
        let wake = Arc::new(Notify::new());
        let waker = wake.clone();
        // first, or it could still send a message that the new outbox takes for waiting
        connections.remove(&account_id);
        let outbox = Outbox::load(self.session.clone(), account_id)?;
        let wanted = outbox.wanted();
        let (realm, accounts) = (client.realm().clone(), self.accounts.clone());
        let composers = self.composers.clone();
        let live = Arc::new(Live::new(account_id, realm, accounts, composers, outbox));
        live.lock().collapsed = self.collapsed_sections(account_id)?;
        live.lock().emoji_use = self.emoji_use(account_id)?;
        let (writer, session) = (live.clone(), self.session.clone());
        let accounts = self.accounts.clone();
        let poller = client.clone();
        let mut suspended_sync = self.suspended.subscribe();
        // a share extension has a database of its own, which goes with it
        let has_cache = self.has_drafts;
        let task = self.rt.spawn(async move {
            if has_cache && let Some(saved) = cache::saved_store(&session, account_id) {
                writer.lock().start_from(saved);
            }
            let on_update = |update| {
                let mut generation = None;
                match &update {
                    // fails only when nobody listens
                    Update::State(state) => drop(states.try_send(*state)),
                    Update::Snapshot(snapshot) => {
                        if let Err(e) = session.refresh_account(account_id, snapshot) {
                            tracing::error!("cannot update the account: {e}");
                        }
                        accounts.changed();
                        if has_cache {
                            generation = cache::save_snapshot(&session, account_id, snapshot);
                        }
                    }
                    Update::Event(_) => {}
                }
                let live = &mut *writer.lock();
                live.update(&update)?;
                if let (Update::Snapshot(_), Some(store)) = (&update, &live.store) {
                    live.cache.begin(generation, store);
                }
                Ok(())
            };
            run(&poller, &waker, &mut suspended_sync, on_update).await;
        });
        let sender = self
            .rt
            .spawn(outbox::send(client.clone(), live.clone(), wanted));
        let wanted = live.lock().emoji_wanted.clone();
        let emoji = emoji::load(client.clone(), live.clone(), wanted);
        let emoji = self.rt.spawn(emoji);
        let started = live.lock().started_some.clone();
        let follow = follow_ours(client.clone(), live.clone(), started);
        let follow = self.rt.spawn(follow);
        let (changed, wake_drafts) = (
            self.session.drafts_changed.subscribe(),
            live.lock().drafts.wake.clone(),
        );
        let drafts = sync_drafts(client.clone(), live.clone(), changed, wake_drafts);
        let has_drafts = self.has_drafts;
        let drafts = self.rt.spawn(async move {
            if has_drafts {
                drafts.await;
            }
        });
        let connected = live.lock().presence_wanted.clone();
        let input = self.last_input.subscribe();
        let suspended_presence = self.suspended.subscribe();
        let presence = presence::keep(
            client.clone(),
            live.clone(),
            connected,
            input,
            suspended_presence,
        );
        let presence = self.rt.spawn(presence);
        let push = push::keep(
            client.clone(),
            live.clone(),
            live.lock().push_wanted.clone(),
            self.push_setup.subscribe(),
            self.suspended.subscribe(),
        );
        let push = self.rt.spawn(push);
        let connection = Connection {
            _tasks: [task, sender, emoji, follow, drafts, presence, push].map(AbortOnDrop),
            wake,
            client,
            live,
        };
        connections.insert(account_id, connection);
        Ok(receiver)
    }

    /// The channel of the result ends when the account is disconnected or connected again.
    pub fn timeline(
        &self,
        account_id: i64,
        target: TimelineTarget,
        start: TimelineStart,
    ) -> crate::Result<Timeline> {
        let connections = self.connections();
        let connection = connections.get(&account_id);
        let connection = connection.ok_or(crate::Error::NotConnected)?;
        let (client, live) = (connection.client.clone(), connection.live.clone());
        Ok(Timeline::open(&self.rt, client, live, target, start))
    }

    /// Says so after everything that happened, for views that ask anew instead of following a
    /// list. Ends when the account is disconnected or connected again.
    pub fn changes(&self, account_id: i64) -> crate::Result<async_channel::Receiver<()>> {
        let (sender, receiver) = async_channel::bounded(1);
        self.with_live(account_id, |live| {
            live.watchers.push(sender);
            Ok(receiver)
        })
    }

    /// For questions, which can come with every key.
    pub(crate) fn read_live<T>(
        &self,
        account_id: i64,
        read: impl FnOnce(&LiveData) -> T,
    ) -> crate::Result<T> {
        let connections = self.connections();
        let connection = connections.get(&account_id);
        let connection = connection.ok_or(crate::Error::NotConnected)?;
        Ok(read(&connection.live.lock()))
    }

    /// For changes: open lists get them at once.
    pub(crate) fn with_live<T>(
        &self,
        account_id: i64,
        change: impl FnOnce(&mut LiveData) -> crate::Result<T>,
    ) -> crate::Result<T> {
        let connections = self.connections();
        let connection = connections.get(&account_id);
        let connection = connection.ok_or(crate::Error::NotConnected)?;
        let mut live = connection.live.lock();
        let result = change(&mut live);
        live.publish();
        result
    }

    pub fn disconnect(&self, account_id: i64) {
        self.connections().remove(&account_id);
    }

    /// Call this when the network changed or the app came back: checks every connection now.
    pub fn wake(&self) {
        for connection in self.connections().values() {
            connection.wake.notify_one();
            connection.live.lock().outbox.wake();
        }
    }

    /// Stops all background polling when the app moves to the background (`true`), and resumes
    /// immediately on return (`false`) so missed events arrive without pulling to refresh.
    pub fn set_suspended(&self, suspended: bool) {
        let was_suspended = self.suspended.send_replace(suspended);
        if !suspended && was_suspended {
            self.wake();
        }
    }

    /// Waits until no message of the account is on its way any more, and says why the last one
    /// was not sent. Without a connection to the server that never ends.
    pub async fn finish_sending(&self, account_id: i64) -> crate::Result<Option<String>> {
        let connections = self.connections.clone();
        self.run(async move {
            loop {
                {
                    let connections = connections.lock();
                    let connection = connections.get(&account_id);
                    let connection = connection.ok_or(crate::Error::NotConnected)?;
                    let live = connection.live.lock();
                    if !live.outbox.is_sending() {
                        return Ok(live.outbox.problem());
                    }
                }
                // ponytail: asks again and again, as this runs for seconds at most
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
    }

    fn connections(&self) -> MutexGuard<'_, HashMap<i64, Connection>> {
        self.connections.lock()
    }
}

#[cfg(test)]
impl Core {
    /// Connected to a server that says nothing more than this.
    pub(crate) fn pretend(&self, account_id: i64, snapshot: Snapshot) -> Arc<Live> {
        let outbox = Outbox::load(self.session.clone(), account_id).unwrap();
        let realm: Url = "https://127.0.0.1:1/".parse().unwrap();
        let (accounts, composers) = (self.accounts.clone(), self.composers.clone());
        let live = Live::new(account_id, realm.clone(), accounts, composers, outbox);
        let live = Arc::new(live);
        let mut data = live.lock();
        data.update(&Update::Snapshot(Box::new(snapshot))).unwrap();
        data.update(&Update::State(ConnectionState::Live)).unwrap();
        drop(data);
        let connection = Connection {
            _tasks: [(); 7].map(|()| AbortOnDrop(self.rt.spawn(async {}))),
            wake: Arc::default(),
            client: Client::new(realm, None).unwrap(),
            live: live.clone(),
        };
        self.connections().insert(account_id, connection);
        live
    }
}

#[cfg(test)]
impl LiveData {
    pub fn event(&mut self, event: serde_json::Value) {
        let event = Event::from_json(event).unwrap();
        self.update(&Update::Event(event)).unwrap();
    }
}

/// What the loop needs from [`Client`]; tests put a scripted server here.
pub(crate) trait Server: Sync {
    fn register(&self) -> impl Future<Output = Result<Snapshot>> + Send;
    fn events(
        &self,
        queue_id: &str,
        last_event_id: i64,
        block: bool,
    ) -> impl Future<Output = Result<Vec<Event>>> + Send;
}

impl Server for Client {
    async fn register(&self) -> Result<Snapshot> {
        self.register().await
    }

    async fn events(&self, queue_id: &str, last_event_id: i64, block: bool) -> Result<Vec<Event>> {
        self.events(queue_id, last_event_id, block, POLL_TIMEOUT)
            .await
    }
}

#[derive(Debug)]
#[allow(clippy::large_enum_variant)] // short-lived
pub(crate) enum Update {
    State(ConnectionState),
    /// Replaces everything known so far.
    Snapshot(Box<Snapshot>),
    Event(Event),
}

/// Runs until the account cannot go on. An error from `on_update` means that the state built
/// from events is no longer right; the answer is a new snapshot.
pub(crate) async fn run(
    server: &impl Server,
    wake: &Notify,
    suspended: &mut watch::Receiver<bool>,
    on_update: impl FnMut(Update) -> std::result::Result<(), String> + Send,
) {
    let mut link = Link {
        wake,
        suspended,
        on_update,
        state: None,
        failing_since: None,
        backoff: MIN_BACKOFF,
        just_resumed: false,
    };
    loop {
        link.wait_while_suspended().await;
        if link.failing_since.is_none() {
            link.set_state(ConnectionState::Connecting);
        }
        let snapshot = match link.watch(server.register()).await {
            Some(Ok(snapshot)) => snapshot,
            Some(Err(e)) => match link.failed(e).await {
                Next::Stop => return,
                Next::Retry | Next::Register => continue,
            },
            None => continue,
        };
        let queue_id = snapshot.queue_id.clone();
        let mut last_event_id = snapshot.last_event_id;
        if !link.update(Update::Snapshot(Box::new(snapshot))) {
            link.pause(Duration::ZERO).await;
            continue;
        }
        link.recovered();

        loop {
            link.wait_while_suspended().await;
            // After trouble or resuming from background, answer without waiting so missed events
            // arrive immediately.
            let block = link.failing_since.is_none() && !link.just_resumed;
            link.just_resumed = false;
            let events = match link
                .watch(server.events(&queue_id, last_event_id, block))
                .await
            {
                Some(Ok(events)) => events,
                Some(Err(e)) => match link.failed(e).await {
                    Next::Stop => return,
                    Next::Retry => continue,
                    Next::Register => break,
                },
                None => continue,
            };
            link.recovered();
            let mut trusted = true;
            for event in events {
                if event.id <= last_event_id {
                    continue;
                }
                last_event_id = event.id;
                trusted = link.update(Update::Event(event));
                if !trusted {
                    break;
                }
            }
            if !trusted {
                link.pause(Duration::ZERO).await;
                break;
            }
            link.backoff = MIN_BACKOFF;
        }
    }
}

enum Next {
    /// Ask again with the same queue.
    Retry,
    /// The queue is of no more use.
    Register,
    Stop,
}

struct Link<'a, F> {
    wake: &'a Notify,
    suspended: &'a mut watch::Receiver<bool>,
    on_update: F,
    state: Option<ConnectionState>,
    /// When contact was lost. The state changes only after [`QUIET`].
    failing_since: Option<Instant>,
    backoff: Duration,
    just_resumed: bool,
}

impl<F: FnMut(Update) -> std::result::Result<(), String>> Link<'_, F> {
    async fn wait_while_suspended(&mut self) {
        if !*self.suspended.borrow() {
            return;
        }
        let _ = self.suspended.wait_for(|suspended| !*suspended).await;
        self.just_resumed = true;
        self.backoff = MIN_BACKOFF;
    }
    fn update(&mut self, update: Update) -> bool {
        let result = (self.on_update)(update);
        if let Err(e) = &result {
            tracing::error!("state is out of step, loading it again: {e}");
        }
        result.is_ok()
    }

    fn set_state(&mut self, state: ConnectionState) {
        if self.state.replace(state) != Some(state) {
            self.update(Update::State(state));
        }
    }

    fn recovered(&mut self) {
        self.failing_since = None;
        self.set_state(ConnectionState::Live);
    }

    /// Waits for `work`, but reports a long interruption meanwhile. `None` when woken up: the
    /// request may hang on a connection that no longer exists.
    async fn watch<T>(&mut self, work: impl Future<Output = T>) -> Option<T> {
        let mut work = std::pin::pin!(work);
        loop {
            let announce = self.failing_since.map(|since| since + QUIET);
            let announce = announce.filter(|_| self.state != Some(ConnectionState::Reconnecting));
            tokio::select! {
                biased;
                result = &mut work => return Some(result),
                changed = self.suspended.changed() => {
                    if changed.is_ok() && *self.suspended.borrow() {
                        return None;
                    }
                }
                () = self.wake.notified() => {
                    self.backoff = MIN_BACKOFF;
                    self.failing_since.get_or_insert_with(Instant::now);
                    return None;
                }
                () = sleep_until(announce.unwrap_or_else(Instant::now)), if announce.is_some() => {
                    self.set_state(ConnectionState::Reconnecting);
                }
            }
        }
    }

    async fn failed(&mut self, e: Error) -> Next {
        let (next, wait) = match e {
            Error::Unauthorized { .. } => {
                self.set_state(ConnectionState::LoggedOut);
                return Next::Stop;
            }
            Error::UnsupportedServer { feature_level } => {
                self.set_state(ConnectionState::UnsupportedServer { feature_level });
                return Next::Stop;
            }
            Error::Api { ref code, .. } if code == "BAD_EVENT_QUEUE_ID" => {
                self.failing_since = None;
                (Next::Register, Duration::ZERO)
            }
            // an event we should understand but cannot read
            Error::Malformed { status: 200, .. } => (Next::Register, Duration::ZERO),
            Error::RateLimited { retry_after } => (Next::Retry, retry_after.unwrap_or_default()),
            _ => (Next::Retry, Duration::ZERO),
        };
        tracing::warn!("lost contact with the server: {e}");
        if matches!(next, Next::Retry) {
            self.failing_since.get_or_insert_with(Instant::now);
        }
        self.pause(wait).await;
        next
    }

    /// Waits a random part of a growing time, so that not all clients return at once after an
    /// outage. Never less than `at_least`.
    async fn pause(&mut self, at_least: Duration) {
        let mut random = [0; 4];
        getrandom::fill(&mut random).expect("the system has random numbers");
        let part = f64::from(u32::from_ne_bytes(random)) / f64::from(u32::MAX);
        let wait = self.backoff.mul_f64(part).max(at_least);
        self.backoff = (self.backoff * 2).min(MAX_BACKOFF);
        self.watch(sleep(wait)).await;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use tokio::time::timeout;

    use super::*;

    #[allow(clippy::large_enum_variant)]
    enum Step {
        Register(Result<Snapshot>),
        Events(Result<Vec<Event>>),
        /// The connection is open but nothing comes.
        Hang,
    }
    use Step::*;

    /// Plays its steps in order, then hangs. Notes each request and when it came.
    struct Script {
        steps: Mutex<VecDeque<Step>>,
        calls: Mutex<Vec<(Instant, String)>>,
    }

    impl Script {
        async fn next(&self, call: String) -> Step {
            self.calls.lock().unwrap().push((Instant::now(), call));
            let step = self.steps.lock().unwrap().pop_front();
            match step {
                None | Some(Hang) => std::future::pending().await,
                Some(step) => step,
            }
        }
    }

    impl Server for Script {
        async fn register(&self) -> Result<Snapshot> {
            match self.next("register".into()).await {
                Register(result) => result,
                _ => panic!("unexpected register"),
            }
        }
        async fn events(&self, queue: &str, last: i64, block: bool) -> Result<Vec<Event>> {
            let block = if block { "" } else { " now" };
            match self.next(format!("events {queue} {last}{block}")).await {
                Events(result) => result,
                _ => panic!("unexpected events"),
            }
        }
    }

    fn snapshot(queue_id: &str) -> Step {
        let json = include_str!("../../zulip-api/tests/fixtures/register_13.5.json");
        let mut snapshot: Snapshot = serde_json::from_str(json).unwrap();
        snapshot.queue_id = queue_id.into();
        Register(Ok(snapshot))
    }

    fn events(ids: &[i64]) -> Step {
        let event = |&id| Event {
            id,
            data: EventData::Heartbeat {},
        };
        Events(Ok(ids.iter().map(event).collect()))
    }

    fn offline() -> Error {
        Error::Malformed {
            status: 502,
            detail: String::new(),
        }
    }

    fn api(code: &str) -> Error {
        Error::Api {
            code: code.into(),
            msg: String::new(),
            status: 400,
        }
    }

    struct Outcome {
        /// States, `snapshot` and event ids, with the seconds since the start.
        log: Vec<(f64, String)>,
        calls: Vec<(f64, String)>,
        finished: bool,
    }

    impl Outcome {
        fn log(&self) -> Vec<&str> {
            self.log.iter().map(|(_, l)| l.as_str()).collect()
        }
        fn calls(&self) -> Vec<&str> {
            self.calls.iter().map(|(_, c)| c.as_str()).collect()
        }
        fn when(&self, line: &str) -> f64 {
            self.log.iter().find(|(_, l)| l == line).unwrap().0
        }
    }

    /// Runs for five simulated minutes, waking the loop at `wake_at` seconds. The handler
    /// refuses the event `refuse`.
    async fn play(steps: Vec<Step>, wake_at: Option<f64>, refuse: Option<i64>) -> Outcome {
        let start = Instant::now();
        let since = |t: Instant| (t - start).as_secs_f64();
        let server = Script {
            steps: Mutex::new(steps.into()),
            calls: Mutex::default(),
        };
        let mut log = vec![];
        let wake = Notify::new();
        let on_update = |update| {
            let line = match &update {
                Update::State(state) => format!("{state:?}"),
                Update::Snapshot(_) => "snapshot".into(),
                Update::Event(event) => event.id.to_string(),
            };
            log.push((since(Instant::now()), line));
            match update {
                Update::Event(e) if Some(e.id) == refuse => Err("refused".into()),
                _ => Ok(()),
            }
        };
        let waker = async {
            if let Some(at) = wake_at {
                sleep(Duration::from_secs_f64(at)).await;
                wake.notify_one();
            }
            std::future::pending::<()>().await
        };
        let (_sus_tx, mut sus_rx) = watch::channel(false);
        let finished = timeout(Duration::from_secs(300), async {
            tokio::select! {
                () = run(&server, &wake, &mut sus_rx, on_update) => {}
                () = waker => {}
            }
        });
        let finished = finished.await.is_ok();
        let calls = server.calls.into_inner().unwrap();
        Outcome {
            log,
            calls: calls.into_iter().map(|(t, c)| (since(t), c)).collect(),
            finished,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn goes_live_and_applies_events_once_in_order() {
        let steps = vec![snapshot("q"), events(&[0, 1]), events(&[1, 2]), Hang];
        let o = play(steps, None, None).await;
        assert_eq!(o.log(), ["Connecting", "snapshot", "Live", "0", "1", "2"]);
        assert_eq!(
            o.calls(),
            ["register", "events q -1", "events q 1", "events q 2"]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn short_interruption_is_silent() {
        let steps = vec![
            snapshot("q"),
            Events(Err(offline())),
            events(&[]),
            events(&[0]),
        ];
        let o = play(steps, None, None).await;
        assert_eq!(o.log(), ["Connecting", "snapshot", "Live", "0"]);
        // the first request after trouble does not wait for events
        assert_eq!(
            o.calls()[2..],
            ["events q -1 now", "events q -1", "events q 0"]
        );
        assert!(o.calls[2].0 <= 0.1);
    }

    #[tokio::test(start_paused = true)]
    async fn long_interruption_shows_after_five_seconds() {
        let mut steps = vec![snapshot("q")];
        steps.extend((0..40).map(|_| Events(Err(offline()))));
        steps.push(events(&[0]));
        let o = play(steps, None, None).await;
        assert_eq!(
            o.log(),
            [
                "Connecting",
                "snapshot",
                "Live",
                "Reconnecting",
                "Live",
                "0"
            ]
        );
        assert!((o.when("Reconnecting") - 5.0).abs() < 0.01);
        let waits = o.calls.windows(2).map(|c| c[1].0 - c[0].0);
        assert!(waits.clone().take(41).all(|w| w <= 10.001));
        assert!(waits.take(41).any(|w| w > 1.0), "waits must grow");
    }

    #[tokio::test(start_paused = true)]
    async fn hanging_retry_still_shows_reconnecting() {
        let steps = vec![snapshot("q"), Events(Err(offline())), Hang];
        let o = play(steps, None, None).await;
        assert!((o.when("Reconnecting") - 5.0).abs() < 0.01);
    }

    #[tokio::test(start_paused = true)]
    async fn offline_at_start_keeps_trying() {
        let steps = vec![
            Register(Err(offline())),
            Register(Err(offline())),
            snapshot("q"),
        ];
        let o = play(steps, None, None).await;
        assert_eq!(o.log(), ["Connecting", "snapshot", "Live"]);
    }

    #[tokio::test(start_paused = true)]
    async fn expired_queue_loads_a_new_snapshot() {
        let steps = vec![
            snapshot("old"),
            events(&[7]),
            Events(Err(api("BAD_EVENT_QUEUE_ID"))),
            snapshot("new"),
            events(&[0]),
        ];
        let o = play(steps, None, None).await;
        let again = ["Connecting", "snapshot", "Live", "0"];
        assert_eq!(o.log()[..4], ["Connecting", "snapshot", "Live", "7"]);
        assert_eq!(o.log()[4..], again);
        assert_eq!(o.calls()[4], "events new -1");
    }

    #[tokio::test(start_paused = true)]
    async fn unusable_events_load_a_new_snapshot() {
        let unreadable = Error::Malformed {
            status: 200,
            detail: "event".into(),
        };
        for (step, refuse) in [(Events(Err(unreadable)), None), (events(&[3, 4]), Some(3))] {
            let o = play(vec![snapshot("a"), step, snapshot("b")], None, refuse).await;
            assert_eq!(o.calls()[2..], ["register", "events b -1"]);
            assert!(!o.log().contains(&"4"));
            assert_eq!(*o.log().last().unwrap(), "Live");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn always_broken_state_does_not_spin() {
        let steps = (0..500).flat_map(|_| [snapshot("q"), events(&[0])]);
        let o = play(steps.collect(), None, Some(0)).await;
        assert!(o.calls.len() < 300, "{} requests", o.calls.len());
    }

    #[tokio::test(start_paused = true)]
    async fn revoked_key_and_old_server_end_it() {
        let revoked = || Error::Unauthorized {
            code: "INVALID_API_KEY".into(),
            msg: String::new(),
        };
        let o = play(vec![Register(Err(revoked()))], None, None).await;
        assert!(o.finished);
        assert_eq!(o.log(), ["Connecting", "LoggedOut"]);

        let o = play(vec![snapshot("q"), Events(Err(revoked()))], None, None).await;
        assert!(o.finished);
        assert_eq!(*o.log().last().unwrap(), "LoggedOut");

        let old = Error::UnsupportedServer { feature_level: 400 };
        let o = play(vec![Register(Err(old))], None, None).await;
        assert!(o.finished);
        assert_eq!(o.log()[1], "UnsupportedServer { feature_level: 400 }");
    }

    #[tokio::test(start_paused = true)]
    async fn waits_as_long_as_the_rate_limit_says() {
        let limited = Error::RateLimited {
            retry_after: Some(Duration::from_secs(28)),
        };
        let o = play(vec![snapshot("q"), Events(Err(limited)), Hang], None, None).await;
        assert!((o.calls[2].0 - 28.0).abs() < 0.01);
    }

    #[tokio::test(start_paused = true)]
    async fn waking_up_retries_at_once() {
        // during a hanging request
        let o = play(vec![snapshot("q"), Hang, events(&[0])], Some(60.0), None).await;
        assert_eq!(o.calls()[2], "events q -1 now");
        assert!((o.calls[2].0 - 60.0).abs() < 0.01);
        assert_eq!(o.log(), ["Connecting", "snapshot", "Live", "0"]);

        // during a pause
        let limited = Error::RateLimited {
            retry_after: Some(Duration::from_secs(200)),
        };
        let steps = vec![snapshot("q"), Events(Err(limited)), events(&[0])];
        let o = play(steps, Some(60.0), None).await;
        assert!((o.calls[2].0 - 60.0).abs() < 0.01);
    }

    #[tokio::test(start_paused = true)]
    async fn suspended_makes_no_requests_and_catches_up_on_resume() {
        let server = Script {
            steps: Mutex::new(vec![snapshot("q"), Hang, events(&[0]), Hang].into()),
            calls: Mutex::default(),
        };
        let wake = Notify::new();
        let (sus_tx, mut sus_rx) = watch::channel(false);
        let mut received = vec![];
        let on_update = |update: Update| {
            if let Update::Event(e) = update {
                received.push(e.id);
            }
            Ok(())
        };
        let driver = async {
            sleep(Duration::from_secs(1)).await;
            sus_tx.send_replace(true);
            sleep(Duration::from_secs(120)).await;
            sus_tx.send_replace(false);
            wake.notify_one();
            sleep(Duration::from_secs(1)).await;
        };
        tokio::select! {
            () = run(&server, &wake, &mut sus_rx, on_update) => {}
            () = driver => {}
        }
        let calls = server.calls.into_inner().unwrap();
        // register + 1 hanging poll before suspend, then 0 calls for 120s, then 1 immediate non-blocking poll on resume + next hang
        assert_eq!(calls[0].1, "register");
        assert_eq!(calls[1].1, "events q -1");
        assert_eq!(calls[2].1, "events q -1 now");
        assert_eq!(received, vec![0]);
    }

    #[test]
    fn a_closed_connection_sends_nothing() {
        let session = outbox::tests::session();
        let mut waiting = Outbox::load(session.clone(), 1).unwrap();
        let to_self = TimelineTarget::Dm { user_ids: vec![] };
        waiting
            .add(to_self, "text".into(), false, 0, |_| Ok(()))
            .unwrap();
        let realm = "https://a.example/".parse().unwrap();
        let accounts = Arc::new(Accounts::new(session.clone()));
        let composers = Arc::new(Composers::new(session));
        let live = Live::new(1, realm, accounts, composers, waiting);
        let live = &mut *live.lock();
        let Register(Ok(snapshot)) = snapshot("q") else {
            unreachable!()
        };
        live.update(&Update::Snapshot(Box::new(snapshot))).unwrap();
        live.update(&Update::State(ConnectionState::Live)).unwrap();
        live.is_closed = true;
        assert!(live.next_message().is_none());
        live.is_closed = false;
        assert!(live.next_message().is_some());
    }

    /// Restarts the dev server, so it only runs when asked for:
    /// `ZULIP_LIVE=1 cargo nextest run -p zooslick-core --run-ignored only`
    #[test]
    #[ignore = "restarts the dev server"]
    fn live_server_restart() {
        use futures_executor::block_on;

        let core = crate::tests::core_with(Default::default());
        let login = core.login_password(
            "zulip.localhost:8443".into(),
            "bob@zooslick.test".into(),
            "zooslick-dev-password".into(),
        );
        let account = block_on(login).unwrap();
        let states = core.connect(account.id).unwrap();
        let next = || {
            let state = block_on(states.recv()).unwrap();
            println!("{state:?}");
            state
        };
        assert_eq!(next(), ConnectionState::Connecting);
        assert_eq!(next(), ConnectionState::Live);

        let restart = std::process::Command::new("docker")
            .args([
                "compose",
                "-f",
                "dev/zulip/compose.yaml",
                "restart",
                "zulip",
            ])
            .status();
        assert!(restart.unwrap().success());
        assert_eq!(next(), ConnectionState::Reconnecting);
        while next() != ConnectionState::Live {}

        core.disconnect(account.id);
        assert!(block_on(async {
            while states.recv().await.is_ok() {}
            states.is_closed()
        }));
    }
}
