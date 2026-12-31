//! Drafts on this device and on the server. Zulip's own web app keeps its drafts to itself
//! (as of 13.5), so the server has those of Zooslick and of other apps that do the same.

use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use rusqlite::Connection;
use tokio::{
    sync::{Notify, watch},
    time::{sleep, timeout},
};
use url::Url;
use zooslick_api::{Client, Draft as Theirs, DraftType, Effect, Error};

use super::{ListDiff, TimelineTarget, Title, diff::Listener, message::title, timeline};
use crate::{
    Core, Result,
    store::{
        Conversation, Store,
        drafts::{self, Draft, Saved, key},
    },
    sync::{Live, LiveData},
};

/// Not with every pause while someone writes: the server allows few requests per minute.
const PUSH_AFTER: Duration = Duration::from_secs(3);
/// After an error that may go away.
const TRY_AGAIN: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum DraftId {
    /// In a conversation on this device.
    Here(String),
    /// Only on the server: it has no conversation, or that has another draft here.
    Server(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct DraftRow {
    pub id: DraftId,
    /// `None` if nobody was chosen yet.
    pub target: Option<TimelineTarget>,
    pub place: Option<Title>,
    /// The text, then a link for each file.
    pub text: String,
    /// In seconds since 1970.
    pub updated_at: i64,
}

impl Core {
    /// All drafts, the last changed one first. The first update holds the first rows; it ends
    /// when the account is disconnected or connected again.
    pub fn drafts(
        &self,
        account_id: i64,
    ) -> Result<async_channel::Receiver<Vec<ListDiff<DraftRow>>>> {
        self.with_live(account_id, |live| {
            let (listener, updates) = Listener::new();
            live.drafts.listeners.push(listener);
            Ok(updates)
        })
    }

    pub fn delete_draft(&self, account_id: i64, id: &DraftId) -> Result<()> {
        match id {
            DraftId::Here(key) => self.composers.delete_draft(account_id, key)?,
            DraftId::Server(id) => {
                drafts::delete_later(&self.session.db.lock(), account_id, *id)?;
                self.session.drafts_changed.send_replace(());
            }
        }
        self.with_live(account_id, |live| {
            live.read_drafts();
            Ok(())
        })
    }
}

/// What the server gets.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Push {
    Delete(u64),
    Create(Text),
    Edit(u64, Text),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Text {
    key: String,
    body: String,
}

impl Text {
    fn version(&self) -> String {
        Saved::version(&self.key, &self.body)
    }
}

/// Of one account.
#[derive(Default)]
pub(crate) struct DraftSync {
    /// Those in the database.
    saved: Vec<Saved>,
    deleted: Vec<u64>,
    /// The versions that we sent of each draft, and the one before. Until the echo of the last
    /// one comes, the server's draft in the store can be any of them.
    pushed: HashMap<u64, Vec<String>>,
    /// Made by us, but the event did not come yet.
    unseen: HashSet<u64>,
    /// Deleted by us, but the event did not come yet.
    gone: HashSet<u64>,
    /// The server does not want these.
    refused: HashSet<Text>,
    pub wake: Arc<Notify>,
    listeners: Vec<Listener<DraftRow>>,
}

fn target(draft: &Theirs, self_id: u64) -> Option<TimelineTarget> {
    let place = match (draft.kind, &draft.to[..]) {
        (DraftType::Channel, [id]) => Conversation::topic(*id, &*draft.topic),
        (DraftType::Direct, ids) if !ids.is_empty() => Conversation::dm(ids.to_vec(), self_id),
        _ => return None,
    };
    TimelineTarget::of(place)
}

/// `None` if the server cannot keep it.
fn theirs(saved: &Saved, self_id: u64) -> Option<Theirs> {
    let (kind, to, topic) = match &saved.target {
        TimelineTarget::Topic { channel_id, topic } => {
            (DraftType::Channel, vec![*channel_id], topic.clone())
        }
        TimelineTarget::Dm { user_ids } if user_ids.is_empty() => {
            (DraftType::Direct, vec![self_id], String::new())
        }
        TimelineTarget::Dm { user_ids } => (DraftType::Direct, user_ids.clone(), String::new()),
        TimelineTarget::NewThread { .. } => return None,
    };
    Some(Theirs {
        id: None,
        kind,
        to,
        topic,
        content: saved.draft.body(),
        timestamp: Some(saved.updated_at as f64),
    })
}

/// As the server keeps it.
fn normal(content: &str) -> &str {
    content.trim_end().trim_start_matches('\n')
}

impl DraftSync {
    /// Brings the drafts of this device in line with those of the server. No text is lost: if
    /// both changed, they become two drafts.
    pub fn reconcile(
        &mut self,
        db: &Connection,
        account_id: i64,
        store: &Store,
    ) -> rusqlite::Result<()> {
        if !store.settings.enable_drafts_synchronization {
            self.pushed.clear();
            self.unseen.clear();
            self.gone.clear();
            return drafts::unlink_all(db, account_id);
        }
        self.unseen.retain(|id| !store.drafts.contains_key(id));
        let mut deleted = drafts::deleted(db, account_id)?;
        for id in &deleted {
            if !store.drafts.contains_key(id) && !self.unseen.contains(id) {
                drafts::is_deleted(db, account_id, *id)?;
                self.gone.remove(id);
            }
        }
        deleted.sort_unstable();

        let mut linked = HashSet::new();
        for row in drafts::all(db, account_id)? {
            let Some(id) = row.server_id else {
                continue;
            };
            let Some(draft) = store.drafts.get(&id) else {
                match (self.unseen.contains(&id), row.is_synced()) {
                    (true, _) => {}
                    // sent or deleted elsewhere
                    (false, true) => drafts::forget(db, account_id, &row.key)?,
                    (false, false) => drafts::link(db, account_id, &row.key, None)?,
                }
                continue;
            };
            let place = target(draft, store.user_id);
            let place = place.map_or(String::new(), |t| key(&t.place(store.user_id)));
            let theirs = Saved::version(&place, normal(&draft.content));
            let ours = Saved::version(&row.key, &row.draft.body());
            if theirs == ours || row.is_base(&theirs) {
                drafts::link(db, account_id, &row.key, Some((id, &theirs)))?;
                self.pushed.remove(&id);
                linked.insert(id);
            } else if self.pushed.get(&id).is_some_and(|p| p.contains(&theirs)) {
                linked.insert(id);
            } else {
                // somebody else's, and so is all that follows
                self.pushed.remove(&id);
                match row.is_synced() {
                    // takes its place again below
                    true => drafts::forget(db, account_id, &row.key)?,
                    false => drafts::link(db, account_id, &row.key, None)?,
                }
            }
        }

        let mut others: Vec<_> = store.drafts.iter().collect();
        others.retain(|(id, _)| !linked.contains(*id) && deleted.binary_search(id).is_err());
        others.sort_by_key(|(id, draft)| Reverse((draft.timestamp.unwrap_or(0.) as i64, **id)));
        for (id, draft) in others {
            let Some(target) = target(draft, store.user_id) else {
                continue;
            };
            let key = key(&target.place(store.user_id));
            let row = drafts::find(db, account_id, &key)?;
            let is_same =
                |row: &Saved| row.server_id.is_none() && row.draft.body() == normal(&draft.content);
            match &row {
                None => {
                    let text = Draft {
                        text: draft.content.clone(),
                        files: vec![],
                    };
                    let time = draft.timestamp.unwrap_or(0.) as i64;
                    drafts::save(db, account_id, store.user_id, &target, &text, time)?;
                }
                Some(row) if is_same(row) => {}
                Some(_) => continue,
            }
            let version = Saved::version(&key, normal(&draft.content));
            drafts::link(db, account_id, &key, Some((*id, &version)))?;
        }
        Ok(())
    }

    /// Call this before the request.
    fn pushes(&mut self, id: u64, text: &Text) {
        let row = self.saved.iter().find(|row| row.server_id == Some(id));
        let before = row.and_then(|row| row.base.clone());
        let pushed = self.pushed.entry(id).or_default();
        pushed.extend(before);
        pushed.push(text.version());
    }

    fn next(&self, store: &Store) -> Option<Push> {
        if !store.settings.enable_drafts_synchronization {
            return None;
        }
        let mut deleted = self.deleted.iter();
        if let Some(id) = deleted.find(|id| !self.gone.contains(id)) {
            return Some(Push::Delete(*id));
        }
        self.saved
            .iter()
            .filter(|row| !row.is_synced())
            .find_map(|row| {
                let body = theirs(row, store.user_id)?.content;
                // the server would cut it off
                let fits = body.chars().count() <= store.realm.limits.max_message_length;
                let text = Text {
                    key: row.key.clone(),
                    body,
                };
                (fits && !self.refused.contains(&text)).then_some(match row.server_id {
                    Some(id) => Push::Edit(id, text),
                    None => Push::Create(text),
                })
            })
    }

    /// `Ok` has the id of a new draft. Returns whether to go on at once.
    fn answered(
        &mut self,
        db: &Connection,
        account_id: i64,
        store: &Store,
        push: Push,
        answer: std::result::Result<Option<u64>, Error>,
    ) -> rusqlite::Result<bool> {
        let is_refused = match &answer {
            Ok(_) => false,
            Err(e) if e.effect() == Effect::Refused => true,
            Err(_) => return Ok(false),
        };
        let is_missing = matches!(&answer, Err(Error::Api { status: 404, .. }));
        match (push, answer) {
            (Push::Delete(id), _) => {
                self.gone.insert(id);
                if !store.drafts.contains_key(&id) && !self.unseen.contains(&id) {
                    drafts::is_deleted(db, account_id, id)?;
                }
            }
            (Push::Create(text), Ok(Some(id))) => {
                if !store.drafts.contains_key(&id) {
                    self.unseen.insert(id);
                }
                let row = drafts::find(db, account_id, &text.key)?;
                let version = text.version();
                match row.filter(|row| row.server_id.is_none_or(|known| known == id)) {
                    Some(_) => drafts::link(db, account_id, &text.key, Some((id, &version)))?,
                    // sent or deleted meanwhile
                    None => drafts::delete_later(db, account_id, id)?,
                }
                self.pushed.insert(id, vec![version]);
            }
            (Push::Edit(id, text), Err(_)) if is_missing => {
                let row = drafts::find(db, account_id, &text.key)?;
                if row.is_some_and(|row| row.server_id == Some(id)) {
                    drafts::link(db, account_id, &text.key, None)?;
                }
            }
            (Push::Create(text) | Push::Edit(_, text), _) if is_refused => {
                self.refused.insert(text);
            }
            (Push::Edit(id, text), _) => {
                let row = drafts::find(db, account_id, &text.key)?;
                if row.is_some_and(|row| row.server_id == Some(id)) {
                    let version = text.version();
                    drafts::link(db, account_id, &text.key, Some((id, &version)))?;
                }
            }
            (Push::Create(_), _) => {}
        }
        Ok(true)
    }

    fn rows(&self, store: &Store, realm: &Url) -> Vec<DraftRow> {
        let linked: HashSet<_> = self.saved.iter().filter_map(|row| row.server_id).collect();
        let place = |target: &Option<TimelineTarget>| {
            let target = target.as_ref()?;
            Some(title(store, realm, target))
        };
        let here = self.saved.iter().map(|row| {
            let target = Some(row.target.clone());
            DraftRow {
                id: DraftId::Here(row.key.clone()),
                place: place(&target),
                target,
                text: row.draft.body(),
                updated_at: row.updated_at,
            }
        });
        let others = store.drafts.iter();
        let others = others.filter(|(id, _)| !linked.contains(id) && !self.deleted.contains(id));
        let others = others.map(|(id, draft)| {
            let target = target(draft, store.user_id);
            DraftRow {
                id: DraftId::Server(*id),
                place: place(&target),
                target,
                text: draft.content.clone(),
                updated_at: draft.timestamp.unwrap_or(0.) as i64,
            }
        });
        let mut rows: Vec<_> = here.chain(others).collect();
        rows.sort_by_key(|row| Reverse(row.updated_at));
        rows
    }

    pub fn close(&mut self) {
        self.listeners.clear();
    }

    pub fn count(&self, store: &Store) -> u32 {
        let linked = self.saved.iter().filter_map(|row| row.server_id);
        let known: HashSet<_> = linked.chain(self.deleted.iter().copied()).collect();
        let others = store.drafts.keys().filter(|id| !known.contains(id));
        (self.saved.len() + others.count()) as u32
    }

    pub fn publish(&mut self, store: &Store, realm: &Url) {
        if self.next(store).is_some() {
            self.wake.notify_one();
        }
        if !self.listeners.is_empty() {
            let rows = self.rows(store, realm);
            self.listeners
                .retain_mut(|list| list.publish(&rows, |row| row.id.clone()));
        }
    }
}

impl LiveData {
    /// After the database changed.
    pub(crate) fn read_drafts(&mut self) {
        let db = self.session().db.lock();
        let account_id = self.account_id();
        let read = drafts::all(&db, account_id)
            .and_then(|saved| Ok((saved, drafts::deleted(&db, account_id)?)));
        drop(db);
        match read {
            Ok((saved, deleted)) => {
                self.drafts.saved = saved;
                self.drafts.deleted = deleted;
            }
            Err(e) => tracing::error!("cannot read drafts: {e}"),
        }
    }

    fn next_push(&mut self) -> Option<(Push, Option<Theirs>)> {
        self.read_drafts();
        let store = self.store.as_ref().filter(|_| self.is_live())?;
        let push = self.drafts.next(store)?;
        let text = match &push {
            Push::Delete(_) => return Some((push, None)),
            Push::Create(text) => text,
            Push::Edit(id, text) => {
                self.drafts.pushes(*id, text);
                text
            }
        };
        let row = self.drafts.saved.iter().find(|row| row.key == text.key)?;
        let draft = theirs(row, store.user_id)?;
        Some((push, Some(draft)))
    }

    fn push_answered(
        &mut self,
        push: Push,
        answer: std::result::Result<Option<u64>, Error>,
    ) -> bool {
        let (session, account_id) = (self.session().clone(), self.account_id());
        let Some(store) = &self.store else {
            return false;
        };
        let answered = self
            .drafts
            .answered(&session.db.lock(), account_id, store, push, answer);
        self.read_drafts();
        self.publish();
        answered.unwrap_or_else(|e| {
            tracing::error!("cannot note that a draft is on the server: {e}");
            false
        })
    }
}

/// Tells the server what changed here, for as long as the connection exists.
pub(crate) async fn sync_drafts(
    client: Client,
    live: Arc<Live>,
    mut changed: watch::Receiver<()>,
    wake: Arc<Notify>,
) {
    let show = || {
        let live = &mut *live.lock();
        live.read_drafts();
        live.publish();
    };
    loop {
        tokio::select! {
            result = changed.changed() => if result.is_err() { return },
            () = wake.notified() => {}
        }
        show();
        while let Ok(result) = timeout(PUSH_AFTER, changed.changed()).await {
            if result.is_err() {
                return;
            }
            show();
        }
        loop {
            let next = live.lock().next_push();
            let Some((push, draft)) = next else {
                break;
            };
            let answer = timeline::waiting_out_limits(|| async {
                match (&push, &draft) {
                    (Push::Delete(id), _) => client.delete_draft(*id).await.map(|()| None),
                    (Push::Create(_), Some(draft)) => client.create_draft(draft).await.map(Some),
                    (Push::Edit(id, _), Some(draft)) => {
                        client.edit_draft(*id, draft).await.map(|()| None)
                    }
                    (_, None) => Ok(None),
                }
            });
            let answer = answer.await;
            if let Err(e) = &answer {
                tracing::warn!("cannot keep a draft on the server: {e}");
            }
            if !live.lock().push_answered(push, answer) {
                sleep(TRY_AGAIN).await;
            }
        }
    }
}

#[cfg(test)]
mod tests;
