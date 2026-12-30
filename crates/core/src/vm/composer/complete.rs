// What counts as a query, the order of emoji and the syntax of links follow zulip-flutter,
// `lib/model/autocomplete.dart`, `lib/model/emoji.dart` and `lib/model/compose.dart`.
// Copyright Kandra Labs, Inc., and contributors.
// Licensed under the Apache License, Version 2.0; see NOTICE.
// Changed: rewritten in Rust, without regular expressions; people come before wildcards, which
// have Slack's names; commands; emoji only from two characters on.

use std::{cmp::Reverse, collections::HashMap};

use url::Url;

use super::super::{TimelineTarget, absolute, fold, person};
use crate::{
    content::emoji_from_code,
    store::{Conversation, EmojiNames, Store},
};

const LIMIT: usize = 20;
/// No name is longer.
const LONGEST: usize = 100;
/// The server lets everyone notify a channel with up to so many people.
const FEW: usize = 15;
/// Names that the server gives to everyone in a place.
const WILDCARDS: [&str; 5] = ["all", "everyone", "channel", "stream", "topic"];
/// The picture of `:zulip:`, the only emoji of its kind.
pub(crate) const ZULIP: &str = "/static/generated/emoji/images/emoji/unicode/zulip.png";
/// Codes, as the web app has them.
pub(crate) const POPULAR: [&str; 6] = ["1f44d", "1f389", "1f642", "2764", "1f6e0", "1f419"];
const COMMANDS: [&str; 3] = ["me", "poll", "todo"];

