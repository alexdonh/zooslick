//! Finds the thread for a reply to a main message, or starts it: the message moves to a topic
//! of its own. Nothing here has to be remembered. After a crash it starts anew, and asking for
//! the message first shows what was done.

use url::Url;
use zooslack_api::{Client, Effect, Message, MoveMessage, PropagateMode, Result};

use super::name::{Source, thread_name};
use crate::{
    content,
    store::{Conversation, Store, TopicKey, outbox::now},
    vm::TimelineTarget,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Thread {
    /// The message is there, moved by us or by someone else.
    Exists(TimelineTarget),
    /// The message stays where it is. The reply goes to a new topic of this name, after a
    /// quote.
    Linked { name: String, quote: String },
    /// We may not start topics. The quote is for a reply in the channel itself.
    NotAllowed { quote: String },
}

/// What [`Client`] does here; tests put a scripted one in its place.
pub(crate) trait Server: Sync {
    fn topics(&self, channel_id: u64) -> impl Future<Output = Result<Vec<TopicKey>>> + Send;
    fn message(&self, id: u64) -> impl Future<Output = Result<Message>> + Send;
    fn source(&self, id: u64) -> impl Future<Output = Result<String>> + Send;
    fn move_to(&self, id: u64, topic: &str) -> impl Future<Output = Result<()>> + Send;
}

impl Server for Client {
    async fn topics(&self, channel_id: u64) -> Result<Vec<TopicKey>> {
        let topics = self.topics(channel_id).await?;
        Ok(topics.into_iter().map(|t| TopicKey::new(t.name)).collect())
    }

    async fn message(&self, id: u64) -> Result<Message> {
        self.message(id).await
    }

    async fn source(&self, id: u64) -> Result<String> {
        self.message_source(id).await
    }

    async fn move_to(&self, id: u64, topic: &str) -> Result<()> {
        let to = MoveMessage {
            topic: Some(topic),
            stream_id: None,
            propagate_mode: PropagateMode::ChangeOne,
            // or a bot writes there
            notify_old_thread: false,
            notify_new_thread: false,
        };
        self.move_message(id, to).await
    }
}

/// How a thread would start from a main message.
pub(crate) struct Start {
    pub name: String,
    can_create: bool,
    can_move: bool,
    /// "Alice said:" with a link.
    head: String,
    /// In code points, for the whole message.
    max_length: usize,
}

impl Start {
    /// `wanted` is the name that the person chose, or empty. `existing`: the topics there.
    pub fn new(
        store: &Store,
        realm: &Url,
        parent: &Message,
        wanted: &str,
        existing: &[TopicKey],
    ) -> Self {
        let user = store.users.by_id.get(&parent.sender_id);
        let sender = user.map_or(&parent.sender_full_name, |user| &user.full_name);
        let source = Source {
            wanted,
            content: &content::parse(&parent.content, realm),
            sender,
            sent: parent.timestamp,
            max_length: store.realm.limits.max_topic_length,
            empty_topic: &store.realm.settings.realm_empty_topic_display_name,
        };
        let channel = parent.stream_id;
        let channel = channel.and_then(|id| store.channels.by_id.get(&id));
        let place = Conversation::topic(parent.stream_id.unwrap_or_default(), "");
        let link = content::address(realm, &store.channels, store.user_id, &place, parent.id);
        Self {
            name: thread_name(&source, existing),
            // the server decides about a channel we do not know
            can_create: channel.is_none_or(|c| store.can_create_topic(c)),
            can_move: channel.is_none_or(|c| store.can_move_to_topic(c, parent.timestamp, now())),
            head: format!("@_**{sender}|{}** [said]({link}):\n", parent.sender_id),
            max_length: store.realm.limits.max_message_length,
        }
    }

    /// With the reply of that length it still fits into a message.
    fn quote(&self, source: &str, reply_length: usize) -> String {
        quoted(&self.head, source, self.max_length, reply_length)
    }
}

/// `max_length` is for the whole message, of which the rest takes `used`.
pub(crate) fn quoted(head: &str, source: &str, max_length: usize, used: usize) -> String {
    let runs = source.split(|c| c != '`').map(str::len);
    let fence = "`".repeat(runs.max().unwrap_or(0).max(2) + 1);
    let whole = |source: &str| format!("{head}{fence}quote\n{source}\n{fence}\n");
    let used = whole("").chars().count() + used;
    let room = max_length.saturating_sub(used);
    if source.chars().count() <= room {
        return whole(source);
    }
    match room {
        0 => head.to_owned(),
        _ => whole(&(source.chars().take(room - 1).collect::<String>() + "…")),
    }
}

/// An error means that nothing is decided yet, unless the server refused.
pub(crate) async fn find_thread(
    server: &impl Server,
    mut channel_id: u64,
    message_id: u64,
    reply_length: usize,
    start: impl Fn(&Message, &[TopicKey]) -> Option<Start> + Send,
) -> Result<Option<Thread>> {
    let (parent, topics) = loop {
        // Before the message, or the name that someone else just gave to it would seem to
        // belong to another thread.
        let topics = server.topics(channel_id).await?;
        let parent = server.message(message_id).await?;
        if let Some(thread) = thread_of(&parent) {
            return Ok(Some(Thread::Exists(thread)));
        }
        match parent.stream_id {
            Some(id) if id != channel_id => channel_id = id,
            _ => break (parent, topics),
        }
    };
    let Some(start) = start(&parent, &topics) else {
        return Ok(None);
    };
    if start.can_create && start.can_move {
        match server.move_to(message_id, &start.name).await {
            Ok(()) => {
                return Ok(Some(Thread::Exists(TimelineTarget::Topic {
                    channel_id,
                    topic: start.name,
                })));
            }
            Err(e) if e.effect() != Effect::Refused => return Err(e),
            Err(e) => tracing::info!("cannot move a message to a thread: {e}"),
        }
        // someone else can have been faster
        if let Some(thread) = thread_of(&server.message(message_id).await?) {
            return Ok(Some(Thread::Exists(thread)));
        }
    }
    let quote = start.quote(&server.source(message_id).await?, reply_length);
    Ok(Some(match start.can_create {
        true => Thread::Linked {
            name: start.name,
            quote,
        },
        false => Thread::NotAllowed { quote },
    }))
}

/// `None` for a main message.
pub(crate) fn thread_of(message: &Message) -> Option<TimelineTarget> {
    let topic = message.subject.clone();
    let channel_id = message.stream_id.filter(|_| !topic.is_empty())?;
    Some(TimelineTarget::Topic { channel_id, topic })
}

#[cfg(test)]
mod tests;
