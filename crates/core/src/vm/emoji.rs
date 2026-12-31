//! The emoji to choose from, how often they are used, and those of the organization.

use zooslick_api::{EventData, ReactionType};

use super::{
    Completion,
    composer::{POPULAR, ZULIP, emoji_row},
    message::emoji_code,
};
use crate::{
    Core, Error, Result,
    content::emoji_from_code,
    store::{EmojiNames, Store},
    sync::LiveData,
};

/// The codes of a category on each line, from [`EmojiCategory::Smileys`] on. The server gives
/// only names, so this comes from the `emoji_codes.json` of Zulip 13.5.
const CATALOG: &str = include_str!("../data/emoji.txt");

const USED: &str = "emoji_use";
/// What one more use takes from the weight of all others.
const FADE: f64 = 0.97;
/// Popular ones start with this, so that they go only after others were used some times.
const HEAD_START: f64 = 1.5;
const MOST_USED: usize = 36;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum EmojiCategory {
    Frequent,
    Smileys,
    People,
    Nature,
    Food,
    Activities,
    Travel,
    Objects,
    Symbols,
    Flags,
    Custom,
}

impl EmojiCategory {
    pub fn title(self) -> &'static str {
        match self {
            Self::Frequent => "Frequently used",
            Self::Smileys => "Smileys & emotion",
            Self::People => "People & body",
            Self::Nature => "Animals & nature",
            Self::Food => "Food & drink",
            Self::Activities => "Activities",
            Self::Travel => "Travel & places",
            Self::Objects => "Objects",
            Self::Symbols => "Symbols",
            Self::Flags => "Flags",
            Self::Custom => "Custom",
        }
    }
}

/// Never empty.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct EmojiSection {
    pub category: EmojiCategory,
    /// All are [`super::CompletionKind::Emoji`].
    pub emoji: Vec<Completion>,
}

/// What we used, the most used first, with weights.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct EmojiUse(Vec<(ReactionType, String, f64)>);

impl Default for EmojiUse {
    fn default() -> Self {
        let popular = POPULAR.map(|code| (ReactionType::UnicodeEmoji, code.into(), HEAD_START));
        Self(popular.into())
    }
}

impl EmojiUse {
    fn count(&mut self, kind: ReactionType, code: &str) {
        self.0.iter_mut().for_each(|(.., weight)| *weight *= FADE);
        match self
            .0
            .iter_mut()
            .find(|(k, c, _)| (*k, &**c) == (kind, code))
        {
            Some((.., weight)) => *weight += 1.,
            None => self.0.push((kind, code.into(), 1.)),
        }
        self.0.sort_by(|a, b| b.2.total_cmp(&a.2));
        self.0.truncate(MOST_USED);
    }
}

/// Whether the event can change what [`Core::emoji_sections`] or [`Core::can_add_emoji`] say.
pub(crate) fn emoji_depend_on(event: &EventData) -> bool {
    use EventData::*;
    matches!(
        event,
        EmojiAdded { .. }
            | EmojiChanged { .. }
            | RealmChanged { .. }
            | RealmChangedMany { .. }
            | UserChanged { .. }
            | GroupMembersAdded { .. }
            | GroupMembersRemoved { .. }
            | SubgroupsAdded { .. }
            | SubgroupsRemoved { .. }
    )
}

impl Core {
    /// Everything to choose from. Empty until the account was connected once.
    pub fn emoji_sections(&self, account_id: i64) -> Result<Vec<EmojiSection>> {
        self.read_live(account_id, sections)
    }

    /// The most used ones first.
    pub fn frequent_emoji(&self, account_id: i64, limit: u32) -> Result<Vec<Completion>> {
        self.read_live(account_id, |live| frequent(live, limit as usize))
    }

    /// Says so when there may be other emoji than before, or other rights to change them.
    pub fn emoji_changes(&self, account_id: i64) -> Result<async_channel::Receiver<()>> {
        let (sender, receiver) = async_channel::bounded(1);
        self.with_live(account_id, |live| {
            live.emoji_watchers.push(sender);
            Ok(receiver)
        })
    }

    /// Call this when someone picked an emoji for a text. Reactions count by themselves.
    pub fn emoji_picked(&self, account_id: i64, name: &str) {
        let found = self.read_live(account_id, |live| {
            emoji_code(live.store.as_ref()?, &live.emoji, name)
        });
        if let Ok(Some((code, kind))) = found {
            self.count_emoji(account_id, kind, &code);
        }
    }

    /// Not worth an error for the person, who did something else with the emoji.
    pub(super) fn count_emoji(&self, account_id: i64, kind: ReactionType, code: &str) {
        let used = self.with_live(account_id, |live| {
            live.emoji_use.count(kind, code);
            live.emoji_changed();
            Ok(serde_json::json!(live.emoji_use).to_string())
        });
        let saved = used.and_then(|used| self.set_account_setting(account_id, USED, &used));
        if let Err(e) = saved {
            tracing::warn!("cannot remember the use of an emoji: {e}");
        }
    }

    pub(crate) fn emoji_use(&self, account_id: i64) -> Result<EmojiUse> {
        let saved = self.account_setting(account_id, USED)?;
        let saved = saved.and_then(|json| serde_json::from_str(&json).ok());
        Ok(saved.unwrap_or_default())
    }

