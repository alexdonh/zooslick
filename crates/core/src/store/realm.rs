use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use zooslack_api::{
    Changes, EventData, ExternalAccount, ProfileField, Realm, RealmEmoji, RealmPlayground,
    ReportReason,
};

use super::{Applied, one, patch};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct GifKeys {
    pub giphy: String,
    pub tenor: String,
    pub klipy: String,
}

#[derive(Debug, PartialEq)]
pub(crate) struct RealmStore {
    pub settings: Realm,
    pub limits: Limits,
    /// By id, including deactivated ones, which old reactions still use.
    pub emoji: HashMap<String, RealmEmoji>,
    pub report_reasons: Vec<ReportReason>,
    pub profile_fields: Vec<ProfileField>,
    /// By the names that profile fields use.
    pub external_accounts: HashMap<String, ExternalAccount>,
    pub presence_ping_seconds: u64,
    pub gif_keys: GifKeys,
    pub server_jitsi_server_url: Option<String>,
    pub server_name_changes_disabled: bool,
    pub server_avatar_changes_disabled: bool,
    pub max_avatar_file_size_mib: u64,
    pub password_min_length: usize,
    pub playgrounds: Vec<RealmPlayground>,
    pub server_can_summarize_topics: bool,
}

/// Named as in the API.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Limits {
    /// In code points.
    pub max_message_length: usize,
    pub max_topic_length: usize,
    pub max_stream_name_length: usize,
    pub max_stream_description_length: usize,
    /// 0 when uploads are switched off.
    pub max_file_upload_size_mib: u64,
    pub server_typing_started_expiry_period_milliseconds: u64,
    pub server_typing_started_wait_period_milliseconds: u64,
    pub server_typing_stopped_wait_period_milliseconds: u64,
}

impl RealmStore {
    pub(super) fn apply(&mut self, event: EventData) -> Applied {
        match event {
            EventData::RealmChanged { property, value } => self.change(one(property, value))?,
            EventData::RealmChangedMany { data } => self.change(data)?,
            EventData::EmojiAdded { emoji } => {
                self.emoji.insert(emoji.id.clone(), emoji);
            }
            EventData::EmojiChanged { emoji_id, data } => {
                let emoji = self.emoji.get_mut(&emoji_id).ok_or("unknown emoji")?;
                patch(emoji, data)?;
            }
            EventData::RealmPlaygrounds { realm_playgrounds } => {
                self.playgrounds = realm_playgrounds;
            }
            _ => {}
        }
        Ok(())
    }

    fn change(&mut self, changes: Changes) -> Applied {
        patch(&mut self.limits, changes.clone())?;
        let prefixed = changes.into_iter().map(|(k, v)| (format!("realm_{k}"), v));
        patch(&mut self.settings, prefixed.collect())
    }
}
