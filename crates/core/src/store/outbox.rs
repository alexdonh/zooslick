//! Messages on their way to the server. Each is in the database until the server has it, and
//! stays visible until the real message has come.

use std::{sync::Arc, time::Duration};

use rusqlite::{Connection, Params, Row, params};
use tokio::{
    sync::Notify,
    time::{sleep, timeout},
};
use zooslick_api::{
    Client, Destination, Effect, Error, EventData, Message, NewMessage, SentMessage,
    VisibilityPolicy,
};

use super::{Conversation, TopicKey};
use crate::{
    Core, Result,
    session::Session,
    sync::Live,
    thread::reply::{Start, Thread, find_thread},
    vm::{TimelineTarget, renames},
};

/// How long servers remember a key at least.
const KEY_LIFE: i64 = 24 * 60 * 60;
/// After so many lost answers the person decides, so that one message cannot block the rest.
const MAX_TRIES: u32 = 5;
const MIN_WAIT: Duration = Duration::from_secs(1);
const MAX_WAIT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// The server has not seen it.
    Queued,
    /// The server may have seen it.
    Sending,
    /// The server refused it, for this reason.
    Failed(String),
    /// The server may have it, and asking again could send it twice.
    Unclear,
    /// The server has it under this id. Not in the database any more.
    Sent(u64),
}

#[derive(Clone, Debug)]
pub(crate) struct Unsent {
    pub local_id: i64,
    pub target: TimelineTarget,
    pub text: String,
    /// Seconds since 1970.
    pub created_at: i64,
    pub step: Step,
    /// Goes before the text. A reply with one is not in the thread of its message.
    pub quote: Option<String>,
    /// A copy goes to the channel.
    pub also_in_channel: bool,
    /// Makes repeating safe. Only when the server knew what to do with it.
    key: Option<String>,
    /// Only one attempt so far.
    first: bool,
    tries: u32,
    /// The event queue of the first attempt, which gets the event with our `local_id`.
    queue: Option<String>,
}

pub(crate) struct Outbox {
    session: Arc<Session>,
    account_id: i64,
    /// In the order they were written.
    messages: Vec<Unsent>,
    /// One at a time, or they could arrive in another order.
    // ponytail: a slow answer holds up other conversations too; one at a time per conversation
    // if that is a nuisance
    running: Option<i64>,
    /// Those that the server has since [`Self::take_sent`], under these ids.
    sent: Vec<(Unsent, u64)>,
    wanted: Arc<Notify>,
}

impl Outbox {
    /// With what an earlier run left.
    pub fn load(session: Arc<Session>, account_id: i64) -> Result<Self> {
        let messages = {
            let db = session.db.lock();
            let mut query =
                db.prepare("SELECT * FROM outbox WHERE account_id = ?1 ORDER BY local_id")?;
            let messages = query.query_map([account_id], read)?;
            messages.collect::<rusqlite::Result<_>>()?
        };
        Ok(Self {
            session,
            account_id,
            messages,
            running: None,
            sent: vec![],
            wanted: Arc::default(),
        })
    }

    pub fn wanted(&self) -> Arc<Notify> {
        self.wanted.clone()
    }

    /// Tries now instead of after a pause.
    pub fn wake(&self) {
        self.wanted.notify_one();
    }

    pub fn at(&self, place: &Conversation, self_id: u64) -> impl Iterator<Item = &Unsent> {
        let here = move |m: &&Unsent| m.target.place(self_id) == *place;
        self.messages.iter().filter(here)
    }

    /// `also` changes the database only if the message gets there, and the other way round.
    pub fn add(
        &mut self,
        target: TimelineTarget,
        text: String,
        also_in_channel: bool,
        now: i64,
        also: impl FnOnce(&Connection) -> rusqlite::Result<()>,
    ) -> Result<i64> {
        let mut db = self.session.db.lock();
        let db = db.transaction()?;
        let message = db.query_row(
            "INSERT INTO outbox (account_id, dest, content, step, created_at, also_in_channel)
             VALUES (?1, ?2, ?3, 'queued', ?4, ?5) RETURNING *",
            params![
                self.account_id,
                to_json(&target),
                text,
                now,
                also_in_channel
            ],
            read,
        )?;
        also(&db)?;
        db.commit()?;
        let local_id = message.local_id;
        self.messages.push(message);
        self.wake();
        Ok(local_id)
    }

