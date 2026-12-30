//! What someone is writing in one conversation. The app owns the text field and reports each
//! change; everything else about the message is here.

mod complete;
mod format;
mod paste;
mod snippets;
mod typing;

use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, Weak,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    time::Duration,
};

use rusqlite::Connection;
use tokio::{
    runtime::Handle,
    sync::{Notify, watch},
    time::{Instant, sleep},
};
use zooslack_api::{Client, Error, EventData, TopicsPolicy};

pub(crate) use self::complete::quality;
use self::{complete::Context, typing::Typed};
pub use self::{
    complete::{Completion, CompletionKind, Completions},
    format::{Edit, Format, format_poll, format_todo, global_time, toggle_format},
    paste::{html_to_markdown, link_over_selection},
    snippets::{MAX_SNIPPET_TITLE, SnippetRow},
};
use super::{TimelineTarget, planned::maybe_done, renames};
use crate::{
    AbortOnDrop, Core, Result,
    call::{CallProvider, provider_in as call_provider_in},
    content::{Block, parse},
    gif::{GifProvider, providers_in},
    session::Session,
    store::{
        Conversation, Store,
        drafts::{self, Draft, File},
        outbox::{destination, now},
    },
    sync::{Connections, LiveData},
};
pub(crate) use complete::{POPULAR, ZULIP, emoji_row, find_emoji};

/// A crash loses at most this much typing.
const SAVE_AFTER: Duration = Duration::from_millis(500);

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposerState {
    /// Changes when the whole topic is renamed or moved.
    pub target: TimelineTarget,
    pub attachments: Vec<Attachment>,
    /// This is a thread, and its channel takes replies too.
    pub can_copy_to_channel: bool,
    /// How many people, channels and emoji are known. Call [`Composer::complete`] again when
    /// it changes: they can come after the text.
    pub names: usize,
    /// Changes when the text did without [`Composer::edit`]. Then the text field has to take
    /// [`Composer::text`].
    pub revision: u64,
    /// A thread that does not exist yet cannot be sent later.
    pub can_schedule: bool,
    /// Whether the person can send a message here at all (even while the text field is empty).
    pub can_write: bool,
    /// GIF providers enabled by this organization; empty hides the GIF button.
    pub gif_providers: Vec<GifProvider>,
    /// Video call provider enabled by this organization; `None` hides the call button.
    pub call_provider: Option<CallProvider>,
    /// Why the message cannot be sent now.
    pub blocked: Option<Blocked>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// Signed out, or never connected. Being offline does not block.
    NotConnected,
    Empty,
    /// By so many characters.
    TooLong(usize),
    Uploading,
    /// The person has to remove the attachment that failed.
    UploadFailed,
    /// We may not write here, or the other person is gone.
    NoPermission,
    /// This channel wants a topic for each message.
    NeedsTopic,
    /// This channel has no topics.
    NoTopics,
}

