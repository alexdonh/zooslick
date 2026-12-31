//! What we know about one organization. Made from a snapshot and kept current by events, so
//! that it always equals a snapshot taken now.

pub(crate) mod cache;
mod channels;
pub(crate) mod drafts;
pub(crate) mod emoji;
mod groups;
pub(crate) mod outbox;
mod permissions;
mod presence;
mod realm;
mod thread_roots;
mod unreads;
mod users;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use zooslick_api::{
    Changes, Device, Draft, EventData, PresenceUpdate, Reminder, SavedSnippet, ScheduledMessage,
    Snapshot, UserSettings,
};

pub(crate) use channels::{Channels, TopicKey};
pub(crate) use emoji::EmojiNames;
pub(crate) use groups::Groups;
pub use presence::Availability;
pub(crate) use presence::Presences;
pub(crate) use realm::{GifKeys, Limits, RealmStore};
pub(crate) use thread_roots::ThreadRoots;
pub(crate) use unreads::{Conversation, Count, Counts, Unreads, has_mention, is_mention};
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
    pub presences: Presences,
    pub channels: Channels,
    pub groups: Groups,
    pub settings: UserSettings,
    pub alert_words: Vec<String>,
    pub unreads: Unreads,
    /// The newest message we know of in each conversation, by everyone but us. Keeps its
    /// place when that message is deleted, unlike a new snapshot.
    pub recent_dms: HashMap<Vec<u64>, u64>,
    pub thread_roots: ThreadRoots,
    pub starred: BTreeSet<u64>,
    /// As the server has them. Always empty while the person has them not synchronized.
    pub drafts: BTreeMap<u64, Draft>,
    /// Not sent yet, or failed.
    pub scheduled: BTreeMap<u64, ScheduledMessage>,
    pub reminders: BTreeMap<u64, Reminder>,
    pub saved_snippets: BTreeMap<u64, SavedSnippet>,
    /// Those that get notifications, by id.
    pub devices: HashMap<u64, Device>,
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
                    max_stream_name_length: s.max_stream_name_length,
                    max_stream_description_length: s.max_stream_description_length,
                    max_file_upload_size_mib: s.max_file_upload_size_mib,
                    server_typing_started_expiry_period_milliseconds: s
                        .server_typing_started_expiry_period_milliseconds,
                    server_typing_started_wait_period_milliseconds: s
                        .server_typing_started_wait_period_milliseconds,
                    server_typing_stopped_wait_period_milliseconds: s
                        .server_typing_stopped_wait_period_milliseconds,
                },
                emoji: s.realm_emoji,
                report_reasons: s.server_report_message_types,
                profile_fields: s.custom_profile_fields,
                external_accounts: s.realm_default_external_accounts,
                presence_ping_seconds: s.server_presence_ping_interval_seconds,
                gif_keys: GifKeys {
                    giphy: s.giphy_api_key,
                    tenor: s.tenor_api_key,
                    klipy: s.klipy_api_key,
                },
                server_jitsi_server_url: s.server_jitsi_server_url,
                server_name_changes_disabled: s.server_name_changes_disabled,
                server_avatar_changes_disabled: s.server_avatar_changes_disabled,
                max_avatar_file_size_mib: s.max_avatar_file_size_mib,
                password_min_length: s.password_min_length,
                playgrounds: s.realm_playgrounds,
                server_can_summarize_topics: s.server_can_summarize_topics,
            },
            presences: Presences::new(
                PresenceUpdate {
                    presence_last_update_id: s.presence_last_update_id,
                    server_timestamp: s.server_timestamp,
                    presences: s.presences,
                },
                s.server_presence_offline_threshold_seconds,
            ),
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
            starred: s.starred_messages.into_iter().collect(),
            drafts: BTreeMap::new(),
            scheduled: BTreeMap::new(),
            reminders: BTreeMap::new(),
            saved_snippets: BTreeMap::new(),
            devices: s.devices,
        };
        store.add_drafts(s.drafts);
        store.add_scheduled(s.scheduled_messages);
        store.add_reminders(s.reminders);
        store.add_snippets(s.saved_snippets);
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

    fn add_drafts(&mut self, drafts: Vec<Draft>) {
        let drafts = drafts.into_iter();
        self.drafts
            .extend(drafts.filter_map(|draft| Some((draft.id?, draft))));
    }

    fn add_scheduled(&mut self, messages: Vec<ScheduledMessage>) {
        let messages = messages.into_iter();
        self.scheduled
            .extend(messages.map(|message| (message.scheduled_message_id, message)));
    }

    fn add_reminders(&mut self, reminders: Vec<Reminder>) {
        let reminders = reminders.into_iter();
        self.reminders
            .extend(reminders.map(|reminder| (reminder.reminder_id, reminder)));
    }

    fn add_snippets(&mut self, snippets: Vec<SavedSnippet>) {
        let snippets = snippets.into_iter();
        self.saved_snippets
            .extend(snippets.map(|snippet| (snippet.id, snippet)));
    }

    fn star(&mut self, event: &EventData) {
        match event {
            EventData::FlagsAdded { flag, messages, .. } if flag == "starred" => {
                self.starred.extend(messages);
            }
            EventData::FlagsRemoved { flag, messages, .. } if flag == "starred" => {
                self.starred.retain(|id| !messages.contains(id));
            }
            EventData::DeleteMessage { message_ids, .. } => {
                self.starred.retain(|id| !message_ids.contains(id));
            }
            _ => {}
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
                // the server deletes them without an event
                if !self.settings.enable_drafts_synchronization {
                    self.drafts.clear();
                }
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
            | EmojiChanged { .. }
            | RealmPlaygrounds { .. } => self.realm.apply(event)?,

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
                self.star(&event);
                self.thread_roots.apply(&event);
                self.unreads.apply(&event, &self.channels, self.user_id)?;
            }

            DraftsAdded { drafts } => self.add_drafts(drafts),
            DraftChanged { draft } => self.add_drafts(vec![draft]),
            DraftRemoved { draft_id } => drop(self.drafts.remove(&draft_id)),
            ScheduledAdded { scheduled_messages } => self.add_scheduled(scheduled_messages),
            ScheduledChanged { scheduled_message } => self.add_scheduled(vec![scheduled_message]),
            ScheduledRemoved {
                scheduled_message_id,
            } => drop(self.scheduled.remove(&scheduled_message_id)),
            RemindersAdded { reminders } => self.add_reminders(reminders),
            ReminderRemoved { reminder_id } => drop(self.reminders.remove(&reminder_id)),
            SnippetAdded { saved_snippet } | SnippetChanged { saved_snippet } => {
                self.add_snippets(vec![saved_snippet]);
            }
            SnippetRemoved { saved_snippet_id } => {
                drop(self.saved_snippets.remove(&saved_snippet_id));
            }

            Presence { presences } => self.presences.add(presences),

            DeviceAdded { device_id } => {
                self.devices.insert(device_id, Device::default());
            }
            DeviceRemoved { device_id } => drop(self.devices.remove(&device_id)),
            DeviceChanged { device_id, changes } => {
                if let Some(device) = self.devices.get_mut(&device_id) {
                    patch(device, changes)?;
                }
            }

            _ => {}
        }
        Ok(())
    }

    /// `None` for those who have none.
    pub fn availability(&self, user_id: u64) -> Option<Availability> {
        let user = self.users.by_id.get(&user_id)?;
        if user.is_bot || !user.is_active || self.realm.settings.realm_presence_disabled {
            return None;
        }
        Some(
            match (user_id == self.user_id, self.settings.presence_enabled) {
                (true, true) => Availability::Active,
                (true, false) => Availability::Offline,
                _ => self.presences.of(user_id),
            },
        )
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
