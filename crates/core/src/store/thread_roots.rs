use std::collections::HashMap;

use zooslick_api::EventData;

use super::{Conversation, TopicKey};
use crate::vm::topic_move;

/// The oldest message of each topic that was looked up, by channel. Only a cache: a topic that
/// is not here has to be asked for.
#[derive(Debug, Default)]
pub(crate) struct ThreadRoots(HashMap<u64, HashMap<TopicKey, Root>>);

#[derive(Clone, Copy, Debug)]
struct Root {
    id: u64,
    /// Otherwise a good guess, to be shown until the answer comes.
    certain: bool,
}

/// What is cached does not make a store different.
impl PartialEq for ThreadRoots {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl ThreadRoots {
    pub fn get(&self, channel_id: u64, topic: &TopicKey) -> Option<u64> {
        Some(self.0.get(&channel_id)?.get(topic)?.id)
    }

    pub fn is_certain(&self, channel_id: u64, topic: &TopicKey) -> bool {
        let roots = self.0.get(&channel_id);
        roots.is_some_and(|roots| roots.get(topic).is_some_and(|root| root.certain))
    }

    pub fn set(&mut self, channel_id: u64, topic: TopicKey, id: u64) {
        let root = Root { id, certain: true };
        self.0.entry(channel_id).or_default().insert(topic, root);
    }

    /// `id` is in the topic, so the first message is that one or an older one.
    pub fn guess(&mut self, channel_id: u64, topic: TopicKey, id: u64) {
        let guess = Root { id, certain: false };
        let roots = self.0.entry(channel_id).or_default();
        let root = roots.entry(topic).or_insert(guess);
        if id < root.id {
            *root = guess;
        }
    }

    pub fn of(&self, channel_id: u64) -> impl Iterator<Item = (&TopicKey, u64)> {
        let roots = self.0.get(&channel_id).into_iter().flatten();
        roots.map(|(topic, root)| (topic, root.id))
    }

    /// For a new snapshot, as anything can have happened before it.
    pub fn doubted(mut self) -> Self {
        let roots = self.0.values_mut().flat_map(HashMap::values_mut);
        roots.for_each(|root| root.certain = false);
        self
    }

    /// Doing this twice only makes it less certain.
    pub fn apply(&mut self, event: &EventData) {
        if let EventData::DeleteMessage { message_ids, .. } = event {
            for roots in self.0.values_mut() {
                roots.retain(|_, root| !message_ids.contains(&root.id));
            }
        }
        let Some(moved) = topic_move(event) else {
            return;
        };
        if let Conversation::Topic(channel, topic) = &moved.from
            && let Some(roots) = self.0.get_mut(channel)
            && roots
                .get(topic)
                .is_some_and(|root| moved.message_ids.contains(&root.id))
        {
            roots.remove(topic);
        }
        let Conversation::Topic(channel, topic) = moved.to.place(0) else {
            return;
        };
        let Some(first) = moved.message_ids.iter().min().copied() else {
            return;
        };
        // it can be one that we may not see
        self.guess(channel, topic, first);
    }
}