/// What could go in place of the text from `start` to `end`, in bytes. Never empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completions {
    pub start: usize,
    pub end: usize,
    /// The best first.
    pub rows: Vec<Completion>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Completion {
    pub kind: CompletionKind,
    /// Put this in place of the query, with the cursor after it.
    pub insert: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum CompletionKind {
    Person {
        user_id: u64,
        name: String,
        avatar_url: String,
        is_bot: bool,
    },
    Group {
        name: String,
        description: String,
    },
    /// `@channel`: everyone who can read this.
    Channelwide,
    /// `@here`: everyone who took part in this topic.
    Topicwide,
    Channel {
        id: u64,
        name: String,
        is_private: bool,
        is_joined: bool,
    },
    Emoji {
        name: String,
        /// The character, unless it is an image.
        emoji: Option<String>,
        image_url: Option<String>,
    },
    /// Without the slash.
    Command {
        name: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Query<'a> {
    Mention { name: &'a str, silent: bool },
    Channel(&'a str),
    Emoji(&'a str),
    Command(&'a str),
}

/// What the text before the cursor asks for, and where that starts.
fn query(before: &str) -> Option<(usize, Query<'_>)> {
    for (at, sign) in before.char_indices().rev().take(LONGEST) {
        if !matches!(sign, '@' | '#' | ':' | '/') {
            continue;
        }
        let last = before[..at].chars().next_back();
        let rest = &before[at + 1..];
        // else it may be an address or a time
        if last.is_some_and(char::is_alphanumeric) {
            continue;
        }
        let is_name = |name: &str| !name.starts_with(char::is_whitespace);
        let query = match sign {
            '@' => {
                let silent = rest.starts_with('_');
                let name = &rest[usize::from(silent)..];
                // names cannot have these
                let is_other = |c: char| "*`\\>\"".contains(c) || c.is_control();
                (is_name(name) && !name.contains(is_other))
                    .then_some(Query::Mention { name, silent })
            }
            '#' => {
                // going back into a finished one is a query again
                let name = rest.strip_prefix("**").unwrap_or(rest);
                let fits =
                    is_name(name) && !name.contains("**") && !name.contains(char::is_control);
                (fits && !matches!(last, Some('#' | '@'))).then_some(Query::Channel(name))
            }
            ':' => {
                let is_part = |c: char| c.is_alphanumeric() || c == '_';
                let fits = rest == "+1"
                    || rest.starts_with(is_part)
                        && rest.chars().all(|c| is_part(c) || c == '-' || c == ' ');
                // one letter is more likely a smiley
                (fits && last != Some(':') && rest.chars().nth(1).is_some())
                    .then_some(Query::Emoji(rest))
            }
            _ => {
                (at == 0 && rest.chars().all(char::is_alphanumeric)).then_some(Query::Command(rest))
            }
        };
        if let Some(query) = query {
            return Some((at, query));
        }
    }
    None
}

/// 0 is best. Both have to be folded. `None` if it does not match.
pub(crate) fn quality(name: &str, query: &str) -> Option<u8> {
    if name == query.trim_end() {
        return Some(0);
    }
    if name.starts_with(query) {
        return Some(1);
    }
    let is_gap = |c: char| !c.is_alphanumeric();
    let mut words = name.split(is_gap);
    let mut wanted = query.split(is_gap).filter(|word| !word.is_empty());
    let first = wanted.next()?;
    let mut all = [first].into_iter().chain(wanted);
    all.all(|part| words.any(|word| word.starts_with(part)))
        .then_some(2)
}

/// Where the question comes from.
pub(super) struct Context<'a> {
    pub store: &'a Store,
    pub realm: &'a Url,
    pub emoji: &'a EmojiNames,
    pub target: &'a TimelineTarget,
    /// Who wrote here, with their last message.
    pub senders: HashMap<u64, u64>,
}

impl Context<'_> {
    /// A cursor inside a character counts as before it.
    pub fn complete(&self, text: &str, cursor: usize) -> Option<Completions> {
        let end = text.floor_char_boundary(cursor);
        let (start, query) = query(&text[..end])?;
        let mut rows = match query {
            Query::Mention { name, silent } => self.mentions(&fold(name), silent),
            Query::Channel(name) => self.channels(&fold(name)),
            Query::Emoji(name) => find_emoji(self.store, self.realm, self.emoji, name, LIMIT),
            Query::Command(name) => commands(name),
        };
        // but not before a comma or a bracket
        let next = text[end..].chars().next();
        if next.is_none_or(char::is_alphanumeric) {
            rows.iter_mut().for_each(|row| row.insert.push(' '));
        }
        (!rows.is_empty()).then_some(Completions { start, end, rows })
    }

    fn mentions(&self, query: &str, silent: bool) -> Vec<Completion> {
        enum Who {
            Person(u64),
            Group(String, String),
            All(CompletionKind, &'static str),
        }
        let store = self.store;
        let place = self.target.place(store.user_id);
        let channel = self.channel();
        let channel = channel.and_then(|id| store.channels.subscribed.get(&id));
        // everything that `sort` needs, best first
        let mut found = vec![];
        for user in store.users.by_id.values() {
            let id = user.user_id;
            if !user.is_active || user.is_system_bot || store.users.muted.contains(&id) {
                continue;
            }
            let name = fold(&user.full_name);
            if let Some(quality) = quality(&name, query) {
                let member = channel.is_some_and(|c| c.subscribers.contains(&id));
                let dm = store.recent_dms.get(&[id][..]).copied();
                let near = (
                    Reverse(self.senders.get(&id).copied()),
                    !member,
                    Reverse(dm),
                    user.is_bot,
                );
                found.push(((quality, 0, near, name, id), Who::Person(id)));
            }
        }
        let far = (Reverse(None), true, Reverse(None), false);
        for group in store.groups.to_mention(store.user_id) {
            let name = fold(&group.name);
            if let Some(quality) = quality(&name, query) {
                let who = Who::Group(group.name.clone(), group.description.clone());
                found.push(((quality, 1, far, name, group.id), who));
            }
        }
        // nobody hears of a silent one
        let mut offer = |names: &[&str], kind, syntax| {
            let best = names.iter().filter_map(|name| quality(name, query)).min();
            if let Some(quality) = best.filter(|_| !silent) {
                let name = names[0].to_owned();
                found.push(((quality, 2, far, name, 0), Who::All(kind, syntax)));
            }
        };
        let (many, in_topic) = match &place {
            Conversation::Topic(id, topic) => {
                (store.can_mention_all(*id, FEW), !topic.name.is_empty())
            }
            Conversation::Dm(others) => (others.len() > 1, false),
            Conversation::NewThread(_) => {
                let channel = self.channel();
                (
                    channel.is_some_and(|id| store.can_mention_all(id, FEW)),
                    true,
                )
            }
        };
        if many {
            let names = ["channel", "everyone", "all"];
            offer(&names, CompletionKind::Channelwide, "@**all**");
        }
        if in_topic {
            let names = ["here", "topic", "thread"];
            offer(&names, CompletionKind::Topicwide, "@**topic**");
        }

        found.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
        let sign = if silent { "@_" } else { "@" };
        let found = found.into_iter().take(LIMIT);
        found
            .map(|(_, who)| match who {
                Who::Person(id) => self.person(id, sign),
                Who::Group(name, description) => Completion {
                    insert: format!("{sign}*{name}*"),
                    kind: CompletionKind::Group { name, description },
                },
                Who::All(kind, syntax) => Completion {
                    kind,
                    insert: syntax.to_owned(),
                },
            })
            .collect()
    }

    fn person(&self, id: u64, sign: &str) -> Completion {
        let users = &self.store.users.by_id;
        let (name, avatar_url) = person(self.store, self.realm, id, "", None);
        // the server does not look at case either
        let lower = name.to_lowercase();
        let same = |name: &str| name.to_lowercase() == lower;
        let is_shared = WILDCARDS.contains(&&*lower)
            || users
                .values()
                .any(|u| u.user_id != id && same(&u.full_name));
        let insert = if is_shared {
            format!("{sign}**{name}|{id}**")
        } else {
            format!("{sign}**{name}**")
        };
        Completion {
            insert,
            kind: CompletionKind::Person {
                user_id: id,
                name,
                avatar_url,
                is_bot: users.get(&id).is_some_and(|user| user.is_bot),
            },
        }
    }

    fn channel(&self) -> Option<u64> {
        match self.target {
            TimelineTarget::Topic { channel_id, .. }
            | TimelineTarget::NewThread { channel_id, .. } => Some(*channel_id),
            TimelineTarget::Dm { .. } => None,
        }
    }

    fn channels(&self, query: &str) -> Vec<Completion> {
        let store = self.store;
        let here = self.channel();
        let mut found = vec![];
        for channel in store.channels.by_id.values().filter(|c| !c.is_archived) {
            let name = fold(&channel.name);
            if let Some(quality) = quality(&name, query) {
                let id = channel.stream_id;
                let near = (
                    Some(id) != here,
                    !store.channels.subscribed.contains_key(&id),
                    !channel.is_recently_active,
                    Reverse(channel.stream_weekly_traffic),
                );
                found.push(((quality, near, name, id), channel));
            }
        }
        found.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
        let found = found.into_iter().take(LIMIT);
        found
            .map(|(_, channel)| Completion {
                insert: channel_link(channel.stream_id, &channel.name),
                kind: CompletionKind::Channel {
                    id: channel.stream_id,
                    name: channel.name.clone(),
                    is_private: channel.invite_only,
                    is_joined: store.channels.subscribed.contains_key(&channel.stream_id),
                },
            })
            .collect()
    }
}

pub(crate) fn find_emoji(
    store: &Store,
    realm: &Url,
    emoji: &EmojiNames,
    query: &str,
    limit: usize,
) -> Vec<Completion> {
    let adjust = |name: &str| fold(name).replace([' ', '-'], "_");
    let query = adjust(query);
    let inner = format!("_{query}");
    // popular ones, custom ones and others, by how the name matches
    let rank = |name: &str, kind: usize| {
        let name = adjust(name);
        if name == query {
            Some(0)
        } else if name.starts_with(&query) {
            Some([1, 3, 5][kind])
        } else if name.contains(&inner) {
            Some([2, 4, 6][kind])
        } else if !query.contains('_') && name.contains(&query) {
            Some([8, 7, 8][kind])
        } else {
            None
        }
    };
    let custom = store.realm.emoji.values().filter(|e| !e.deactivated);
    let custom: HashMap<_, _> = custom.map(|e| (&*e.name, &*e.source_url)).collect();
    let mut found = vec![];
    for (name, url) in &custom {
        if let Some(rank) = rank(name, 1) {
            found.push(((rank, POPULAR.len(), name.len(), *name), None, Some(*url)));
        }
    }
    if !custom.contains_key("zulip")
        && let Some(rank) = rank("zulip", 1)
    {
        found.push(((rank, POPULAR.len(), 5, "zulip"), None, Some(ZULIP)));
    }
    for (code, names) in &emoji.code_to_names {
        // a custom one takes the name over
        let names = names.iter().filter(|name| !custom.contains_key(&***name));
        let popular = POPULAR.iter().position(|popular| popular == code);
        let kind = if popular.is_some() { 0 } else { 2 };
        let popular = popular.unwrap_or(POPULAR.len());
        let ranks = names.clone();
        let best = ranks
            .filter_map(|name| Some((rank(name, kind)?, name.len())))
            .min();
        let main = names.clone().next();
        if let (Some((rank, len)), Some(main), Some(emoji)) = (best, main, emoji_from_code(code)) {
            found.push(((rank, popular, len, main.as_str()), Some(emoji), None));
        }
    }
    found.sort_unstable_by_key(|(key, ..)| *key);
    let found = found.into_iter().take(limit);
    found
        .map(|((.., name), emoji, url)| emoji_row(realm, name, emoji, url))
        .collect()
}

/// `url` may be relative to the realm.
pub(crate) fn emoji_row(
    realm: &Url,
    name: &str,
    emoji: Option<String>,
    url: Option<&str>,
) -> Completion {
    Completion {
        insert: format!(":{name}:"),
        kind: CompletionKind::Emoji {
            name: name.to_owned(),
            emoji,
            image_url: url.map(|url| absolute(realm, url)),
        },
    }
}

fn commands(query: &str) -> Vec<Completion> {
    let found = COMMANDS.iter().filter(|name| name.starts_with(query));
    found
        .map(|name| Completion {
            insert: format!("/{name}"),
            kind: CompletionKind::Command {
                name: (*name).to_owned(),
            },
        })
        .collect()
}

/// A plain link if the name would break the short syntax.
pub(super) fn channel_link(id: u64, name: &str) -> String {
    if !name.contains(['`', '>', '*', '&', '[', ']']) && !name.contains("$$") {
        return format!("#**{name}**");
    }
    let mut text = name.replace('&', "&amp;");
    for (from, to) in [
        ("`", "&#96;"),
        (">", "&gt;"),
        ("*", "&#42;"),
        ("[", "&#91;"),
        ("]", "&#93;"),
        ("$$", "&#36;&#36;"),
    ] {
        text = text.replace(from, to);
    }
    format!("[#{text}](#narrow/channel/{id})")
}

#[cfg(test)]
mod tests;