    /// What the person decided about a message that failed or is unclear.
    pub fn resend(&mut self, local_id: i64, now: i64) -> Result<()> {
        let Some(at) = self.find(local_id) else {
            return Ok(());
        };
        let message = &mut self.messages[at];
        match message.step {
            // the server still knows whether it has it
            Step::Unclear if message.is_repeatable(now) => {
                message.step = Step::Sending;
                message.tries = 0;
            }
            Step::Unclear | Step::Failed(_) => {
                message.step = Step::Queued;
                // the server repeats its refusal for the old one
                message.key = None;
                message.created_at = now;
            }
            _ => return Ok(()),
        }
        let message = self.messages[at].clone();
        self.session.db.lock().execute(
            "UPDATE outbox SET step = ?2, idempotency_key = ?3, error = NULL, created_at = ?4
             WHERE local_id = ?1",
            params![
                local_id,
                message.step.name(),
                message.key,
                message.created_at
            ],
        )?;
        self.wake();
        Ok(())
    }

    /// Removes a message that failed or is unclear and returns its text.
    pub fn take(&mut self, local_id: i64) -> Result<Option<String>> {
        let at = self.find(local_id);
        let at = at.filter(|at| matches!(self.messages[*at].step, Step::Failed(_) | Step::Unclear));
        let Some(at) = at else {
            return Ok(None);
        };
        let db = self.session.db.lock();
        db.execute("DELETE FROM outbox WHERE local_id = ?1", [local_id])?;
        drop(db);
        Ok(Some(self.messages.remove(at).text))
    }

    /// The next message to send, noted as on its way. Give the answer to [`Self::answered`].
    /// `has_keys`: the server knows idempotency keys.
    pub fn next(&mut self, has_keys: bool, queue: &str, now: i64) -> Option<Unsent> {
        if self.running.is_some() {
            return None;
        }
        for at in 0..self.messages.len() {
            let message = &mut self.messages[at];
            let local_id = message.local_id;
            match message.step {
                // nothing is sent yet, so it stays queued
                Step::Queued if message.needs_thread().is_some() => {}
                Step::Queued => {
                    let key = has_keys.then(uuid);
                    // before the request, so that a crash cannot make it look unsent; and only
                    // once, even if an earlier connection is just ending
                    let claimed = self.write(
                        "UPDATE outbox SET step = 'sending', idempotency_key = ?2
                         WHERE local_id = ?1 AND step = 'queued'",
                        params![local_id, key],
                    )?;
                    let message = &mut self.messages[at];
                    if claimed == 0 {
                        message.step = Step::Unclear;
                        continue;
                    }
                    message.step = Step::Sending;
                    message.key = key;
                    message.first = true;
                    message.tries = 0;
                    message.queue = Some(queue.to_owned());
                }
                Step::Sending if message.is_repeatable(now) && message.tries < MAX_TRIES => {
                    message.first = false;
                }
                Step::Sending => {
                    self.set_step(at, Step::Unclear);
                    continue;
                }
                _ => continue,
            }
            self.running = Some(local_id);
            return Some(self.messages[at].clone());
        }
        None
    }

    /// `queue` is the one we get events from now, and `has_events` says whether it brings the
    /// messages of that conversation. An error means to go on only after a pause, which is at
    /// least that long when the server said so.
    pub fn answered(
        &mut self,
        local_id: i64,
        answer: std::result::Result<u64, (Effect, String)>,
        queue: &str,
        has_events: bool,
    ) -> std::result::Result<(), Option<Duration>> {
        self.running = None;
        // the event was faster
        let Some(at) = self.find(local_id) else {
            return Ok(());
        };
        let message = &mut self.messages[at];
        match answer {
            Ok(id) => {
                self.sent.push((message.clone(), id));
                message.step = Step::Sent(id);
                // otherwise the event is past, or comes without our `local_id`, or never
                if !has_events || message.queue.as_deref() != Some(queue) {
                    self.messages.remove(at);
                }
                self.delete(local_id);
                Ok(())
            }
            Err((Effect::None { retry_after }, _)) => {
                // says nothing about the attempts before
                if message.first {
                    self.set_step(at, Step::Queued);
                }
                Err(retry_after)
            }
            Err((Effect::Refused, reason)) => {
                self.set_step(at, Step::Failed(reason));
                Ok(())
            }
            Err((Effect::Unknown, _)) => {
                message.tries += 1;
                if message.key.is_some() {
                    return Err(None);
                }
                self.set_step(at, Step::Unclear);
                Ok(())
            }
        }
    }