impl Blocked {
    /// For people. `None` if that is plain to see.
    pub fn message(&self) -> Option<String> {
        Some(match self {
            Self::Empty | Self::Uploading => return None,
            Self::NotConnected => "You are signed out. What you write is kept.".into(),
            Self::TooLong(1) => "One character too long.".into(),
            Self::TooLong(over) => format!("{over} characters too long."),
            Self::UploadFailed => "Remove the file that failed to send this.".into(),
            Self::NoPermission => "You cannot write here.".into(),
            Self::NeedsTopic => "Messages in this channel need a topic.".into(),
            Self::NoTopics => "This channel has no topics. Write in the channel itself.".into(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Attachment {
    pub id: u64,
    pub name: String,
    pub state: AttachmentState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum AttachmentState {
    Uploading {
        percent: u8,
    },
    /// Where it is on the server, relative to the realm.
    Done {
        url: String,
    },
    Failed(UploadError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum UploadError {
    /// This organization allows no uploads.
    Disabled,
    TooLarge {
        limit_mib: u64,
    },
    /// The organization has no space left.
    OverQuota,
    Other(String),
}

impl UploadError {
    /// For people.
    pub fn message(&self) -> String {
        match self {
            Self::Disabled => "This organization allows no uploads.".into(),
            Self::TooLarge { limit_mib } => format!("Larger than {limit_mib} MB."),
            Self::OverQuota => "The organization has no space left.".into(),
            Self::Other(reason) => reason.clone(),
        }
    }
}

/// The message being written in one conversation. Dropping it keeps the draft, but ends
/// uploads that are still running.
// ponytail: two for the same place at once overwrite each other's draft
pub struct Composer {
    link: Link,
    updates: async_channel::Receiver<ComposerState>,
    rt: Handle,
    _saver: AbortOnDrop<()>,
}

/// All open ones, of every account. Lock them after the connections and the live data.
pub(crate) struct Composers {
    session: Arc<Session>,
    open: Mutex<HashMap<u64, Open>>,
}

struct Open {
    account_id: i64,
    self_id: u64,
    target: TimelineTarget,
    text: String,
    files: Vec<Attached>,
    /// A draft that was in the place this one moved to. The text field cannot take it now, so
    /// it is only kept with the draft.
    also: Draft,
    /// Not in the database yet.
    changed: bool,
    revision: u64,
    save: Arc<Notify>,
    typing: watch::Sender<Option<Typed<TimelineTarget>>>,
    sent: Option<ComposerState>,
    updates: async_channel::Sender<ComposerState>,
}

struct Attached {
    attachment: Attachment,
    _task: Option<AbortOnDrop<()>>,
}

impl Core {
    /// Works without a connection too, so that drafts can be read while signed out.
    pub fn composer(&self, account_id: i64, target: TimelineTarget) -> Result<Composer> {
        let self_id = self.session.user_id(account_id)?;
        let link = Link {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            account_id,
            composers: self.composers.clone(),
            connections: Arc::downgrade(&self.connections),
        };
        // one for the same place may be about to close
        self.composers.save_all();
        let place = target.place(self_id);
        let draft = drafts::load(&self.session.db.lock(), account_id, &place)?;
        let (updates, receiver) = async_channel::unbounded();
        let (typing, last_typed) = watch::channel(None);
        let save = Arc::new(Notify::new());
        let open = Open {
            account_id,
            self_id,
            target,
            text: draft.text,
            files: draft.files.into_iter().map(Attached::from).collect(),
            also: Draft::default(),
            changed: false,
            revision: 0,
            save: save.clone(),
            typing,
            sent: None,
            updates,
        };
        self.composers.lock().insert(link.id, open);
        link.with(|_, _| ());

        // Not aborted, or others would see us typing for a while. It ends by itself.
        let typist = link.clone();
        self.rt
            .spawn(typing::run(last_typed, move |target, typing| {
                let known = typist.connected(|client, live| {
                    let store = live.store.as_ref();
                    store.map(|store| (client.clone(), store.user_id))
                });
                async move {
                    if let Some((client, self_id)) = known.flatten() {
                        let to = destination(&target, &self_id);
                        if let Err(e) = client.send_typing(to, typing).await {
                            tracing::debug!("cannot report typing: {e}");
                        }
                    }
                }
            }));
        let saver = link.clone();
        let saver = self.rt.spawn(async move {
            loop {
                save.notified().await;
                sleep(SAVE_AFTER).await;
                saver.composers.save_all();
            }
        });
        Ok(Composer {
            link,
            updates: receiver,
            rt: self.rt.handle().clone(),
            _saver: AbortOnDrop(saver),
        })
    }
}

impl Composer {
    /// The text as last reported, at first that of the draft.
    pub fn text(&self) -> String {
        let text = self.link.with(|open, _| open.text.clone());
        text.unwrap_or_default()
    }

    /// The first one comes at once. For one listener only.
    pub fn updates(&self) -> async_channel::Receiver<ComposerState> {
        self.updates.clone()
    }

    /// Call this after every change of the text field.
    pub fn edit(&self, text: &str) {
        self.link.with(|open, live| {
            // filling the field with the draft is not typing
            if open.text == text {
                return;
            }
            open.text = text.to_owned();
            open.change();
            let typed = live.and_then(|(_, live)| open.typed(live.store.as_ref()?));
            open.typing.send_replace(typed);
        });
    }

    /// Keeps the draft at once, not a moment after the last change.
    pub fn save(&self) {
        self.link.composers.save_all();
    }

    /// What could replace the text before the cursor, such as a name for `@al`. The cursor is
    /// in bytes. Ask again after every change of either.
    pub fn complete(&self, text: &str, cursor: usize) -> Option<Completions> {
        let found = self.link.connected(|_, live| {
            let target = self
                .link
                .composers
                .lock()
                .get(&self.link.id)?
                .target
                .clone();
            let context = Context {
                store: live.store.as_ref()?,
                realm: live.realm(),
                emoji: &live.emoji,
                target: &target,
                senders: live.senders(&target),
            };
            context.complete(text, cursor)
        });
        found.flatten()
    }

    /// How to call the thread that starts with this message. Empty for a name taken from the
    /// message it starts from.
    pub fn set_thread_name(&self, wanted: &str) {
        self.link.with(|open, _| {
            if let TimelineTarget::NewThread { name, .. } = &mut open.target {
                wanted.clone_into(name);
                open.change();
            }
        });
    }

    /// Puts the message in the outbox and starts an empty one. Returns false and does nothing
    /// if it is blocked. `also_in_channel`: a reply in a thread goes to the channel too.
    pub fn send(&self, also_in_channel: bool) -> Result<bool> {
        let sent = self.link.connected(|_, live| {
            let mut composers = self.link.composers.lock();
            let Some(open) = composers.get_mut(&self.link.id) else {
                return Ok(false);
            };
            if open.blocked(Some(live)).is_some() {
                return Ok(false);
            }
            let (account_id, self_id) = (open.account_id, open.self_id);
            let (target, left, now) = (&open.target, &open.also, now());
            // together, so that a crash neither loses the message nor leaves a sent draft
            live.outbox.add(
                target.clone(),
                open.draft().body(),
                also_in_channel,
                now,
                |db| drafts::save(db, account_id, self_id, target, left, now),
            )?;
            open.text.clear();
            open.files.clear();
            open.changed = false;
            open.typing.send_replace(None);
            drop(composers);
            self.link.composers.session.drafts_changed.send_replace(());
            live.publish();
            Ok(true)
        });
        sent.unwrap_or(Ok(false))
    }

    /// Sends a standalone message (such as `/poll` or `/todo`) to this composer's destination
    /// without touching the current draft or attachments.
    pub fn send_text(&self, text: &str, also_in_channel: bool) -> Result<bool> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(false);
        }
        let sent = self.link.connected(|_, live| {
            let composers = self.link.composers.lock();
            let Some(open) = composers.get(&self.link.id) else {
                return Ok(false);
            };
            if !open.can_write(Some(live)) {
                return Ok(false);
            }
            let limit = live
                .store
                .as_ref()
                .map_or(usize::MAX, |s| s.realm.limits.max_message_length);
            if text.chars().count() > limit {
                return Err(crate::Error::TooLong(limit));
            }
            let target = open.target.clone();
            drop(composers);
            live.outbox
                .add(target, text.to_owned(), also_in_channel, now(), |_| Ok(()))?;
            live.publish();
            Ok(true)
        });
        sent.unwrap_or(Ok(false))
    }

    /// Renders what would be sent now on the server, without sending it.
    pub fn preview(&self) -> impl Future<Output = Result<Vec<Block>>> + use<> {
        let link = self.link.clone();
        let task = self.rt.spawn(async move {
            let ready = link.connected(|client, live| {
                let composers = link.composers.lock();
                let open = composers.get(&link.id)?;
                Some((client.clone(), live.realm().clone(), open.draft().body()))
            });
            let Some((client, realm, body)) = ready.flatten() else {
                return Err(crate::Error::NotConnected);
            };
            if body.is_empty() {
                return Ok(vec![]);
            }
            let html = client.render_message(&body).await?;
            Ok(parse(&html, &realm))
        });
        async move { task.await.unwrap_or(Err(crate::Error::NotConnected)) }
    }

    /// Lets the server send the message at that time, in seconds since 1970, and starts an
    /// empty one. Returns false and does nothing if it is blocked.
    pub fn schedule(&self, deliver_at: i64) -> impl Future<Output = Result<bool>> + use<> {
        let link = self.link.clone();
        let task = self.rt.spawn(async move {
            let ready = link.connected(|client, live| {
                let composers = link.composers.lock();
                let open = composers.get(&link.id)?;
                let is_new = matches!(open.target, TimelineTarget::NewThread { .. });
                let is_ready = !is_new && open.blocked(Some(live)).is_none();
                let (target, body) = (open.target.clone(), open.draft().body());
                is_ready.then(|| (client.clone(), target, body, open.self_id))
            });
            let Some((client, target, body, self_id)) = ready.flatten() else {
                return Ok(false);
            };
            let to = destination(&target, &self_id);
            let result = client.schedule_message(to, &body, deliver_at).await;
            result.map_err(maybe_done)?;
            let place = target.place(self_id);
            link.composers
                .done(link.account_id, self_id, &target, &place, &body);
            link.with(|_, _| ());
            Ok(true)
        });
        async move { task.await.unwrap_or(Ok(false)) }
    }

    /// Uploads a file and adds it to the message.
    // ponytail: the whole file in memory, and nothing to resume a failed one
    pub fn attach(&self, name: &str, data: Vec<u8>) {
        self.add_file(name, data.len() as u64, move || Ok(data));
    }

    /// Like [`Composer::attach`], for a file on this device.
    pub fn attach_file(&self, path: &Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // what cannot be read says so later
        let size = std::fs::metadata(path).map_or(0, |file| file.len());
        let path = path.to_owned();
        self.add_file(&name, size, move || std::fs::read(path));
    }

    fn add_file(
        &self,
        name: &str,
        size: u64,
        read: impl FnOnce() -> std::io::Result<Vec<u8>> + Send + 'static,
    ) {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let link = self.link.clone();
        self.link.with(|open, live| {
            let limit = live.as_ref().and_then(|(_, live)| live.store.as_ref());
            let limit = limit.map(|store| store.realm.limits.max_file_upload_size_mib);
            let state = match (live, limit) {
                (_, Some(0)) => Err(UploadError::Disabled),
                (_, Some(limit_mib)) if size > limit_mib << 20 => {
                    Err(UploadError::TooLarge { limit_mib })
                }
                (None, _) => {
                    let reason = crate::Error::NotConnected.to_string();
                    Err(UploadError::Other(reason))
                }
                (Some((client, _)), _) => Ok(client.clone()),
            };
            let (state, task) = match state {
                Err(e) => (AttachmentState::Failed(e), None),
                Ok(client) => {
                    let work = upload(client, link, id, name.to_owned(), read);
                    let task = AbortOnDrop(self.rt.spawn(work));
                    (AttachmentState::Uploading { percent: 0 }, Some(task))
                }
            };
            open.files.push(Attached {
                attachment: Attachment {
                    id,
                    name: name.to_owned(),
                    state,
                },
                _task: task,
            });
        });
    }

    /// Also stops its upload.
    pub fn remove_attachment(&self, id: u64) {
        self.link.with(|open, _| {
            open.files.retain(|file| file.attachment.id != id);
            open.change();
        });
    }
}

impl Drop for Composer {
    fn drop(&mut self) {
        let mut composers = self.link.composers.lock();
        // before the lock is gone, so that the next one for this place finds it
        if let Some(mut open) = composers.remove(&self.link.id) {
            open.save(&self.link.composers.session);
        }
    }
}

async fn upload(
    client: Client,
    link: Link,
    id: u64,
    name: String,
    read: impl FnOnce() -> std::io::Result<Vec<u8>> + Send + 'static,
) {
    let data = match tokio::task::spawn_blocking(read).await {
        Ok(Ok(data)) => data,
        failed => {
            tracing::warn!("cannot read a file: {failed:?}");
            let reason = UploadError::Other("Cannot read this file.".into());
            link.with(|open, _| {
                open.set_file(id, AttachmentState::Failed(reason));
                open.change();
            });
            return;
        }
    };
    let len = data.len().max(1) as u64;
    let reporter = link.clone();
    let last = AtomicU8::new(0);
    let progress = move |sent: u64| {
        let percent = (sent * 100 / len) as u8;
        if last.swap(percent, Ordering::Relaxed) != percent
            && let Some(open) = reporter.composers.lock().get_mut(&reporter.id)
        {
            open.set_file(id, AttachmentState::Uploading { percent });
            let blocked = open.sent.as_ref().and_then(|state| state.blocked.clone());
            open.publish(blocked, None);
        }
    };
    let state = match client.upload(&name, data, progress).await {
        Ok(upload) => AttachmentState::Done { url: upload.url },
        Err(e) => {
            tracing::warn!("cannot upload a file: {e}");
            AttachmentState::Failed(match e {
                Error::Malformed { status: 413, .. } => UploadError::OverQuota,
                Error::Api { msg, .. } => UploadError::Other(msg),
                e => UploadError::Other(e.to_string()),
            })
        }
    };
    link.with(|open, _| {
        open.set_file(id, state);
        open.change();
    });
}

/// The way to an open composer and to the connection of the moment, which may change.
#[derive(Clone)]
struct Link {
    id: u64,
    account_id: i64,
    composers: Arc<Composers>,
    connections: Weak<Connections>,
}

impl Link {
    fn connected<T>(&self, f: impl FnOnce(&Client, &mut LiveData) -> T) -> Option<T> {
        let connections = self.connections.upgrade()?;
        let connections = connections.lock();
        let connection = connections.get(&self.account_id)?;
        Some(f(&connection.client, &mut connection.live.lock()))
    }

    /// Reports what changed. `None` after the composer was closed.
    fn with<T>(
        &self,
        change: impl FnOnce(&mut Open, Option<(&Client, &LiveData)>) -> T,
    ) -> Option<T> {
        let mut change = Some(change);
        let mut run = |live: Option<(&Client, &LiveData)>| {
            let mut composers = self.composers.lock();
            let open = composers.get_mut(&self.id)?;
            let result = change.take()?(open, live);
            let live = live.map(|(_, live)| live);
            open.publish(open.blocked(live), live);
            Some(result)
        };
        match self.connected(|client, live| run(Some((client, live)))) {
            Some(result) => result,
            None => run(None),
        }
    }
}

impl Composers {
    pub fn new(session: Arc<Session>) -> Self {
        Self {
            session,
            open: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<u64, Open>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn session(&self) -> &Arc<Session> {
        &self.session
    }

    fn save_all(&self) {
        for open in self.lock().values_mut() {
            open.save(&self.session);
        }
    }

    /// The server has this message, so it is no draft any more; unless it changed meanwhile.
    fn done(
        &self,
        account_id: i64,
        self_id: u64,
        target: &TimelineTarget,
        place: &Conversation,
        body: &str,
    ) {
        let mut composers = self.lock();
        let mut open = composers.values_mut();
        let open =
            open.find(|open| open.account_id == account_id && open.target.place(self_id) == *place);
        let db = self.session.db.lock();
        let result = match open {
            Some(open) if open.draft().body() == body => {
                open.text.clear();
                open.files.clear();
                open.changed = false;
                open.revision += 1;
                drafts::save(&db, account_id, self_id, target, &open.also, now())
            }
            Some(_) => Ok(()),
            None => {
                drafts::load(&db, account_id, place).and_then(|draft| match draft.body() == body {
                    true => drafts::delete(&db, account_id, &drafts::key(place)),
                    false => Ok(()),
                })
            }
        };
        if let Err(e) = result {
            tracing::error!("cannot remove a draft: {e}");
        }
        self.session.drafts_changed.send_replace(());
    }

    /// Also from the text field.
    pub fn delete_draft(&self, account_id: i64, key: &str) -> Result<()> {
        self.change_drafts(account_id, |db| drafts::delete(db, account_id, key))?;
        self.session.drafts_changed.send_replace(());
        Ok(())
    }

    /// Open composers take over what `change` does to their drafts.
    pub fn change_drafts(
        &self,
        account_id: i64,
        change: impl FnOnce(&Connection) -> rusqlite::Result<()>,
    ) -> rusqlite::Result<()> {
        let mut composers = self.lock();
        let ours = composers.values_mut();
        let mut ours: Vec<_> = ours.filter(|o| o.account_id == account_id).collect();
        for open in &mut ours {
            open.save(&self.session);
        }
        let mut db = self.session.db.lock();
        let db = db.transaction()?;
        change(&db)?;
        for open in ours {
            let draft = drafts::load(&db, account_id, &open.target.place(open.self_id))?;
            let shown = open.draft().and(open.also.clone());
            if draft.body() != shown.body() {
                open.text = draft.text;
                // others are still on their way
                let is_done =
                    |f: &Attached| matches!(f.attachment.state, AttachmentState::Done { .. });
                open.files.retain(|file| !is_done(file));
                open.files
                    .extend(draft.files.into_iter().map(Attached::from));
                open.also = Draft::default();
                open.revision += 1;
            }
        }
        db.commit()
    }

    /// `None`: the account is not connected any more.
    pub fn publish(&self, account_id: i64, live: Option<&LiveData>) {
        for open in self.lock().values_mut() {
            if open.account_id == account_id {
                open.publish(open.blocked(live), live);
            }
        }
    }

    /// Drafts go with their topic, or the answer to a topic that was resolved would start a
    /// new one with the old name.
    pub fn event(&self, account_id: i64, event: &EventData) {
        for (from, to) in renames(event) {
            self.rename(account_id, &from, &to);
        }
    }

    pub fn rename(&self, account_id: i64, from: &Conversation, target: &TimelineTarget) {
        let mut composers = self.lock();
        for open in composers.values_mut() {
            open.save(&self.session);
        }
        let to = target.place(0);
        let ours = composers
            .values_mut()
            .filter(|open| open.account_id == account_id);
        let (mut here, mut there) = (vec![], vec![]);
        for open in ours {
            match open.target.place(0) {
                place if place == *from => here.push(open),
                place if place == to => there.push(open),
                _ => {}
            }
        }
        if to != *from {
            let result = (|| {
                let mut db = self.session.db.lock();
                let db = db.transaction()?;
                let draft = drafts::load(&db, account_id, from)?;
                let waiting = drafts::load(&db, account_id, &to)?;
                let key = drafts::key(from);
                if waiting.is_empty() {
                    drafts::rename(&db, account_id, &key, target)?;
                } else {
                    drafts::delete(&db, account_id, &key)?;
                    let both = draft.clone().and(waiting.clone());
                    drafts::save(&db, account_id, 0, target, &both, now())?;
                }
                db.commit()?;
                Ok::<_, rusqlite::Error>((draft, waiting))
            })();
            match result {
                Ok((draft, waiting)) => {
                    // each composer has its own text; it saves the other with it
                    for (open, other) in [(here.first_mut(), waiting), (there.first_mut(), draft)] {
                        if let Some(open) = open {
                            open.also = std::mem::take(&mut open.also).and(other);
                        }
                    }
                }
                Err(e) => tracing::error!("cannot move a draft: {e}"),
            }
            self.session.drafts_changed.send_replace(());
        }
        for open in here {
            open.target = target.clone();
        }
    }
}

impl Open {
    fn change(&mut self) {
        self.changed = true;
        self.save.notify_one();
    }

    fn save(&mut self, session: &Session) {
        if !std::mem::take(&mut self.changed) {
            return;
        }
        let draft = self.draft().and(self.also.clone());
        let db = session.db.lock();
        let result = drafts::save(
            &db,
            self.account_id,
            self.self_id,
            &self.target,
            &draft,
            now(),
        );
        if let Err(e) = result {
            // the next change tries again
            tracing::error!("cannot save a draft: {e}");
        }
        session.drafts_changed.send_replace(());
    }

    fn done(&self) -> impl Iterator<Item = File> {
        self.files.iter().filter_map(|file| {
            let name = file.attachment.name.clone();
            match &file.attachment.state {
                AttachmentState::Done { url } => Some(File {
                    name,
                    url: url.clone(),
                }),
                _ => None,
            }
        })
    }

    fn set_file(&mut self, id: u64, state: AttachmentState) {
        let mut files = self.files.iter_mut();
        if let Some(file) = files.find(|file| file.attachment.id == id) {
            file.attachment.state = state;
        }
    }

    /// Without files that the server does not have.
    fn draft(&self) -> Draft {
        Draft {
            text: self.text.clone(),
            files: self.done().collect(),
        }
    }

    fn blocked(&self, live: Option<&LiveData>) -> Option<Blocked> {
        let Some(live) = live.filter(|live| live.is_signed_in()) else {
            return Some(Blocked::NotConnected);
        };
        // before the first snapshot the server decides
        let store = live.store.as_ref();
        if let Some(refused) = store.and_then(|store| self.refused(store, live)) {
            return Some(refused);
        }
        let has = |state: fn(&AttachmentState) -> bool| {
            self.files.iter().any(|file| state(&file.attachment.state))
        };
        if has(|state| matches!(state, AttachmentState::Uploading { .. })) {
            return Some(Blocked::Uploading);
        }
        if has(|state| matches!(state, AttachmentState::Failed(_))) {
            return Some(Blocked::UploadFailed);
        }
        let body = self.draft().body();
        if body.is_empty() {
            return Some(Blocked::Empty);
        }
        let limit = store.map_or(usize::MAX, |s| s.realm.limits.max_message_length);
        let over = body.chars().count().saturating_sub(limit);
        (over > 0).then_some(Blocked::TooLong(over))
    }

    /// Nothing at all can be sent here.
    fn refused(&self, store: &Store, live: &LiveData) -> Option<Blocked> {
        let place = match &self.target {
            // the name comes later
            TimelineTarget::NewThread { channel_id, .. } => Conversation::topic(*channel_id, "…"),
            target => target.place(self.self_id),
        };
        match place {
            Conversation::NewThread(_) => None,
            Conversation::Dm(others) => {
                let has_messages = || !live.senders(&self.target).is_empty();
                let allowed = store.can_send_dm(&others, has_messages);
                (!allowed).then_some(Blocked::NoPermission)
            }
            Conversation::Topic(channel_id, topic) => {
                let channel = store.channels.by_id.get(&channel_id);
                let Some(channel) = channel.filter(|channel| store.can_send(channel)) else {
                    return Some(Blocked::NoPermission);
                };
                match (store.topics_policy(channel), topic.name.is_empty()) {
                    (TopicsPolicy::DisableEmptyTopic, true) => Some(Blocked::NeedsTopic),
                    (TopicsPolicy::EmptyTopicOnly, false) => Some(Blocked::NoTopics),
                    _ => None,
                }
            }
        }
    }

    /// `None` if others should not see us typing.
    fn typed(&self, store: &Store) -> Option<Typed<TimelineTarget>> {
        let wanted = match &self.target {
            // others see it only where a topic is
            TimelineTarget::NewThread { .. } => false,
            TimelineTarget::Topic { .. } => store.settings.send_stream_typing_notifications,
            TimelineTarget::Dm { user_ids } => {
                store.settings.send_private_typing_notifications
                    && user_ids.iter().any(|id| *id != self.self_id)
            }
        };
        let limits = &store.realm.limits;
        (wanted && !self.text.trim().is_empty()).then(|| Typed {
            target: self.target.clone(),
            at: Instant::now(),
            repeat: Duration::from_millis(limits.server_typing_started_wait_period_milliseconds),
            idle: Duration::from_millis(limits.server_typing_stopped_wait_period_milliseconds),
        })
    }

    /// A new thread or one that exists, in a channel that also has main messages.
    fn can_copy_to_channel(&self, store: &Store) -> bool {
        let channel_id = match &self.target {
            TimelineTarget::Topic { topic, .. } if topic.is_empty() => return false,
            TimelineTarget::Topic { channel_id, .. }
            | TimelineTarget::NewThread { channel_id, .. } => channel_id,
            TimelineTarget::Dm { .. } => return false,
        };
        let channel = store.channels.by_id.get(channel_id);
        channel.is_some_and(|c| store.topics_policy(c) != TopicsPolicy::DisableEmptyTopic)
    }

    /// Whether anything at all can be sent here right now.
    fn can_write(&self, live: Option<&LiveData>) -> bool {
        let Some(live) = live.filter(|live| live.is_signed_in()) else {
            return false;
        };
        let store = live.store.as_ref();
        store.and_then(|store| self.refused(store, live)).is_none()
    }

    /// Without `live` it is as before.
    fn publish(&mut self, blocked: Option<Blocked>, live: Option<&LiveData>) {
        let store = live.and_then(|live| live.store.as_ref());
        let can_copy_to_channel = match (store, &self.sent) {
            (Some(store), _) => self.can_copy_to_channel(store),
            (None, sent) => sent.as_ref().is_some_and(|sent| sent.can_copy_to_channel),
        };
        let names = match (store, &self.sent) {
            (Some(store), _) => {
                let emoji = live.map_or(0, |live| live.emoji.code_to_names.len());
                let custom = store.realm.emoji.len();
                store.users.by_id.len() + store.channels.by_id.len() + emoji + custom
            }
            (None, sent) => sent.as_ref().map_or(0, |sent| sent.names),
        };
        let has_gif_override = live.is_some_and(|live| live.session().gif_override().is_some());
        let gif_providers = match (store, &self.sent) {
            (Some(store), _) => providers_in(store, has_gif_override),
            (None, sent) => sent
                .as_ref()
                .map_or_else(Vec::new, |sent| sent.gif_providers.clone()),
        };
        let call_provider = match (store, &self.sent) {
            (Some(store), _) => call_provider_in(store),
            (None, sent) => sent.as_ref().and_then(|sent| sent.call_provider),
        };
        let files = self.files.iter().map(|file| file.attachment.clone());
        let state = ComposerState {
            target: self.target.clone(),
            attachments: files.collect(),
            can_copy_to_channel,
            names,
            revision: self.revision,
            can_schedule: !matches!(self.target, TimelineTarget::NewThread { .. }),
            can_write: self.can_write(live),
            gif_providers,
            call_provider,
            blocked,
        };
        if self.sent.as_ref() != Some(&state) {
            self.sent = Some(state.clone());
            // fails only when nobody listens
            let _ = self.updates.try_send(state);
        }
    }
}

impl From<File> for Attached {
    fn from(File { name, url }: File) -> Self {
        Self {
            attachment: Attachment {
                id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                name,
                state: AttachmentState::Done { url },
            },
            _task: None,
        }
    }
}

#[cfg(test)]
mod tests;
