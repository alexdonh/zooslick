//! What the server had, for when it cannot be reached. Only shown until the server answers, and
//! nothing here may stop the rest: what cannot be read or written is left out.
//!
//! Each event queue is a generation. While one lasts, its events keep the messages right that it
//! brought. After it, changes were missed, so what is older only counts as possibly outdated.

use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, Result, params};
use zooslick_api::{EventData, Message, Snapshot};

use super::{Conversation, Store, ThreadRoots, TopicKey, drafts, outbox::now};
use crate::{
    session::Session,
    vm::{amend, topic_move},
};

/// Messages per account. The oldest go first.
const KEEP: u32 = 20_000;
/// Messages of one conversation, to write and to read at once.
const AT_ONCE: usize = 500;
const DAY: i64 = 24 * 60 * 60;

pub(crate) struct Cache {
    session: Arc<Session>,
    account_id: i64,
    /// Nothing is written without one: before the first snapshot, or after a failure, which
    /// could leave gaps.
    pub generation: Option<i64>,
}

/// Where the rows of a conversation are.
struct Place {
    key: String,
    channel: Option<u64>,
    /// `None` for a whole channel.
    topic: Option<String>,
    dm: Option<String>,
}

impl Place {
    /// `None` for a new thread, which has no messages. The main messages of a channel stand for
    /// all of it, as in [`crate::vm::TimelineTarget`].
    fn of(place: &Conversation) -> Option<Self> {
        let key = drafts::key(place);
        let (channel, topic, dm) = match place {
            Conversation::Topic(id, topic) if topic.name.is_empty() => (Some(*id), None, None),
            Conversation::Topic(id, topic) => (Some(*id), Some(topic.folded().to_owned()), None),
            Conversation::Dm(_) => (None, None, Some(key.clone())),
            Conversation::NewThread(_) => return None,
        };
        Some(Self {
            key,
            channel,
            topic,
            dm,
        })
    }

    /// Itself, and the channel of a topic.
    fn all_of(place: &Conversation) -> impl Iterator<Item = Self> {
        let channel = match place {
            Conversation::Topic(id, topic) if !topic.name.is_empty() => {
                Self::of(&Conversation::topic(*id, ""))
            }
            _ => None,
        };
        Self::of(place).into_iter().chain(channel)
    }
}

/// Goes with `account_id`, `channel`, `topic` and `dm` as the first parameters.
const HERE: &str = "account_id = ?1 AND channel_id IS ?2 AND (?3 IS NULL OR topic_key = ?3)
    AND dm_key IS ?4";

/// Returns the new generation.
pub(crate) fn save_snapshot(
    session: &Session,
    account_id: i64,
    snapshot: &Snapshot,
) -> Option<i64> {
    let mut snapshot = snapshot.clone();
    // Of no use later, or wrong: nobody is known to be there, and drafts have their own table.
    snapshot.queue_id.clear();
    snapshot.presences.clear();
    snapshot.drafts.clear();
    for key in [
        &mut snapshot.giphy_api_key,
        &mut snapshot.tenor_api_key,
        &mut snapshot.klipy_api_key,
    ] {
        key.clear();
    }
    let json = serde_json::to_string(&snapshot).expect("it came as JSON");
    let generation = session.db.lock().query_row(
        "INSERT INTO snapshot (account_id, json, saved_at, generation) VALUES (?1, ?2, ?3, 1)
         ON CONFLICT (account_id) DO UPDATE SET
            json = excluded.json, saved_at = excluded.saved_at, generation = generation + 1
         RETURNING generation",
        params![account_id, json, now()],
        |row| row.get(0),
    );
    generation
        .inspect_err(|e| tracing::error!("cannot save the state of the account: {e}"))
        .ok()
}