    pub fn event(&mut self, event: &EventData) {
        if let EventData::Message {
            message: Message { id, .. },
            local_message_id: Some(local_id),
            ..
        } = event
            && let Some(at) = local_id.parse().ok().and_then(|id| self.find(id))
        {
            let message = self.messages.remove(at);
            self.delete(message.local_id);
            if !matches!(message.step, Step::Sent(_)) {
                self.sent.push((message, *id));
            }
        }
        // or resolving a topic would leave a message behind in a new one with the old name
        for (from, to) in renames(event) {
            self.redirect(&from, &to);
        }
    }

    pub fn redirect(&mut self, from: &Conversation, to: &TimelineTarget) {
        for at in 0..self.messages.len() {
            let message = &mut self.messages[at];
            // our own id only matters for direct messages
            if message.target.place(0) == *from {
                message.target = to.clone();
                // a key is only good for the same request
                message.key = None;
                let (local_id, target) = (message.local_id, to_json(&message.target));
                self.write(
                    "UPDATE outbox SET dest = ?2, idempotency_key = NULL WHERE local_id = ?1",
                    params![local_id, target],
                );
            }
        }
    }

    /// Whether a message is on its way that the person does not have to decide about.
    pub fn is_sending(&self) -> bool {
        let mut steps = self.messages.iter().map(|m| &m.step);
        steps.any(|step| matches!(step, Step::Queued | Step::Sending))
    }

    /// Why the last message was not sent.
    pub fn problem(&self) -> Option<String> {
        match &self.messages.last()?.step {
            Step::Failed(reason) => Some(reason.clone()),
            Step::Unclear => Some("It is unclear whether the message was sent.".into()),
            _ => None,
        }
    }

    pub fn take_sent(&mut self) -> Vec<(Unsent, u64)> {
        std::mem::take(&mut self.sent)
    }

    /// The answer about a message from [`Self::next`] that [`Unsent::needs_thread`]; to be sent
    /// after that. Like [`Self::answered`].
    pub fn found_thread(
        &mut self,
        local_id: i64,
        thread: std::result::Result<Thread, (Effect, String)>,
    ) -> std::result::Result<(), Option<Duration>> {
        self.running = None;
        let Some(at) = self.find(local_id) else {
            return Ok(());
        };
        let message = &mut self.messages[at];
        let place = message.target.place(0);
        let (quote, problem) = match thread {
            Ok(Thread::Exists(thread)) => {
                self.redirect(&place, &thread);
                return Ok(());
            }
            Ok(Thread::Linked { name: new, quote }) => {
                if let TimelineTarget::NewThread { name, .. } = &mut message.target {
                    *name = new;
                }
                (quote, None)
            }
            Ok(Thread::NotAllowed { quote }) => {
                let problem = "You cannot start threads in this channel.";
                (quote, Some(problem.to_owned()))
            }
            Err((Effect::None { retry_after }, _)) => return Err(retry_after),
            Err((Effect::Unknown, reason)) => {
                message.tries += 1;
                if message.tries < MAX_TRIES {
                    return Err(None);
                }
                self.set_step(at, Step::Failed(reason));
                return Ok(());
            }
            Err((Effect::Refused, reason)) => {
                self.set_step(at, Step::Failed(reason));
                return Ok(());
            }
        };
        let target = to_json(&message.target);
        message.quote = Some(quote.clone());
        self.write(
            "UPDATE outbox SET dest = ?2, quote = ?3 WHERE local_id = ?1",
            params![local_id, target, quote],
        );
        if let Some(problem) = problem {
            self.set_step(at, Step::Failed(problem));
        }
        Ok(())
    }

    /// Sends a reply that cannot be in a thread to the channel, after a quote.
    pub fn send_in_channel(&mut self, local_id: i64, now: i64) -> Result<()> {
        let at = self.find(local_id);
        let Some(at) = at.filter(|at| self.messages[*at].can_go_to_channel()) else {
            return Ok(());
        };
        let message = &mut self.messages[at];
        if let TimelineTarget::NewThread { channel_id, .. } = message.target {
            message.target = main_messages(channel_id);
        }
        // it is there already
        message.also_in_channel = false;
        self.session.db.lock().execute(
            "UPDATE outbox SET dest = ?2, also_in_channel = 0 WHERE local_id = ?1",
            params![local_id, to_json(&message.target)],
        )?;
        self.resend(local_id, now)
    }

    /// After a new snapshot, which already has what was sent before.
    pub fn new_queue(&mut self) {
        self.messages.retain(|m| !matches!(m.step, Step::Sent(_)));
    }

