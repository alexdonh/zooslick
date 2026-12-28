use std::collections::{HashMap, HashSet};

use zoolip_api::{EventData, MutedUser, ProfileField, User, UserChanges, UserStatus};

use super::{Applied, patch};

#[derive(Debug, PartialEq)]
pub(crate) struct Users {
    /// Everyone we may see, with deactivated people and the server's own bots.
    pub by_id: HashMap<u64, User>,
    pub muted: HashSet<u64>,
    /// Only people with a status. Fields are never empty text.
    pub status: HashMap<u64, UserStatus>,
}

impl Users {
    pub(super) fn new(
        lists: [Vec<User>; 3],
        muted: Vec<MutedUser>,
        status: HashMap<u64, UserStatus>,
    ) -> Self {
        let users = lists.into_iter().flatten();
        let mut store = Self {
            by_id: users.map(|u| (u.user_id, u)).collect(),
            muted: muted.into_iter().map(|m| m.id).collect(),
            status: HashMap::new(),
        };
        for (id, status) in status {
            store.set_status(id, status);
        }
        store
    }

    pub(super) fn apply(&mut self, event: EventData) -> Applied {
        match event {
            EventData::UserAdded { person } => {
                self.by_id.insert(person.user_id, person);
            }
            EventData::UserRemoved { person } => {
                self.by_id.remove(&person.user_id);
                self.status.remove(&person.user_id);
            }
            EventData::UserChanged { person } => self.change(person)?,
            EventData::UserStatus { user_id, status } => self.set_status(user_id, status),
            EventData::MutedUsers { muted_users } => {
                self.muted = muted_users.into_iter().map(|m| m.id).collect();
            }
            _ => {}
        }
        Ok(())
    }

    fn change(&mut self, person: UserChanges) -> Applied {
        let user = self.by_id.get_mut(&person.user_id).ok_or("unknown user")?;
        let mut changes = person.changes;
        if let Some(email) = changes.remove("new_email") {
            changes.insert("email".into(), email);
        }
        if let Some(field) = changes.remove("custom_profile_field") {
            let id = field["id"].as_u64().ok_or("profile field without id")?;
            if field["value"].is_null() {
                user.profile_data.remove(&id);
            } else {
                let value = serde_json::from_value(field).map_err(|_| "bad profile field")?;
                user.profile_data.insert(id, value);
            }
        }
        patch(user, changes)
    }

    fn set_status(&mut self, user_id: u64, new: UserStatus) {
        let status = self.status.entry(user_id).or_default();
        if let Some(text) = new.status_text {
            status.status_text = Some(text).filter(|t| !t.is_empty());
        }
        if let Some(name) = new.emoji_name {
            let set = !name.is_empty();
            status.emoji_name = set.then_some(name);
            status.emoji_code = new.emoji_code.filter(|_| set);
            status.reaction_type = new.reaction_type.filter(|_| set);
        }
        if *status == UserStatus::default() {
            self.status.remove(&user_id);
        }
    }

    pub(super) fn keep_profile_fields(&mut self, fields: &[ProfileField]) {
        let ids: HashSet<_> = fields.iter().map(|f| f.id).collect();
        for user in self.by_id.values_mut() {
            user.profile_data.retain(|id, _| ids.contains(id));
        }
    }
}
