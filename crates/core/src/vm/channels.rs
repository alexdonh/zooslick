//! Channels as things to find, join and change. What is not allowed comes with the reason.

use std::sync::Arc;

use zooslick_api::{Channel, ChannelChanges, NewChannel};

use super::fold;
use crate::{
    Core, Error, Result,
    content::{Block, parse, plain_text},
    store::Store,
};

/// `None` when it is allowed, else why not, for the person.
type Refusal = Option<String>;

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ChannelItem {
    pub id: u64,
    pub name: String,
    pub description: String,
    pub is_private: bool,
    pub is_joined: bool,
    pub members: u32,
    pub cannot_join: Refusal,
}

/// What a person hears of a channel. Threads and direct mentions have their own settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ChannelLevel {
    /// All new messages.
    All,
    Mentions,
    /// Not even an unread number.
    Muted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelDetails {
    pub id: u64,
    pub name: String,
    pub description: Arc<Vec<Block>>,
    /// The markdown, to edit it.
    pub description_source: String,
    pub is_private: bool,
    pub is_archived: bool,
    pub is_joined: bool,
    pub is_starred: bool,
    pub members: u32,
    /// In seconds since 1970.
    pub created_at: i64,
    pub creator: Option<String>,
    /// Only of a channel we are in.
    pub level: Option<ChannelLevel>,
    pub cannot_join: Refusal,
    pub cannot_edit: Refusal,
    pub cannot_change_privacy: Refusal,
    pub cannot_archive: Refusal,
    pub cannot_add: Refusal,
    pub cannot_remove: Refusal,
    /// After leaving, only someone else can bring us back.
    pub leaves_for_good: bool,
}

/// Zulip's palette of channel colors (hex, display name), primary hues first.
pub const CHANNEL_COLORS: &[(&str, &str)] = &[
    ("#4f8de4", "Blue"),
    ("#e4523d", "Red"),
    ("#53a063", "Green"),
    ("#bd86e5", "Purple"),
    ("#f4ae55", "Orange"),
    ("#fae589", "Yellow"),
    ("#76ce90", "Mint"),
    ("#a6c7e5", "Sky"),
    ("#e79ab5", "Pink"),
    ("#addfe5", "Aqua"),
    ("#b0a5fd", "Lavender"),
    ("#c2c2c2", "Gray"),
    ("#bfd56f", "Lime"),
    ("#f5ce6e", "Gold"),
    ("#c2726a", "Coral"),
    ("#94c849", "Leaf"),
    ("#ee7e4a", "Tangerine"),
    ("#a6dcbf", "Seafoam"),
    ("#95a5fd", "Periwinkle"),
    ("#9987e1", "Violet"),
    ("#c6a8ad", "Mauve"),
    ("#e7cc4d", "Mustard"),
    ("#c8bebf", "Silver"),
    ("#a47462", "Brown"),
];

