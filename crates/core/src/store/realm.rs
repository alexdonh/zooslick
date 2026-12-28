use std::collections::HashMap;

use zoolip_api::{Changes, EventData, ProfileField, Realm, RealmEmoji};

use super::{Applied, one, patch};

#[derive(Debug, PartialEq)]
pub(crate) struct RealmStore {
    pub settings: Realm,
    /// By id, including deactivated ones, which old reactions still use.
    pub emoji: HashMap<String, RealmEmoji>,
    pub profile_fields: Vec<ProfileField>,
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
            _ => {}
        }
        Ok(())
    }

    fn change(&mut self, changes: Changes) -> Applied {
        let prefixed = changes.into_iter().map(|(k, v)| (format!("realm_{k}"), v));
        patch(&mut self.settings, prefixed.collect())
    }
}