/// What the last run knew. `None` if there is nothing usable.
pub(crate) fn saved_store(session: &Session, account_id: i64) -> Option<Store> {
    let read = || {
        let db = session.db.lock();
        let sql = "SELECT json FROM snapshot WHERE account_id = ?1";
        let json: Option<String> = db
            .query_row(sql, [account_id], |row| row.get(0))
            .optional()?;
        let mut roots = ThreadRoots::default();
        let sql = "SELECT channel_id, topic_key, root_id FROM thread_root WHERE account_id = ?1";
        let mut query = db.prepare(sql)?;
        let mut rows = query.query([account_id])?;
        while let Some(row) = rows.next()? {
            roots.set(
                row.get(0)?,
                TopicKey::new(row.get::<_, String>(1)?),
                row.get(2)?,
            );
        }
        Ok::<_, rusqlite::Error>((json, roots))
    };
    let (json, roots) = read()
        .inspect_err(|e| tracing::error!("cannot read the saved state: {e}"))
        .ok()?;
    let snapshot: Snapshot = serde_json::from_str(&json?)
        // its fields can change with a new version of the app
        .inspect_err(|e| tracing::warn!("the saved state is of no use: {:?}", e.classify()))
        .ok()?;
    let mut store = Store::new(snapshot);
    store.thread_roots = roots.doubted();
    Some(store)
}

/// The newest messages of a conversation without a gap, oldest first. Without those that were
/// sent before `since`.
pub(crate) fn saved_messages(
    session: &Session,
    account_id: i64,
    place: &Conversation,
    since: i64,
) -> Vec<Message> {
    let Some(place) = Place::of(place) else {
        return vec![];
    };
    let read = || {
        let db = session.db.lock();
        let mut query = db.prepare(&format!(
            "SELECT json FROM messages WHERE {HERE} AND ts >= ?6
                AND id >= (SELECT oldest FROM cached_range WHERE account_id = ?1 AND place = ?5)
                AND id <= (SELECT newest FROM cached_range WHERE account_id = ?1 AND place = ?5)
             ORDER BY id DESC LIMIT ?7"
        ))?;
        let params = params![
            account_id,
            place.channel,
            place.topic,
            place.dm,
            place.key,
            since,
            AT_ONCE
        ];
        let rows = query.query_map(params, |row| row.get(0))?;
        rows.collect::<Result<Vec<String>>>()
    };
    let rows = read().unwrap_or_else(|e| {
        tracing::error!("cannot read saved messages: {e}");
        vec![]
    });
    let messages = rows.iter().rev().map(|json| serde_json::from_str(json));
    // one that is left out would be a gap
    messages
        .collect::<serde_json::Result<_>>()
        .unwrap_or_default()
}

impl Cache {
    pub fn new(session: Arc<Session>, account_id: i64) -> Self {
        Self {
            session,
            account_id,
            generation: None,
        }
    }

    pub fn session(&self) -> &Arc<Session> {
        &self.session
    }

    pub fn account_id(&self) -> i64 {
        self.account_id
    }

    /// All or nothing. After a failure nothing more is written until the next snapshot.
    fn write(&mut self, write: impl FnOnce(&Connection, i64, i64) -> Result<()>) {
        let Some(generation) = self.generation else {
            return;
        };
        let mut db = self.session.db.lock();
        let result = db.transaction().and_then(|db| {
            write(&db, self.account_id, generation)?;
            db.commit()
        });
        drop(db);
        if let Err(e) = result {
            tracing::error!("cannot save messages: {e}");
            self.generation = None;
        }
    }

    /// With a new snapshot: forgets what we may not see any more, and what is too old or too
    /// much.
    pub fn begin(&mut self, generation: Option<i64>, store: &Store) {
        self.generation = generation;
        self.write(|db, account_id, _| {
            let mut query = db.prepare(
                "SELECT channel_id FROM messages WHERE account_id = ?1 AND channel_id NOT NULL
                 UNION SELECT channel_id FROM cached_range
                    WHERE account_id = ?1 AND channel_id NOT NULL
                 UNION SELECT channel_id FROM thread_root WHERE account_id = ?1",
            )?;
            let channels = query.query_map([account_id], |row| row.get(0))?;
            for channel in channels.collect::<Result<Vec<u64>>>()? {
                if store.channels.subscribed.contains_key(&channel) {
                    expire(db, account_id, Some(channel), store)?;
                } else {
                    forget_channel(db, account_id, channel)?;
                }
            }
            expire(db, account_id, None, store)?;
            trim(db, account_id, KEEP)
        });
    }