    fn find(&self, local_id: i64) -> Option<usize> {
        self.messages.iter().position(|m| m.local_id == local_id)
    }

    fn set_step(&mut self, at: usize, step: Step) {
        let message = &mut self.messages[at];
        message.step = step;
        let error = match &message.step {
            Step::Failed(reason) => Some(reason.clone()),
            _ => None,
        };
        let (local_id, name) = (message.local_id, message.step.name());
        self.write(
            "UPDATE outbox SET step = ?2, error = ?3 WHERE local_id = ?1",
            params![local_id, name, error],
        );
    }

    fn delete(&self, local_id: i64) {
        self.write("DELETE FROM outbox WHERE local_id = ?1", [local_id]);
    }

    /// For changes that nobody waits for. After a failure the row still says that the message
    /// was not sent or is unclear, so at worst the person is asked once too often.
    fn write(&self, sql: &str, params: impl Params) -> Option<usize> {
        let result = self.session.db.lock().execute(sql, params);
        if let Err(e) = &result {
            tracing::error!("cannot write the outbox: {e}");
        }
        result.ok()
    }
}

impl Unsent {
    /// The channel and the main message to start a thread from, before this can be sent.
    pub fn needs_thread(&self) -> Option<(u64, u64)> {
        match self.target {
            TimelineTarget::NewThread {
                channel_id,
                message_id,
                ..
            } if self.quote.is_none() => Some((channel_id, message_id)),
            _ => None,
        }
    }

    pub fn can_go_to_channel(&self) -> bool {
        matches!(self.step, Step::Failed(_))
            && matches!(self.target, TimelineTarget::NewThread { .. })
            && self.quote.is_some()
    }

    pub fn body(&self) -> String {
        self.quote.clone().unwrap_or_default() + &self.text
    }

    #[cfg(test)]
    pub fn key(&self) -> Option<String> {
        self.key.clone()
    }

    fn is_repeatable(&self, now: i64) -> bool {
        self.key.is_some() && (0..KEY_LIFE).contains(&(now - self.created_at))
    }
}

impl Step {
    fn name(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Sending | Self::Sent(_) => "sending",
            Self::Failed(_) => "failed",
            Self::Unclear => "unclear",
        }
    }
}

fn read(row: &Row<'_>) -> rusqlite::Result<Unsent> {
    let target: String = row.get("dest")?;
    let target = serde_json::from_str(&target).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, e.into())
    })?;
    let step: String = row.get("step")?;
    Ok(Unsent {
        local_id: row.get("local_id")?,
        target,
        text: row.get("content")?,
        quote: row.get("quote")?,
        also_in_channel: row.get("also_in_channel")?,
        created_at: row.get("created_at")?,
        step: match &*step {
            "queued" => Step::Queued,
            "sending" => Step::Sending,
            "failed" => Step::Failed(row.get::<_, Option<_>>("error")?.unwrap_or_default()),
            _ => Step::Unclear,
        },
        key: row.get("idempotency_key")?,
        first: false,
        tries: 0,
        queue: None,
    })
}

pub(crate) fn to_json(target: &TimelineTarget) -> String {
    serde_json::to_string(target).expect("numbers and text")
}

/// Version 4, with hyphens.
fn uuid() -> String {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).expect("the system has random numbers");
    let n = u128::from_be_bytes(bytes) & !(0xF << 76) & !(0b11 << 62) | 4 << 76 | 0b10 << 62;
    let hex = format!("{n:032x}");
    let parts = [
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    ];
    parts.join("-")
}

pub(crate) fn now() -> i64 {
    std::time::UNIX_EPOCH
        .elapsed()
        .map_or(0, |time| time.as_secs() as i64)
}

pub(crate) fn main_messages(channel_id: u64) -> TimelineTarget {
    TimelineTarget::Topic {
        channel_id,
        topic: String::new(),
    }
}

pub(crate) fn destination<'a>(target: &'a TimelineTarget, self_id: &'a u64) -> Destination<'a> {
    match target {
        TimelineTarget::Topic { channel_id, topic }
        // beside the message, which could not be moved
        | TimelineTarget::NewThread {
            channel_id,
            name: topic,
            ..
        } => Destination::Channel {
            stream_id: *channel_id,
            topic,
        },
        TimelineTarget::Dm { user_ids } if user_ids.is_empty() => {
            Destination::Direct(std::slice::from_ref(self_id))
        }
        TimelineTarget::Dm { user_ids } => Destination::Direct(user_ids),
    }
}

