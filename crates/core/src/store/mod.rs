//! What we know about one organization. Made from a snapshot and kept current by events, so
//! that it always equals a snapshot taken now.

mod channels;
mod groups;
mod realm;
mod users;

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use zoolip_api::{Changes, EventData, Snapshot, UserSettings};

pub(crate) use channels::Channels;
pub(crate) use groups::Groups;
pub(crate) use realm::RealmStore;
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
}

impl Store {
    pub fn new(s: Snapshot) -> Self {
        Self {
            user_id: s.user_id,
            feature_level: s.zulip_feature_level,
            realm: RealmStore {
                settings: s.realm,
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

            UserAdded { .. }
            | UserRemoved { .. }
            | UserChanged { .. }
            | UserStatus { .. }
            | MutedUsers { .. } => self.users.apply(event)?,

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

            // messages, unreads, drafts and presence come with their own items
            _ => {}
        }
        Ok(())
    }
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