    pub fn can_add_emoji(&self, account_id: i64) -> Result<bool> {
        self.read_live(account_id, |live| {
            live.store.as_ref().is_some_and(Store::can_add_emoji)
        })
    }

    /// False for those that are not the organization's own.
    pub fn can_remove_emoji(&self, account_id: i64, name: &str) -> Result<bool> {
        self.read_live(account_id, |live| {
            let Some(store) = &live.store else {
                return false;
            };
            let mut custom = store.realm.emoji.values();
            custom.any(|e| !e.deactivated && e.name == name && store.can_remove_emoji(e))
        })
    }

    /// The name as Zulip writes it, if a new emoji can have it.
    pub fn check_emoji_name(&self, account_id: i64, name: &str) -> Result<String> {
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            new_name(store, &live.emoji, name)
        })?
    }

    /// Everyone in the organization can use it then.
    pub async fn add_emoji(&self, account_id: i64, name: &str, picture: Vec<u8>) -> Result<()> {
        let client = self.client(account_id)?;
        let name = self.check_emoji_name(account_id, name)?;
        self.run(async move { Ok(client.add_custom_emoji(&name, picture).await?) })
            .await
    }

    /// Nobody can use it any more; where it was used, it stays.
    pub async fn remove_emoji(&self, account_id: i64, name: String) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.remove_custom_emoji(&name).await?) })
            .await
    }
}

fn sections(live: &LiveData) -> Vec<EmojiSection> {
    use EmojiCategory::*;
    let Some(store) = &live.store else {
        return vec![];
    };
    let row = |kind, code: &str| row(live, store, kind, code);
    let unicode = |code: &str| row(ReactionType::UnicodeEmoji, code);

    let mut catalog: Vec<Vec<_>> = CATALOG
        .lines()
        .map(|line| line.split(' ').filter_map(unicode).collect())
        .collect();
    let known: std::collections::HashSet<_> = CATALOG.split_whitespace().collect();
    // newer than our list
    let codes = live.emoji.code_to_names.keys();
    let new = codes.filter(|code| !known.contains(&***code));
    let symbols = &mut catalog[7];
    symbols.extend(new.filter_map(|code| unicode(code)));

    let custom = store.realm.emoji.values().filter(|e| !e.deactivated);
    let mut custom: Vec<_> = custom.map(|e| (&*e.name, &*e.id)).collect();
    custom.sort_unstable();
    let has_zulip = custom.iter().any(|(name, _)| *name == "zulip");
    let mut custom: Vec<_> = custom
        .into_iter()
        .filter_map(|(_, id)| row(ReactionType::RealmEmoji, id))
        .collect();
    if !has_zulip {
        custom.extend(row(ReactionType::ZulipExtraEmoji, "zulip"));
    }

    let unicode = [
        Smileys, People, Nature, Food, Activities, Travel, Objects, Symbols, Flags,
    ];
    std::iter::once((Frequent, frequent(live, MOST_USED)))
        .chain(unicode.into_iter().zip(catalog))
        .chain([(Custom, custom)])
        .filter(|(_, emoji)| !emoji.is_empty())
        .map(|(category, emoji)| EmojiSection { category, emoji })
        .collect()
}

fn frequent(live: &LiveData, limit: usize) -> Vec<Completion> {
    let Some(store) = &live.store else {
        return vec![];
    };
    let used = live.emoji_use.0.iter();
    used.filter_map(|(kind, code, _)| row(live, store, *kind, code))
        .take(limit)
        .collect()
}

/// `None` if nobody can use it, or not any more.
fn row(live: &LiveData, store: &Store, kind: ReactionType, code: &str) -> Option<Completion> {
    let custom = &store.realm.emoji;
    let is_taken = |name: &str| custom.values().any(|e| !e.deactivated && e.name == name);
    let (name, emoji, url) = match kind {
        ReactionType::UnicodeEmoji => {
            let names = live.emoji.code_to_names.get(code)?;
            let name = names.iter().find(|name| !is_taken(name))?;
            (&**name, Some(emoji_from_code(code)?), None)
        }
        ReactionType::RealmEmoji => {
            let emoji = custom.get(code).filter(|e| !e.deactivated)?;
            (&*emoji.name, None, Some(&*emoji.source_url))
        }
        ReactionType::ZulipExtraEmoji if !is_taken(code) => (code, None, Some(ZULIP)),
        _ => return None,
    };
    Some(emoji_row(live.realm(), name, emoji, url))
}

/// Rules: `check_valid_emoji_name` and `upload_emoji` in zulip/zulip.
fn new_name(store: &Store, names: &EmojiNames, name: &str) -> Result<String> {
    let name = name.trim().to_lowercase().replace(' ', "_");
    let is_plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_".contains(c);
    if !name.chars().all(is_plain) || !name.ends_with(|c: char| c.is_ascii_alphanumeric()) {
        return Err(Error::BadEmojiName);
    }
    let mut custom = store.realm.emoji.values();
    if custom.any(|e| !e.deactivated && e.name == name) {
        return Err(Error::EmojiNameTaken);
    }
    let mut built_in = names.code_to_names.values().flatten();
    if built_in.any(|n| *n == name) && !store.is_admin() {
        return Err(Error::BuiltInEmoji);
    }
    Ok(name)
}

#[cfg(test)]
mod tests;