/// Sends what is waiting for as long as the connection exists.
pub(crate) async fn send(client: Client, live: Arc<Live>, wanted: Arc<Notify>) {
    let mut pause = MIN_WAIT;
    loop {
        let next = live.lock().next_message();
        let Some((message, queue, feature_level, self_id)) = next else {
            wanted.notified().await;
            continue;
        };
        let client = client.clone().with_feature_level(feature_level);
        let result = if let Some((channel_id, message_id)) = message.needs_thread() {
            let length = message.text.chars().count();
            let start = |parent: &Message, topics: &[TopicKey]| {
                let live = live.lock();
                let TimelineTarget::NewThread { name, .. } = &message.target else {
                    return None;
                };
                let store = live.store.as_ref()?;
                Some(Start::new(store, live.realm(), parent, name, topics))
            };
            let thread = find_thread(&client, channel_id, message_id, length, start).await;
            if let Err(e) = &thread {
                tracing::warn!("cannot find a thread: {e}");
            }
            let thread = thread.map_err(|e| (e.effect(), reason(e)));
            // without a store there is no connection either
            let nothing = (Effect::None { retry_after: None }, String::new());
            let thread = thread.and_then(|thread| thread.ok_or(nothing));
            live.lock().found_thread(&message, thread)
        } else {
            let answer = post(&client, &message, &queue, self_id).await;
            live.lock().message_answered(&message, answer)
        };
        let follows = std::mem::take(&mut live.lock().to_follow);
        for (channel_id, topic) in follows {
            let client = client.clone();
            // the next message does not wait for it
            tokio::spawn(async move {
                let follow = VisibilityPolicy::Followed;
                let done = client.set_topic_visibility(channel_id, &topic, follow);
                if let Err(e) = done.await {
                    tracing::warn!("cannot follow a thread: {e}");
                }
            });
        }
        match result {
            Ok(()) => pause = MIN_WAIT,
            Err(Some(at_least)) => sleep(at_least).await,
            Err(None) => {
                let _ = timeout(pause, wanted.notified()).await;
                pause = (pause * 2).min(MAX_WAIT);
            }
        }
    }
}

async fn post(
    client: &Client,
    message: &Unsent,
    queue: &str,
    self_id: u64,
) -> std::result::Result<u64, (Effect, String)> {
    let local_id = message.local_id.to_string();
    let request = NewMessage {
        to: destination(&message.target, &self_id),
        content: &message.body(),
        queue_id: queue,
        local_id: &local_id,
        idempotency_key: message.key.as_deref().unwrap_or_default(),
    };
    let answer = client.send_message(request).await;
    if let Err(e) = &answer {
        tracing::warn!("cannot send a message: {e}");
    }
    let answer = answer.map(|SentMessage { id, .. }| id);
    answer.map_err(|e| (e.effect(), reason(e)))
}

/// The server's words are in the person's language.
fn reason(e: Error) -> String {
    match e {
        Error::Api { msg, .. } => msg,
        e => e.to_string(),
    }
}

impl Core {
    /// Writes the message down and returns; it is sent as soon as there is a connection.
    /// Timelines show it at once as [`crate::vm::Row::Outbox`]. Returns its `local_id`.
    pub fn send_message(
        &self,
        account_id: i64,
        target: TimelineTarget,
        text: String,
    ) -> Result<i64> {
        self.with_live(account_id, |live| {
            live.outbox.add(target, text, false, now(), |_| Ok(()))
        })
    }

    /// Sends a message that failed or is unclear once more. An unclear one may then be there
    /// twice.
    pub fn resend_message(&self, account_id: i64, local_id: i64) -> Result<()> {
        self.with_live(account_id, |live| live.outbox.resend(local_id, now()))
    }

    /// For a reply that failed because threads are not allowed: see
    /// [`crate::vm::OutboxRow::can_go_to_channel`].
    pub fn send_in_channel(&self, account_id: i64, local_id: i64) -> Result<()> {
        self.with_live(account_id, |live| {
            live.outbox.send_in_channel(local_id, now())
        })
    }

    /// Gives up a message that failed or is unclear. Returns its text, for the composer.
    pub fn discard_message(&self, account_id: i64, local_id: i64) -> Result<Option<String>> {
        self.with_live(account_id, |live| live.outbox.take(local_id))
    }
}

#[cfg(test)]
pub(crate) mod tests;
