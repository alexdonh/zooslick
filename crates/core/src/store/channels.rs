use std::{
    collections::{BTreeSet, HashMap},
    hash::{Hash, Hasher},
};

use serde_json::Value;
use zoolip_api::{
    Channel, ChannelFolder, EventData, Subscription, SubscriptionSettings, UserTopic,
    VisibilityPolicy,
};

use super::{Applied, one, patch};

/// A topic name. Zulip treats names that differ only in case as the same topic; the spelling
/// is kept for display.
#[derive(Clone, Debug)]
pub(crate) struct TopicKey {
    pub name: String,
    folded: String,
}

impl TopicKey {
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        let folded = name.to_lowercase();
        Self { name, folded }
    }

    /// The same for all spellings.
    pub fn folded(&self) -> &str {
        &self.folded
    }
}

impl PartialEq for TopicKey {
    fn eq(&self, other: &Self) -> bool {
        self.folded == other.folded
    }
}

impl Eq for TopicKey {}

impl Hash for TopicKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.folded.hash(state);
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct Channels {
    /// Every channel we may see.
    pub by_id: HashMap<u64, Channel>,
    /// The ones we are in.
    pub subscribed: HashMap<u64, Subscribed>,
    pub folders: HashMap<u64, ChannelFolder>,
    /// Muted, unmuted and followed topics; all others have the policy `None`.
    pub topic_policies: HashMap<(u64, TopicKey), VisibilityPolicy>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Subscribed {
    pub settings: SubscriptionSettings,
    pub subscribers: BTreeSet<u64>,
    /// False when the server listed only some of them.
    pub all_subscribers_known: bool,
}

impl Channels {
    pub(super) fn new(
        channels: Vec<Channel>,
        subscriptions: Vec<Subscription>,
        folders: Vec<ChannelFolder>,
        topics: Vec<UserTopic>,
    ) -> Self {
        let mut store = Self {
            by_id: channels.into_iter().map(|c| (c.stream_id, c)).collect(),
            subscribed: HashMap::new(),
            folders: folders.into_iter().map(|f| (f.id, f)).collect(),
            topic_policies: HashMap::new(),
        };
        for subscription in subscriptions {
            store.subscribe(subscription);
        }
        for topic in topics {
            store.set_topic_policy(topic);
        }
        store
    }

    fn subscribe(&mut self, subscription: Subscription) {
        let id = subscription.channel.stream_id;
        self.by_id.insert(id, subscription.channel);
        let all_subscribers_known = subscription.subscribers.is_some();
        let subscribers = subscription
            .subscribers
            .or(subscription.partial_subscribers)
            .unwrap_or_default();
        let subscribed = Subscribed {
            settings: subscription.settings,
            subscribers: subscribers.into_iter().collect(),
            all_subscribers_known,
        };
        self.subscribed.insert(id, subscribed);
    }

    fn set_topic_policy(&mut self, topic: UserTopic) {
        let key = (topic.stream_id, TopicKey::new(topic.topic_name));
        if topic.visibility_policy == VisibilityPolicy::None {
            self.topic_policies.remove(&key);
        } else {
            self.topic_policies.insert(key, topic.visibility_policy);
        }
    }

    /// A topic's own policy wins over its channel's. Channels we are not in count as muted.
    pub fn is_topic_muted(&self, channel_id: u64, topic: &TopicKey) -> bool {
        match self.topic_policies.get(&(channel_id, topic.clone())) {
            Some(VisibilityPolicy::Muted) => true,
            Some(VisibilityPolicy::Unmuted | VisibilityPolicy::Followed) => false,
            _ => {
                let subscribed = self.subscribed.get(&channel_id);
                subscribed.is_none_or(|s| s.settings.is_muted)
            }
        }
    }

    pub(super) fn apply(&mut self, event: EventData) -> Applied {
        match event {
            EventData::ChannelsAdded { streams } => {
                self.by_id
                    .extend(streams.into_iter().map(|c| (c.stream_id, c)));
            }
            EventData::ChannelsRemoved { stream_ids } => {
                for id in stream_ids {
                    self.by_id.remove(&id);
                    self.subscribed.remove(&id);
                }
            }
            EventData::ChannelChanged {
                stream_id,
                property,
                value,
                rendered_description,
                history_public_to_subscribers,
                is_web_public,
            } => {
                let mut changes = one(property, value);
                let mut also = |name: &str, value: Option<Value>| {
                    changes.extend(value.map(|v| (name.to_owned(), v)));
                };
                also(
                    "rendered_description",
                    rendered_description.map(Value::from),
                );
                also(
                    "history_public_to_subscribers",
                    history_public_to_subscribers.map(Value::from),
                );
                also("is_web_public", is_web_public.map(Value::from));
                let channel = self.by_id.get_mut(&stream_id).ok_or("unknown channel")?;
                patch(channel, changes)?;
            }
            EventData::SubscriptionsAdded { subscriptions } => {
                for mut subscription in subscriptions {
                    // the count was taken before we came in, the list after
                    if let Some(all) = &subscription.subscribers {
                        subscription.channel.subscriber_count = all.len() as u32;
                    }
                    self.subscribe(subscription);
                }
            }
            EventData::SubscriptionsRemoved { subscriptions } => {
                for channel in subscriptions {
                    let was_in = self.subscribed.remove(&channel.stream_id).is_some();
                    if let Some(channel) = self.by_id.get_mut(&channel.stream_id) {
                        // the event for people who come and go is only for the others
                        let count = channel.subscriber_count;
                        channel.subscriber_count = count.saturating_sub(u32::from(was_in));
                    }
                }
            }
            EventData::SubscriptionChanged {
                stream_id,
                property,
                value,
            } => {
                let subscribed = self.subscribed.get_mut(&stream_id);
                let subscribed = subscribed.ok_or("not in this channel")?;
                patch(&mut subscribed.settings, one(property, value))?;
            }
            // These also come for channels we are not in, whose people we do not track.
            EventData::PeersAdded {
                stream_ids,
                user_ids,
            } => {
                for id in stream_ids {
                    if let Some(channel) = self.by_id.get_mut(&id) {
                        channel.subscriber_count += user_ids.len() as u32;
                    }
                    if let Some(channel) = self.subscribed.get_mut(&id) {
                        channel.subscribers.extend(&user_ids);
                    }
                }
            }
            EventData::PeersRemoved {
                stream_ids,
                user_ids,
            } => {
                for id in stream_ids {
                    if let Some(channel) = self.by_id.get_mut(&id) {
                        let count = channel.subscriber_count;
                        channel.subscriber_count = count.saturating_sub(user_ids.len() as u32);
                    }
                    if let Some(channel) = self.subscribed.get_mut(&id) {
                        channel.subscribers.retain(|id| !user_ids.contains(id));
                    }
                }
            }
            EventData::FolderAdded { channel_folder } => {
                self.folders.insert(channel_folder.id, channel_folder);
            }
            EventData::FolderChanged {
                channel_folder_id,
                data,
            } => {
                let folder = self.folders.get_mut(&channel_folder_id);
                patch(folder.ok_or("unknown folder")?, data)?;
            }
            EventData::FoldersReordered { order } => {
                for (position, id) in order.into_iter().enumerate() {
                    let folder = self.folders.get_mut(&id).ok_or("unknown folder")?;
                    folder.order = position as i64;
                }
            }
            EventData::UserTopic { user_topic } => self.set_topic_policy(user_topic),
            _ => {}
        }
        Ok(())
    }
}