    /// `messages` are those of the conversation from its first one to its last, by id, without a
    /// gap. Nothing is before them if `found_oldest`, nor after them if `found_newest`.
    pub fn save<'a>(
        &mut self,
        place: &Conversation,
        messages: impl DoubleEndedIterator<Item = &'a Message>,
        found_oldest: bool,
        found_newest: bool,
        store: &Store,
    ) {
        let Some(here) = Place::of(place) else {
            return;
        };
        // events come only from there, so nothing else stays current
        let has_events = |id| store.channels.subscribed.contains_key(&id);
        if !here.channel.is_none_or(has_events) {
            return;
        }
        // ponytail: writes all of them each time; only what is new if that takes too long
        let mut messages = messages.rev();
        let recent: Vec<_> = messages.by_ref().take(AT_ONCE).collect();
        let is_all = found_oldest && messages.next().is_none();
        let newest = recent.first().map_or(0, |message| message.id);
        let oldest = recent.last().filter(|_| !is_all);
        let oldest = oldest.map_or(0, |message| message.id);
        self.write(|db, account_id, generation| {
            // New messages do not follow on those from the middle, so events must not extend
            // them, and what reaches the end is worth more.
            let range_generation = if found_newest { generation } else { 0 };
            if !found_newest {
                let sql = "SELECT 1 FROM cached_range
                    WHERE account_id = ?1 AND place = ?2 AND generation = ?3";
                if db
                    .prepare(sql)?
                    .exists(params![account_id, here.key, generation])?
                {
                    return Ok(());
                }
            }
            let last = if found_newest {
                i64::MAX as u64
            } else {
                newest
            };
            db.execute(
                &format!("DELETE FROM messages WHERE {HERE} AND id BETWEEN ?5 AND ?6"),
                params![account_id, here.channel, here.topic, here.dm, oldest, last],
            )?;
            for message in recent {
                insert(db, account_id, generation, message, store.user_id)?;
            }
            // More was there already if it is of the same generation. Those from the middle also
            // join what is older, as both only count as possibly outdated.
            db.execute(
                "INSERT INTO cached_range VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (account_id, place) DO UPDATE SET
                    oldest = iif(generation = excluded.generation AND generation > 0
                                    OR excluded.generation = 0 AND newest >= excluded.oldest
                                        AND oldest <= excluded.newest,
                                 min(oldest, excluded.oldest), excluded.oldest),
                    newest = iif(excluded.generation = 0 AND newest >= excluded.oldest
                                    AND oldest <= excluded.newest,
                                 max(newest, excluded.newest), excluded.newest),
                    generation = excluded.generation",
                params![
                    account_id,
                    here.key,
                    here.channel,
                    oldest,
                    newest,
                    range_generation
                ],
            )?;
            if let Some(channel) = here.channel {
                save_roots(db, account_id, channel, store)?;
            }
            trim(db, account_id, KEEP)
        });
    }

    /// `store` has seen the event already.
    pub fn event(&mut self, event: &EventData, store: &Store) {
        match event {
            EventData::Message { message, flags, .. } => {
                let Ok(place) = Conversation::of(message, store.user_id) else {
                    return;
                };
                self.write(|db, account_id, generation| {
                    let mut is_wanted = false;
                    for place in Place::all_of(&place) {
                        let changed = extend(db, account_id, generation, &place, message.id)?;
                        is_wanted |= changed;
                    }
                    if !is_wanted {
                        return Ok(());
                    }
                    let mut message = message.clone();
                    if let Some((known, true)) = find(db, account_id, generation, message.id)? {
                        // from a page that was made later than this event
                        message = known;
                    }
                    message.flags.clone_from(flags);
                    insert(db, account_id, generation, &message, store.user_id)
                });
            }
            EventData::UpdateMessage { message_id, .. } => {
                self.amend(&[*message_id], event, store);
                self.relocate(event, store);
            }
            EventData::FlagsAdded {
                messages: ids,
                all: false,
                ..
            }
            | EventData::FlagsRemoved { messages: ids, .. } => self.amend(ids, event, store),
            EventData::FlagsAdded { all: true, .. } => {
                let mut ids = vec![];
                self.write(|db, account_id, _| {
                    let sql = "SELECT id FROM messages WHERE account_id = ?1";
                    let mut query = db.prepare(sql)?;
                    ids = query
                        .query_map([account_id], |row| row.get(0))?
                        .collect::<Result<_>>()?;
                    Ok(())
                });
                self.amend(&ids, event, store);
            }
            EventData::ReactionAdded { message_id, .. }
            | EventData::ReactionRemoved { message_id, .. }
            | EventData::Submessage { message_id, .. } => {
                self.amend(&[*message_id], event, store);
            }
            EventData::DeleteMessage {
                message_ids,
                stream_id,
                ..
            } => self.write(|db, account_id, _| {
                let sql = "DELETE FROM messages WHERE account_id = ?1 AND id = ?2";
                let mut delete = db.prepare(sql)?;
                for id in message_ids {
                    delete.execute([account_id, *id as i64])?;
                }
                match stream_id {
                    Some(channel) => save_roots(db, account_id, *channel, store),
                    None => Ok(()),
                }
            }),
            EventData::ChannelsRemoved { stream_ids } => self.forget(stream_ids),
            EventData::SubscriptionsRemoved { subscriptions } => {
                let ids: Vec<_> = subscriptions.iter().map(|s| s.stream_id).collect();
                self.forget(&ids);
            }
            _ => {}
        }
    }

    fn forget(&mut self, channels: &[u64]) {
        self.write(|db, account_id, _| {
            for channel in channels {
                forget_channel(db, account_id, *channel)?;
            }
            Ok(())
        });
    }

    fn amend(&mut self, ids: &[u64], event: &EventData, store: &Store) {
        self.write(|db, account_id, generation| {
            for id in ids {
                if let Some((mut message, is_current)) = find(db, account_id, generation, *id)? {
                    amend(&mut message, event);
                    // one event does not make up for those that were missed
                    let generation = if is_current { generation } else { 0 };
                    insert(db, account_id, generation, &message, store.user_id)?;
                }
            }
            Ok(())
        });
    }

    fn relocate(&mut self, event: &EventData, store: &Store) {
        let Some(moved) = topic_move(event) else {
            return;
        };
        let to = moved.to.place(store.user_id);
        let (Conversation::Topic(from_channel, _), Conversation::Topic(channel, topic)) =
            (&moved.from, &to)
        else {
            return;
        };
        self.write(|db, account_id, generation| {
            for id in moved.message_ids {
                let mut is_known = false;
                if let Some((mut message, is_current)) = find(db, account_id, generation, *id)? {
                    message.stream_id = Some(*channel);
                    message.subject.clone_from(&topic.name);
                    is_known = is_current;
                    let generation = if is_current { generation } else { 0 };
                    insert(db, account_id, generation, &message, store.user_id)?;
                }
                for place in Place::all_of(&to) {
                    if is_known {
                        extend(db, account_id, generation, &place, *id)?;
                    } else {
                        // one is missing there now
                        db.execute(
                            "DELETE FROM cached_range
                             WHERE account_id = ?1 AND place = ?2 AND oldest <= ?3
                                AND generation = ?4",
                            params![account_id, place.key, id, generation],
                        )?;
                    }
                }
            }
            save_roots(db, account_id, *from_channel, store)?;
            save_roots(db, account_id, *channel, store)
        });
    }
}

