//! People: who they are, whether they are there, and what they say about it.

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;
use url::Url;
use zoolip_api::{
    Emoji, ExternalAccount, ProfileField, ProfileFieldType, ReactionType, Role, User,
};

pub use crate::store::Availability;

use super::{TimelineTarget, fold, message::emoji_code, person, timeline::emoji_look};
use crate::{
    Core, Error, Result,
    content::{Block, Inline, local_day, parse},
    store::{Conversation, Store},
};

/// In code points. The server has no setting for it.
pub const MAX_STATUS: usize = 60;

/// What someone chose to show next to their name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusEmoji {
    pub name: String,
    /// The character, unless it is an image.
    pub emoji: Option<String>,
    pub image_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonRow {
    pub id: u64,
    pub name: String,
    pub avatar_url: String,
    pub is_bot: bool,
    pub is_me: bool,
    pub availability: Option<Availability>,
    pub status_text: Option<String>,
    pub status_emoji: Option<StatusEmoji>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub person: PersonRow,
    /// Larger than that of the row.
    pub picture_url: String,
    /// Such as "Moderator" or "Bot of Alice".
    pub role: String,
    /// Such as "Active now" or "Last seen: Yesterday".
    pub last_seen: Option<String>,
    /// `None` if it is hidden from us.
    pub email: Option<String>,
    /// Such as "5:33 PM", if we know their time zone.
    pub local_time: Option<String>,
    pub fields: Vec<ProfileRow>,
    pub groups: Vec<GroupRow>,
    pub is_active: bool,
    pub is_muted: bool,
}

/// Something about a person that this organization asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileRow {
    pub name: String,
    pub value: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupRow {
    pub id: u64,
    pub name: String,
    pub description: String,
    /// Also those of the groups in it.
    pub members: Vec<u64>,
}

pub(crate) fn status_emoji(store: &Store, realm: &Url, user_id: u64) -> Option<StatusEmoji> {
    let status = store.users.status.get(&user_id)?;
    let (name, code) = (status.emoji_name.as_ref()?, status.emoji_code.as_ref()?);
    let (emoji, image_url) = emoji_look(store, realm, status.reaction_type?, code);
    Some(StatusEmoji {
        name: name.clone(),
        emoji,
        image_url,
    })
}

pub(crate) fn status_text(store: &Store, user_id: u64) -> Option<String> {
    store.users.status.get(&user_id)?.status_text.clone()
}

fn row(store: &Store, realm: &Url, user: &User) -> PersonRow {
    PersonRow {
        id: user.user_id,
        name: user.full_name.clone(),
        avatar_url: person(store, realm, user.user_id, "", None).1,
        is_bot: user.is_bot,
        is_me: user.user_id == store.user_id,
        availability: store.availability(user.user_id),
        status_text: status_text(store, user.user_id),
        status_emoji: status_emoji(store, realm, user.user_id),
    }
}

fn role(store: &Store, user: &User) -> String {
    if user.is_bot {
        let owner = user.bot_owner_id.and_then(|id| store.users.by_id.get(&id));
        return owner.map_or("Bot".into(), |owner| format!("Bot of {}", owner.full_name));
    }
    match user.role {
        Role::Owner => "Owner",
        Role::Administrator => "Administrator",
        Role::Moderator => "Moderator",
        Role::Guest => "Guest",
        Role::Member | Role::Unknown => "Member",
    }
    .into()
}

fn last_seen(store: &Store, user: &User) -> Option<String> {
    Some(match store.availability(user.user_id)? {
        Availability::Active => "Active now".into(),
        Availability::Idle => "Away from the computer".into(),
        Availability::Offline => match store.presences.last_active(user.user_id) {
            Some(_) if user.user_id == store.user_id => "Invisible".into(),
            Some(time) => format!("Last seen: {}", local_day(time)),
            None => "Offline".into(),
        },
    })
}

fn clock_in(zone: &str, now: Timestamp) -> Option<String> {
    let time = now.in_tz(zone).ok()?;
    Some(time.strftime("%-I:%M %p").to_string())
}

fn text(text: impl Into<String>) -> Inline {
    Inline::Text {
        text: text.into(),
        mark: None,
    }
}

fn link(url: String, name: &str) -> Inline {
    Inline::Link {
        url,
        content: vec![text(name)],
    }
}

