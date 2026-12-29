//! What we know about one organization. Made from a snapshot and kept current by events, so
//! that it always equals a snapshot taken now.

mod channels;
pub(crate) mod drafts;
pub(crate) mod emoji;
mod groups;
pub(crate) mod outbox;
mod permissions;
mod realm;
mod thread_roots;
mod unreads;
mod users;

use std::collections::HashMap;

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use zoolip_api::{Changes, EventData, Snapshot, UserSettings};

pub(crate) use channels::{Channels, TopicKey};
pub(crate) use emoji::EmojiNames;
pub(crate) use groups::Groups;
pub(crate) use realm::{Limits, RealmStore};
pub(crate) use thread_roots::ThreadRoots;
pub(crate) use unreads::{Conversation, Count, Counts, Unreads};
pub(crate) use users::Users;

/// An error means that events and state do not fit together and a new snapshot is needed.
pub(crate) type Applied = Result<(), String>;

#[derive(Debug, PartialEq)]
#[allow(dead_code)] // the view models read these
pub(crate) struct Store {
    pub user_id: u64,
    pub feature_level: u32,
    pub realm: RealmStore,
    pub users: Users,
    pub channels: Channels,
    pub groups: Groups,
    pub settings: UserSettings,
    pub alert_words: Vec<String>,
    pub unreads: Unreads,
    /// The newest message we know of in each conversation, by everyone but us. Keeps its
    /// place when that message is deleted, unlike a new snapshot.
    pub recent_dms: HashMap<Vec<u64>, u64>,
    pub thread_roots: ThreadRoots,
}

impl Store {
    pub fn new(s: Snapshot) -> Self {
        let mut store = Self {
            user_id: s.user_id,
            feature_level: s.zulip_feature_level,
            realm: RealmStore {
                settings: s.realm,
                limits: Limits {
                    max_message_length: s.max_message_length,
                    max_topic_length: s.max_topic_length,
                    max_file_upload_size_mib: s.max_file_upload_size_mib,
                    server_typing_started_expiry_period_milliseconds: s
                        .server_typing_started_expiry_period_milliseconds,
                    server_typing_started_wait_period_milliseconds: s
                        .server_typing_started_wait_period_milliseconds,
                    server_typing_stopped_wait_period_milliseconds: s
                        .server_typing_stopped_wait_period_milliseconds,
                },
                emoji: s.realm_emoji,
                profile_fields: s.custom_profile_fields,
            },
            users: Users::new(
                [s.realm_users, s.realm_non_active_users, s.cross_realm_bots],
                s.muted_users,
                s.user_status,
            ),
            channels: Channels::new(s.streams, s.subscriptions, s.channel_folders, s.user_topics),
            groups: Groups::new(s.realm_user_groups),
            settings: s.user_settings,
            alert_words: s.alert_words,
            unreads: Unreads::new(s.unread_msgs, s.user_id),
            recent_dms: HashMap::new(),
            thread_roots: ThreadRoots::default(),
        };
        for dm in s.recent_private_conversations {
            let place = Conversation::dm(dm.user_ids, s.user_id);
            store.see_dm(place, dm.max_message_id);
        }
        // the server lists only so many recent ones
        let unread = store
            .unreads
            .places()
            .map(|(place, id)| (place.clone(), id));
        for (place, id) in unread.collect::<Vec<_>>() {
            store.see_dm(place, id);
        }
        store
    }

    fn see_dm(&mut self, place: Conversation, message_id: u64) {
        if let Conversation::Dm(others) = place {
            let last = self.recent_dms.entry(others).or_default();
            *last = message_id.max(*last);
        }
    }