fn is_valid_hex_color(color: &str) -> bool {
    let Some(hex) = color.strip_prefix('#') else {
        return false;
    };
    (hex.len() == 3 || hex.len() == 6) && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The colour, darker or lighter if a symbol in it would be hard to see on `background`.
pub fn legible_color(color: &str, background: &str) -> String {
    fn channels(color: &str) -> Option<[f64; 3]> {
        let hex = color
            .strip_prefix('#')
            .filter(|_| is_valid_hex_color(color))?;
        let digit = |i: usize| u8::from_str_radix(&hex[i..=i], 16).map_or(0., f64::from);
        Some(match hex.len() {
            3 => [0, 1, 2].map(|i| digit(i) * 17.),
            _ => [0, 2, 4].map(|i| digit(i) * 16. + digit(i + 1)),
        })
    }
    // as WCAG measures it
    fn luminance(color: [f64; 3]) -> f64 {
        let [r, g, b] = color.map(|c| match c / 255. {
            c if c <= 0.04045 => c / 12.92,
            c => ((c + 0.055) / 1.055).powf(2.4),
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }
    let (Some(from), Some(background)) = (channels(color), channels(background)) else {
        return color.to_owned();
    };
    let behind = luminance(background);
    let contrast = |color| {
        let own = luminance(color);
        (own.max(behind) + 0.05) / (own.min(behind) + 0.05)
    };
    // where 3 : 1 is possible at all: with black or with white
    let end = if behind > 0.18 { 0. } else { 255. };
    let steps = (0..=20).map(|step| {
        let part = f64::from(step) / 20.;
        from.map(|c| (c + (end - c) * part).round())
    });
    let mut steps = steps.skip_while(|color| contrast(*color) < 3.);
    let [r, g, b] = steps.next().unwrap_or([end; 3]).map(|c| c as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

const ARCHIVED: &str = "This channel is archived.";

fn refuse(is_allowed: bool, why: &str) -> Refusal {
    (!is_allowed).then(|| why.to_owned())
}

fn find(store: &Store, id: u64) -> Result<&Channel> {
    let channel = store.channels.by_id.get(&id);
    channel.ok_or(Error::NoSuchChannel)
}

fn cannot_join(store: &Store, channel: &Channel) -> Refusal {
    match channel.is_archived {
        true => Some(ARCHIVED.into()),
        false => refuse(
            store.can_join(channel),
            "Someone in this private channel has to add you.",
        ),
    }
}

fn level(store: &Store, id: u64) -> Option<ChannelLevel> {
    let own = &store.channels.subscribed.get(&id)?.settings;
    let general = store.settings.enable_stream_desktop_notifications;
    Some(match own.desktop_notifications.unwrap_or(general) {
        _ if own.is_muted => ChannelLevel::Muted,
        true => ChannelLevel::All,
        false => ChannelLevel::Mentions,
    })
}

impl Core {
    fn with_store<T>(&self, account_id: i64, read: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
        self.read_live(account_id, |live| {
            read(live.store.as_ref().ok_or(Error::NotConnected)?)
        })?
    }

    /// Those that the person may see, by name. An empty query finds all.
    pub fn find_channels(&self, account_id: i64, query: &str) -> Result<Vec<ChannelItem>> {
        let query = fold(query.trim().trim_start_matches('#'));
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            let channels = store.channels.by_id.values().filter(|c| !c.is_archived);
            let mut found: Vec<_> = channels
                .map(|channel| ChannelItem {
                    id: channel.stream_id,
                    name: channel.name.clone(),
                    description: plain_text(&parse(&channel.rendered_description, live.realm())),
                    is_private: channel.invite_only,
                    is_joined: store.channels.subscribed.contains_key(&channel.stream_id),
                    members: channel.subscriber_count,
                    cannot_join: cannot_join(store, channel),
                })
                .filter(|item| {
                    fold(&item.name).contains(&query) || fold(&item.description).contains(&query)
                })
                .collect();
            // names before descriptions
            found.sort_by_cached_key(|item| {
                let name = fold(&item.name);
                (!name.contains(&query), name, item.id)
            });
            Ok(found)
        })?
    }

    pub fn channel_details(&self, account_id: i64, channel_id: u64) -> Result<ChannelDetails> {
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            let channel = find(store, channel_id)?;
            let subscribed = store.channels.subscribed.get(&channel_id);
            let creator = channel.creator_id.and_then(|id| store.users.by_id.get(&id));
            let active = |is_allowed, why| match channel.is_archived {
                true => Some(ARCHIVED.into()),
                false => refuse(is_allowed, why),
            };
            let administer = "Only people who administer this channel can do this.";
            Ok(ChannelDetails {
                id: channel_id,
                name: channel.name.clone(),
                description: Arc::new(parse(&channel.rendered_description, live.realm())),
                description_source: channel.description.clone(),
                is_private: channel.invite_only,
                is_archived: channel.is_archived,
                is_joined: subscribed.is_some(),
                is_starred: subscribed.is_some_and(|s| s.settings.pin_to_top),
                members: channel.subscriber_count,
                created_at: channel.date_created,
                creator: creator.map(|user| user.full_name.clone()),
                level: level(store, channel_id),
                cannot_join: cannot_join(store, channel),
                cannot_edit: active(store.can_administer(channel), administer),
                cannot_change_privacy: active(store.can_administer(channel), administer).or_else(
                    || {
                        let why = match channel.invite_only {
                            true => "You are not allowed to make channels public.",
                            false => "You are not allowed to make channels private.",
                        };
                        refuse(store.can_change_privacy(channel), why)
                    },
                ),
                cannot_archive: active(store.can_administer(channel), administer),
                cannot_add: active(
                    store.can_add_members(channel),
                    "You are not allowed to add people to this channel.",
                ),
                cannot_remove: active(
                    store.can_remove_members(channel),
                    "You are not allowed to remove people from this channel.",
                ),
                leaves_for_good: !store.can_return(channel),
            })
        })?
    }

    /// Why the person may not create a public or a private channel.
    pub fn cannot_create_channel(&self, account_id: i64, is_private: bool) -> Result<Refusal> {
        self.with_store(account_id, |store| {
            let why = match is_private {
                true => "You are not allowed to create private channels.",
                false => "You are not allowed to create public channels.",
            };
            Ok(refuse(store.can_create_channel(is_private), why))
        })
    }

    /// Whether a new channel or an old one (`channel_id`) can have this name.
    pub fn check_channel_name(
        &self,
        account_id: i64,
        channel_id: Option<u64>,
        name: &str,
    ) -> Result<()> {
        self.with_store(account_id, |store| {
            let name = name.trim();
            if name.is_empty() {
                return Err(Error::NoChannelName);
            }
            let limit = store.realm.limits.max_stream_name_length;
            if name.chars().count() > limit {
                return Err(Error::TooLong(limit));
            }
            // archived ones keep theirs
            let mut others = store.channels.by_id.values();
            let key = name.to_lowercase();
            match others.any(|c| Some(c.stream_id) != channel_id && c.name.to_lowercase() == key) {
                true => Err(Error::ChannelNameTaken),
                false => Ok(()),
            }
        })
    }

    /// With the person in it. Its id.
    pub async fn create_channel(
        &self,
        account_id: i64,
        name: &str,
        description: &str,
        is_private: bool,
    ) -> Result<u64> {
        self.check_channel_name(account_id, None, name)?;
        self.check_description(account_id, description)?;
        let client = self.client(account_id)?;
        let channel = NewChannel {
            name: name.trim().into(),
            description: description.trim().into(),
            is_private,
            user_ids: vec![self.session.user_id(account_id)?],
        };
        self.run(async move { Ok(client.create_channel(&channel).await?) })
            .await
    }

    fn check_description(&self, account_id: i64, description: &str) -> Result<()> {
        let limit = self.with_store(account_id, |store| {
            Ok(store.realm.limits.max_stream_description_length)
        })?;
        match description.trim().chars().count() > limit {
            true => Err(Error::TooLong(limit)),
            false => Ok(()),
        }
    }

    pub async fn edit_channel(
        &self,
        account_id: i64,
        channel_id: u64,
        name: &str,
        description: &str,
    ) -> Result<()> {
        self.check_channel_name(account_id, Some(channel_id), name)?;
        self.check_description(account_id, description)?;
        let (name, description) = (name.trim().to_owned(), description.trim().to_owned());
        let changes = self.with_store(account_id, |store| {
            let old = find(store, channel_id)?;
            Ok(ChannelChanges {
                name: Some(name).filter(|name| *name != old.name),
                description: Some(description).filter(|text| *text != old.description),
                is_private: None,
            })
        })?;
        if changes == ChannelChanges::default() {
            return Ok(());
        }
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.change_channel(channel_id, &changes).await?) })
            .await
    }

    pub async fn set_channel_private(
        &self,
        account_id: i64,
        channel_id: u64,
        is_private: bool,
    ) -> Result<()> {
        let client = self.client(account_id)?;
        let changes = ChannelChanges {
            is_private: Some(is_private),
            ..Default::default()
        };
        self.run(async move { Ok(client.change_channel(channel_id, &changes).await?) })
            .await
    }

    pub async fn archive_channel(&self, account_id: i64, channel_id: u64) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.archive_channel(channel_id).await?) })
            .await
    }

    pub async fn join_channel(&self, account_id: i64, channel_id: u64) -> Result<()> {
        self.add_members(account_id, channel_id, vec![]).await
    }

    pub async fn leave_channel(&self, account_id: i64, channel_id: u64) -> Result<()> {
        self.remove_members(account_id, channel_id, vec![]).await
    }

    /// Nobody in the list means the person themselves.
    pub async fn add_members(
        &self,
        account_id: i64,
        channel_id: u64,
        user_ids: Vec<u64>,
    ) -> Result<()> {
        let (client, name) = self.channel_name(account_id, channel_id)?;
        self.run(async move { Ok(client.subscribe(&name, &user_ids).await?) })
            .await
    }

    /// Like [`Core::add_members`].
    pub async fn remove_members(
        &self,
        account_id: i64,
        channel_id: u64,
        user_ids: Vec<u64>,
    ) -> Result<()> {
        let (client, name) = self.channel_name(account_id, channel_id)?;
        self.run(async move { Ok(client.unsubscribe(&name, &user_ids).await?) })
            .await
    }

    // ponytail: the API knows channels only by name here, so a channel that was renamed this
    // very moment would be made anew; use ids when Zulip takes them
    fn channel_name(
        &self,
        account_id: i64,
        channel_id: u64,
    ) -> Result<(zooslick_api::Client, String)> {
        let name = self.with_store(account_id, |store| {
            Ok(find(store, channel_id)?.name.clone())
        })?;
        Ok((self.client(account_id)?, name))
    }

    pub async fn star_channel(&self, account_id: i64, channel_id: u64, star: bool) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move {
            let set = client.set_subscription_property(channel_id, "pin_to_top", star);
            Ok(set.await?)
        })
        .await
    }

    /// Mutes or unmutes a channel without changing its other notification overrides.
    pub async fn set_channel_muted(
        &self,
        account_id: i64,
        channel_id: u64,
        muted: bool,
    ) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move {
            let set = client.set_subscription_property(channel_id, "is_muted", muted);
            Ok(set.await?)
        })
        .await
    }

    /// Sets the user's personal color for a subscribed channel (`#rgb` or `#rrggbb`).
    pub async fn set_channel_color(
        &self,
        account_id: i64,
        channel_id: u64,
        color: String,
    ) -> Result<()> {
        let color = color.trim().to_ascii_lowercase();
        if !is_valid_hex_color(&color) {
            return Err(Error::InvalidColor);
        }
        let client = self.client(account_id)?;
        self.run(async move {
            let set = client.set_subscription_property(channel_id, "color", &color);
            Ok(set.await?)
        })
        .await
    }

    pub async fn set_channel_level(
        &self,
        account_id: i64,
        channel_id: u64,
        level: ChannelLevel,
    ) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move {
            let is_muted = level == ChannelLevel::Muted;
            // the others keep what they were, for the time after
            if !is_muted {
                for property in [
                    "desktop_notifications",
                    "audible_notifications",
                    "push_notifications",
                ] {
                    let all = level == ChannelLevel::All;
                    let set = client.set_subscription_property(channel_id, property, all);
                    set.await?;
                }
            }
            let set = client.set_subscription_property(channel_id, "is_muted", is_muted);
            Ok(set.await?)
        })
        .await
    }

    /// Asks the server, which tells us only of some.
    pub async fn channel_members(&self, account_id: i64, channel_id: u64) -> Result<Vec<u64>> {
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.subscribers(channel_id).await?) })
            .await
    }
}

#[cfg(test)]
mod tests;
