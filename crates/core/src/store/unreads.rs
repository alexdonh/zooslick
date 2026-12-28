// Behaviour and test cases ported from zulip-flutter, `lib/model/unreads.dart` and
// `test/model/unreads_test.dart`. Copyright Kandra Labs, Inc., and contributors.
// Licensed under the Apache License, Version 2.0; see NOTICE.
// Changed: rewritten in Rust with one map for all conversations.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::Arc,
};

use zoolip_api::{EventData, Message, Recipient};

use super::{Applied, Channels, Store, TopicKey};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Conversation {
    Topic(u64, TopicKey),
    /// Everyone except us, sorted; empty for messages to self.
    Dm(Vec<u64>),
}

impl Conversation {
    pub fn topic(channel_id: u64, name: impl Into<String>) -> Self {
        Self::Topic(channel_id, TopicKey::new(name))
    }

    pub fn dm(mut user_ids: Vec<u64>, self_id: u64) -> Self {
        user_ids.retain(|id| *id != self_id);
        user_ids.sort_unstable();
        Self::Dm(user_ids)
    }

    pub fn of(message: &Message, self_id: u64) -> Result<Self, String> {
        match (&message.display_recipient, message.stream_id) {
            (Recipient::Users(users), _) => {
                let ids = users.iter().map(|u| u.id).collect();
                Ok(Self::dm(ids, self_id))
            }
            (_, Some(channel)) => Ok(Self::topic(channel, &message.subject)),
            _ => Err("message without a place".into()),
        }
    }
}

/// Unread messages. The server marks messages from muted people and in channels we left as
/// read, but a little later, so such messages can be here for a moment.
#[derive(Debug, PartialEq)]
pub(crate) struct Unreads {
    /// Never empty sets.
    by_conversation: HashMap<Arc<Conversation>, BTreeSet<u64>>,
    /// Where each unread message is.
    places: HashMap<u64, Arc<Conversation>>,
    /// Those that mention us, by name or with a wildcard. The server leaves out wildcards in
    /// muted conversations at first; an edit of the message brings them back.
    mentions: HashSet<u64>,
    /// There are more unreads, too old for the server to list.
    pub old_missing: bool,
}

impl Unreads {
    pub(super) fn new(unreads: zoolip_api::Unreads, self_id: u64) -> Self {
        let mut store = Self {
            by_conversation: HashMap::new(),
            places: HashMap::new(),
            mentions: unreads.mentions.into_iter().collect(),
            old_missing: unreads.old_unreads_missing,
        };
        for topic in unreads.streams {
            let place = Conversation::topic(topic.stream_id, topic.topic);
            store.add(place, topic.unread_message_ids);
        }
        for dm in unreads.pms {
            let place = Conversation::dm(vec![dm.other_user_id], self_id);
            store.add(place, dm.unread_message_ids);
        }
        for group in unreads.huddles {
            let ids = group.user_ids_string.split(',');
            let ids = ids.filter_map(|id| id.parse().ok()).collect();
            store.add(Conversation::dm(ids, self_id), group.unread_message_ids);
        }
        store
    }

    /// An existing conversation keeps its spelling of the topic.
    fn add(&mut self, place: Conversation, ids: impl IntoIterator<Item = u64>) {
        let place = match self.by_conversation.get_key_value(&place) {
            Some((known, _)) => known.clone(),
            None => Arc::new(place),
        };
        for id in ids {
            // already listed elsewhere: keep one place per message
            if self.places.get(&id).is_some_and(|old| *old != place) {
                self.take(id);
            }
            self.places.insert(id, place.clone());
            let messages = self.by_conversation.entry(place.clone()).or_default();
            messages.insert(id);
        }
    }

    /// Removes a message but leaves its mention.
    fn take(&mut self, id: u64) -> Option<Arc<Conversation>> {
        let place = self.places.remove(&id)?;
        if let Some(messages) = self.by_conversation.get_mut(&place) {
            messages.remove(&id);
            if messages.is_empty() {
                self.by_conversation.remove(&place);
            }
        }
        Some(place)
    }

    fn remove(&mut self, ids: &[u64]) {
        for id in ids {
            self.take(*id);
            self.mentions.remove(id);
        }
    }

    fn set_mentioned(&mut self, id: u64, mentioned: bool) {
        if !mentioned {
            self.mentions.remove(&id);
        } else if self.places.contains_key(&id) {
            self.mentions.insert(id);
        }
    }