    pub fn apply(&mut self, event: EventData) -> Applied {
        use EventData::*;
        match event {
            Restart {
                zulip_feature_level,
                ..
            } if zulip_feature_level != self.feature_level => {
                // a new version may have more to tell than its events do
                return Err("the server was upgraded".into());
            }
            UserSettingChanged { property, value } => {
                patch(&mut self.settings, one(property, value))?;
            }
            AlertWords { alert_words } => self.alert_words = alert_words,

            ProfileFields { fields } => {
                // values of a deleted field go without an event of their own
                self.users.keep_profile_fields(&fields);
                self.realm.profile_fields = fields;
            }
            RealmChanged { .. }
            | RealmChangedMany { .. }
            | EmojiAdded { .. }
            | EmojiChanged { .. } => self.realm.apply(event)?,

            UserChanged { person } => {
                if person.changes.get("is_active") == Some(&false.into()) {
                    self.revoke(person.user_id)?;
                }
                self.users.change(person)?;
            }
            UserAdded { .. } | UserRemoved { .. } | UserStatus { .. } | MutedUsers { .. } => {
                self.users.apply(event)?
            }

            ChannelsAdded { .. }
            | ChannelsRemoved { .. }
            | ChannelChanged { .. }
            | SubscriptionsAdded { .. }
            | SubscriptionsRemoved { .. }
            | SubscriptionChanged { .. }
            | PeersAdded { .. }
            | PeersRemoved { .. }
            | FolderAdded { .. }
            | FolderChanged { .. }
            | FoldersReordered { .. }
            | UserTopic { .. } => self.channels.apply(event)?,

            GroupAdded { .. }
            | GroupChanged { .. }
            | GroupRemoved { .. }
            | GroupMembersAdded { .. }
            | GroupMembersRemoved { .. }
            | SubgroupsAdded { .. }
            | SubgroupsRemoved { .. } => self.groups.apply(event)?,

            Message { .. }
            | UpdateMessage { .. }
            | DeleteMessage { .. }
            | FlagsAdded { .. }
            | FlagsRemoved { .. } => {
                if let Message { message, .. } = &event {
                    self.see_dm(Conversation::of(message, self.user_id)?, message.id);
                }
                self.thread_roots.apply(&event);
                self.unreads.apply(&event, &self.channels, self.user_id)?;
            }

            // drafts and presence come with their own items
            _ => {}
        }
        Ok(())
    }

    /// The server takes deactivated people out of groups and permissions without an event for
    /// it. When they come back it sends events for all but permissions in channels. That gap
    /// stays until the next snapshot, and their own app starts with a new one anyway.
    fn revoke(&mut self, user_id: u64) -> Applied {
        revoke(&mut self.realm.settings, user_id)?;
        for channel in self.channels.by_id.values_mut() {
            revoke(channel, user_id)?;
        }
        self.groups.revoke(user_id)
    }
}

/// Takes a person out of every unnamed group among the fields.
fn revoke<T: Serialize + DeserializeOwned>(target: &mut T, user_id: u64) -> Applied {
    let failed = |_| "cannot take a person out of permissions";
    let mut json = serde_json::to_value(&*target).map_err(failed)?;
    for field in json.as_object_mut().into_iter().flatten() {
        if let Some(Value::Array(ids)) = field.1.get_mut("direct_members") {
            ids.retain(|id| *id != user_id);
        }
    }
    *target = serde_json::from_value(json).map_err(failed)?;
    Ok(())
}

fn one(property: String, value: Value) -> Changes {
    Changes::from_iter([(property, value)])
}

/// Overwrites fields by their name in the API. Names we do not keep are skipped.
fn patch<T: Serialize + DeserializeOwned>(target: &mut T, changes: Changes) -> Applied {
    // names only: values can be personal and end up in the log
    let names: Vec<_> = changes.keys().cloned().collect();
    let failed = |_| format!("cannot apply a change of {}", names.join(", "));
    let mut json = serde_json::to_value(&*target).map_err(failed)?;
    for (name, value) in changes {
        if let Some(field) = json.get_mut(&name) {
            *field = value;
        }
    }
    *target = serde_json::from_value(json).map_err(failed)?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;