/// `None` for what cannot be shown, such as people whom we do not know.
fn field_value(
    field: &ProfileField,
    value: &str,
    html: Option<&str>,
    accounts: &HashMap<String, ExternalAccount>,
    store: &Store,
    realm: &Url,
) -> Option<Vec<Block>> {
    let data = || serde_json::from_str::<serde_json::Value>(&field.field_data).ok();
    let content = match field.kind {
        ProfileFieldType::LongText => {
            return Some(html.map_or_else(
                || vec![Block::Paragraph(vec![text(value)])],
                |html| parse(html, realm),
            ));
        }
        ProfileFieldType::Choice => {
            let data = data()?;
            vec![text(data[value]["text"].as_str().unwrap_or(value))]
        }
        ProfileFieldType::Date => {
            let date = value.parse::<jiff::civil::Date>();
            vec![text(date.map_or(value.to_owned(), |date| {
                date.strftime("%B %-d, %Y").to_string()
            }))]
        }
        ProfileFieldType::Link => {
            let url = Url::parse(value).ok()?;
            vec![link(url.into(), value)]
        }
        ProfileFieldType::User => {
            let ids = serde_json::from_str::<Vec<u64>>(value).ok()?;
            let known = ids.iter().filter_map(|id| store.users.by_id.get(id));
            let mut names = vec![];
            for user in known {
                if !names.is_empty() {
                    names.push(text(" "));
                }
                names.push(Inline::UserMention {
                    user_id: Some(user.user_id),
                    silent: true,
                    text: user.full_name.clone(),
                });
            }
            if names.is_empty() {
                return None;
            }
            names
        }
        ProfileFieldType::ExternalAccount => {
            let data = data()?;
            let pattern = match data["subtype"].as_str()? {
                "custom" => data["url_pattern"].as_str(),
                known => accounts.get(known).map(|account| &*account.url_pattern),
            };
            let url = pattern.filter(|pattern| !pattern.is_empty());
            let url = url.map(|pattern| pattern.replace("%(username)s", value));
            let url = url.and_then(|url| Url::parse(&url).ok());
            vec![url.map_or_else(|| text(value), |url| link(url.into(), value))]
        }
        ProfileFieldType::ShortText | ProfileFieldType::Pronouns | ProfileFieldType::Unknown => {
            vec![text(value)]
        }
    };
    Some(vec![Block::Paragraph(content)])
}

fn profile(store: &Store, realm: &Url, user: &User, now: Timestamp) -> Profile {
    let mut fields: Vec<_> = store.realm.profile_fields.iter().collect();
    fields.sort_by_key(|field| (field.order, field.id));
    let fields = fields.into_iter().filter_map(|field| {
        let known = user.profile_data.get(&field.id)?;
        let value = Some(&*known.value).filter(|value| !value.is_empty())?;
        let (html, accounts) = (
            known.rendered_value.as_deref(),
            &store.realm.external_accounts,
        );
        Some(ProfileRow {
            name: field.name.clone(),
            value: field_value(field, value, html, accounts, store, realm)?,
        })
    });
    let real = user.delivery_email.as_ref();
    Profile {
        picture_url: realm
            .join(&format!("/avatar/{}/medium", user.user_id))
            .map_or_else(|_| String::new(), String::from),
        role: role(store, user),
        last_seen: last_seen(store, user),
        email: real.filter(|_| !user.is_bot).cloned(),
        local_time: clock_in(&user.timezone, now).filter(|_| !user.is_bot),
        fields: fields.collect(),
        groups: store
            .groups
            .named()
            .filter(|group| store.groups.members(group.id).contains(&user.user_id))
            .map(|group| group_row(store, group))
            .collect(),
        is_active: user.is_active,
        is_muted: store.users.muted.contains(&user.user_id),
        person: row(store, realm, user),
    }
}

fn group_row(store: &Store, group: &zoolip_api::UserGroup) -> GroupRow {
    GroupRow {
        id: group.id,
        name: group.name.clone(),
        description: group.description.clone(),
        members: store.groups.members(group.id).into_iter().collect(),
    }
}

/// Texts with names of emoji that people often want.
pub const STATUS_CHOICES: [(&str, &str); 7] = [
    ("Busy", "working_on_it"),
    ("In a meeting", "calendar"),
    ("Commuting", "bus"),
    ("Out sick", "hurt"),
    ("On vacation", "palm_tree"),
    ("Working remotely", "house"),
    ("At the office", "office"),
];