/// Makes room for a new message at the end if everything before it is there. Whether the
/// message belongs to what is saved of this place.
fn extend(db: &Connection, account_id: i64, generation: i64, to: &Place, id: u64) -> Result<bool> {
    let changed = db.execute(
        "UPDATE cached_range SET newest = max(newest, ?4)
         WHERE account_id = ?1 AND place = ?2 AND generation = ?3 AND oldest <= ?4",
        params![account_id, to.key, generation, id],
    )?;
    Ok(changed > 0)
}

/// With whether it is current.
fn find(
    db: &Connection,
    account_id: i64,
    generation: i64,
    id: u64,
) -> Result<Option<(Message, bool)>> {
    let mut query = db.prepare_cached(
        "SELECT json, generation = ?3 FROM messages WHERE account_id = ?1 AND id = ?2",
    )?;
    let row = query.query_row(params![account_id, id, generation], |row| {
        Ok((row.get::<_, String>(0)?, row.get(1)?))
    });
    // one that cannot be read cannot be shown either
    Ok(row
        .optional()?
        .and_then(|(json, is_current)| Some((serde_json::from_str(&json).ok()?, is_current))))
}

fn insert(
    db: &Connection,
    account_id: i64,
    generation: i64,
    message: &Message,
    self_id: u64,
) -> Result<()> {
    let place = Conversation::of(message, self_id);
    let Some(place) = place.ok().as_ref().and_then(Place::of) else {
        return Ok(());
    };
    // the main messages are a topic too
    let topic = place.topic.or(place.channel.map(|_| String::new()));
    let json = serde_json::to_string(message).expect("it came as JSON");
    let mut insert = db.prepare_cached(
        "INSERT OR REPLACE INTO messages
            (account_id, id, channel_id, topic_key, dm_key, sender_id, ts, json, generation)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )?;
    insert.execute(params![
        account_id,
        message.id,
        place.channel,
        topic,
        place.dm,
        message.sender_id,
        message.timestamp,
        json,
        generation
    ])?;
    Ok(())
}