    pub(super) fn apply(
        &mut self,
        event: &EventData,
        channels: &Channels,
        self_id: u64,
    ) -> Applied {
        match event {
            EventData::Message { message, flags, .. } if !has_read(flags) => {
                self.add(Conversation::of(message, self_id)?, [message.id]);
                self.set_mentioned(message.id, has_mention(flags));
            }
            EventData::UpdateMessage {
                message_id,
                message_ids,
                flags,
                new_stream_id,
                subject,
                ..
            } => {
                if !has_read(flags) {
                    self.set_mentioned(*message_id, has_mention(flags));
                }
                if new_stream_id.is_none() && subject.is_none() {
                    return Ok(());
                }
                // All of them come from one topic. The others are read, or too old to be listed.
                let ids = message_ids.iter().copied();
                let ids: Vec<_> = ids.filter(|id| self.places.contains_key(id)).collect();
                let place = ids.first().and_then(|id| self.places.get(id));
                let Some(Conversation::Topic(channel, topic)) = place.map(|p| &**p) else {
                    return Ok(());
                };
                let channel = new_stream_id.unwrap_or(*channel);
                let topic = subject.as_ref().unwrap_or(&topic.name).clone();
                // The server reads them for us and tells nobody.
                if !channels.subscribed.contains_key(&channel) {
                    self.remove(&ids);
                    return Ok(());
                }
                // all out before the first goes in, so that a topic can change its spelling
                for id in &ids {
                    self.take(*id);
                }
                self.add(Conversation::topic(channel, topic), ids);
            }
            EventData::DeleteMessage { message_ids, .. } => self.remove(message_ids),
            EventData::FlagsAdded {
                flag,
                messages,
                all,
            } => {
                if flag == "read" && *all {
                    self.by_conversation.clear();
                    self.places.clear();
                    self.mentions.clear();
                    self.old_missing = false;
                } else if flag == "read" {
                    self.remove(messages);
                } else if is_mention(flag) {
                    for id in messages {
                        self.set_mentioned(*id, true);
                    }
                }
            }
            EventData::FlagsRemoved {
                flag,
                messages,
                message_details,
            } => {
                if is_mention(flag) {
                    for id in messages {
                        self.set_mentioned(*id, false);
                    }
                }
                if flag != "read" {
                    return Ok(());
                }
                for id in messages {
                    // no details: the message is gone by now
                    let Some(details) = message_details.get(id) else {
                        continue;
                    };
                    let place = match (&details.user_ids, details.stream_id, &details.topic) {
                        (Some(ids), ..) => Conversation::dm(ids.clone(), self_id),
                        (_, Some(channel), Some(topic)) => Conversation::topic(channel, topic),
                        _ => return Err("unread message without a place".into()),
                    };
                    self.add(place, [*id]);
                    self.set_mentioned(*id, details.mentioned);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[allow(dead_code)] // the sidebar (P3.10) and the timelines (P3.8) read these
impl Unreads {
    /// `None` when it may be one of the old unreads we do not know.
    pub fn is_unread(&self, message_id: u64) -> Option<bool> {
        let unread = self.places.contains_key(&message_id);
        (unread || !self.old_missing).then_some(unread)
    }

    /// In ascending order.
    pub fn messages(&self, place: &Conversation) -> impl Iterator<Item = u64> + '_ {
        self.by_conversation
            .get(place)
            .into_iter()
            .flatten()
            .copied()
    }

    pub fn count(&self, place: &Conversation) -> usize {
        self.by_conversation.get(place).map_or(0, BTreeSet::len)
    }

    fn sum(&self, counts: impl Fn(&Conversation) -> bool) -> usize {
        let all = self.by_conversation.iter();
        all.filter(|(place, _)| counts(place))
            .map(|(_, ids)| ids.len())
            .sum()
    }
}

/// Counts that depend on what is muted.
// ponytail: each count walks all conversations; one pass for all channels if the sidebar is slow
#[allow(dead_code)] // the sidebar (P3.10) reads these
impl Store {
    /// For the channel's row: a muted channel counts only its unmuted and followed topics.
    pub fn unread_in_channel(&self, channel_id: u64) -> usize {
        self.unreads.sum(|place| {
            matches!(place, Conversation::Topic(id, _) if *id == channel_id)
                && !self.is_muted(place)
        })
    }

    pub fn unread_in_dms(&self) -> usize {
        self.unreads
            .sum(|place| matches!(place, Conversation::Dm(_)) && !self.is_muted(place))
    }

    /// Everything that is not muted.
    pub fn unread_total(&self) -> usize {
        self.unreads.sum(|place| !self.is_muted(place))
    }

    /// Mentions count in muted channels and topics too, but not from muted people.
    pub fn unread_mentions(&self) -> usize {
        let places = &self.unreads.places;
        let mentions = self.unreads.mentions.iter();
        mentions
            .filter_map(|id| places.get(id))
            .filter(|place| matches!(***place, Conversation::Topic(..)) || !self.is_muted(place))
            .count()
    }

    pub fn is_muted(&self, place: &Conversation) -> bool {
        match place {
            Conversation::Topic(channel, topic) => self.channels.is_topic_muted(*channel, topic),
            Conversation::Dm(others) => {
                !others.is_empty() && others.iter().all(|id| self.users.muted.contains(id))
            }
        }
    }
}

fn has_read(flags: &[String]) -> bool {
    flags.iter().any(|f| f == "read")
}

fn has_mention(flags: &[String]) -> bool {
    flags.iter().any(|f| is_mention(f))
}

fn is_mention(flag: &str) -> bool {
    matches!(
        flag,
        "mentioned" | "stream_wildcard_mentioned" | "topic_wildcard_mentioned"
    )
}

#[cfg(test)]
mod tests;