impl Core {
    pub fn profile(&self, account_id: i64, user_id: u64) -> Result<Profile> {
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            let user = store.users.by_id.get(&user_id).ok_or(Error::NoSuchPerson)?;
            Ok(profile(store, live.realm(), user, Timestamp::now()))
        })?
    }

    /// The person themselves.
    pub fn me(&self, account_id: i64) -> Result<PersonRow> {
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            let user = store.users.by_id.get(&store.user_id);
            Ok(row(store, live.realm(), user.ok_or(Error::NoSuchPerson)?))
        })?
    }

    /// Those of `user_ids` whose names have the query in them, by name.
    pub fn people_among(
        &self,
        account_id: i64,
        user_ids: &[u64],
        query: &str,
    ) -> Result<Vec<PersonRow>> {
        let user_ids: HashSet<_> = user_ids.iter().collect();
        self.people(account_id, query, |id| user_ids.contains(&id))
    }

    /// Everyone but `user_ids`.
    pub fn people_beside(
        &self,
        account_id: i64,
        user_ids: &[u64],
        query: &str,
    ) -> Result<Vec<PersonRow>> {
        let user_ids: HashSet<_> = user_ids.iter().collect();
        self.people(account_id, query, |id| !user_ids.contains(&id))
    }

    fn people(
        &self,
        account_id: i64,
        query: &str,
        is_wanted: impl Fn(u64) -> bool,
    ) -> Result<Vec<PersonRow>> {
        let query = fold(query.trim().trim_start_matches('@'));
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            let users = store.users.by_id.values();
            let users = users.filter(|user| {
                user.is_active
                    && !user.is_system_bot
                    && is_wanted(user.user_id)
                    && fold(&user.full_name).contains(&query)
            });
            let mut rows: Vec<_> = users.map(|user| row(store, live.realm(), user)).collect();
            rows.sort_by_cached_key(|row| (row.is_bot, fold(&row.name), row.id));
            Ok(rows)
        })?
    }

    /// Those that people made, by name.
    pub fn find_groups(&self, account_id: i64, query: &str) -> Result<Vec<GroupRow>> {
        let query = fold(query.trim().trim_start_matches('@'));
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            let groups = store.groups.named();
            let groups = groups.filter(|group| fold(&group.name).contains(&query));
            let mut rows: Vec<_> = groups.map(|group| group_row(store, group)).collect();
            rows.sort_by_cached_key(|row| (fold(&row.name), row.id));
            Ok(rows)
        })?
    }

    /// The conversation with these people. Whoever asks need not be among them.
    pub fn dm_with(&self, account_id: i64, user_ids: Vec<u64>) -> Result<TimelineTarget> {
        let me = self.session.user_id(account_id)?;
        let Conversation::Dm(user_ids) = Conversation::dm(user_ids, me) else {
            unreachable!("made as one")
        };
        Ok(TimelineTarget::Dm { user_ids })
    }

    /// `emoji` is a name. Nothing at all clears the status.
    pub async fn set_status(
        &self,
        account_id: i64,
        text: &str,
        emoji: Option<String>,
    ) -> Result<()> {
        let text = text.trim().to_owned();
        if text.chars().count() > MAX_STATUS {
            return Err(Error::TooLong(MAX_STATUS));
        }
        let client = self.client(account_id)?;
        let emoji: Option<(String, (String, ReactionType))> = match emoji {
            Some(name) => {
                let code = self.read_live(account_id, |live| {
                    emoji_code(live.store.as_ref()?, &live.emoji, &name)
                })?;
                Some((name, code.ok_or(Error::UnknownEmoji)?))
            }
            None => None,
        };
        self.run(async move {
            let emoji = emoji.as_ref().map(|(name, (code, kind))| Emoji {
                name,
                code,
                reaction_type: *kind,
            });
            Ok(client.set_status(&text, emoji).await?)
        })
        .await
    }

    /// Others always see an invisible person as offline.
    pub async fn set_invisible(&self, account_id: i64, is_invisible: bool) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move {
            let set = client.change_setting("presence_enabled", !is_invisible);
            Ok(set.await?)
        })
        .await
    }

    /// Hides what they write.
    pub async fn mute_person(&self, account_id: i64, user_id: u64, mute: bool) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move {
            match mute {
                true => client.mute_user(user_id).await?,
                false => client.unmute_user(user_id).await?,
            }
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
mod tests;