fn save_roots(db: &Connection, account_id: i64, channel: u64, store: &Store) -> Result<()> {
    let sql = "DELETE FROM thread_root WHERE account_id = ?1 AND channel_id = ?2";
    db.execute(sql, params![account_id, channel])?;
    let mut insert = db.prepare_cached("INSERT INTO thread_root VALUES (?1, ?2, ?3, ?4)")?;
    for (topic, id) in store.thread_roots.of(channel) {
        insert.execute(params![account_id, channel, topic.folded(), id])?;
    }
    Ok(())
}

fn forget_channel(db: &Connection, account_id: i64, channel: u64) -> Result<()> {
    for table in ["messages", "cached_range", "thread_root"] {
        let sql = format!("DELETE FROM {table} WHERE account_id = ?1 AND channel_id = ?2");
        db.execute(&sql, params![account_id, channel])?;
    }
    Ok(())
}

/// The server deletes old messages without an event.
fn expire(db: &Connection, account_id: i64, channel: Option<u64>, store: &Store) -> Result<()> {
    db.execute(
        "DELETE FROM messages WHERE account_id = ?1 AND channel_id IS ?2 AND ts < ?3",
        params![account_id, channel, store.kept_since(channel, now())],
    )?;
    Ok(())
}

fn trim(db: &Connection, account_id: i64, keep: u32) -> Result<()> {
    let sql = "SELECT id FROM messages WHERE account_id = ?1 ORDER BY id DESC LIMIT 1 OFFSET ?2";
    let last = db.query_row(sql, params![account_id, keep], |row| row.get::<_, u64>(0));
    let Some(last) = last.optional()? else {
        return Ok(());
    };
    for sql in [
        "DELETE FROM messages WHERE account_id = ?1 AND id <= ?2",
        "DELETE FROM cached_range WHERE account_id = ?1 AND newest <= ?2",
        "UPDATE cached_range SET oldest = max(oldest, ?2 + 1) WHERE account_id = ?1",
    ] {
        db.execute(sql, params![account_id, last])?;
    }
    Ok(())
}

impl Store {
    /// When the oldest message was sent that the server still has, in seconds since 1970.
    pub fn kept_since(&self, channel: Option<u64>, now: i64) -> i64 {
        let channel = channel.and_then(|id| self.channels.by_id.get(&id));
        let days = channel
            .and_then(|channel| channel.message_retention_days)
            .or(self.realm.settings.realm_message_retention_days);
        match days {
            Some(days) if days >= 0 => now - days.saturating_mul(DAY),
            _ => i64::MIN,
        }
    }
}

#[cfg(test)]
mod tests;
