use std::cmp::Reverse;

use nucleo_matcher::{
    Config, Matcher, Utf32Str,
    pattern::{AtomKind, CaseMatching, Normalization, Pattern},
};
use url::Url;

use super::{
    ChannelRow, DmRow, TimelineTarget, fold,
    sidebar::{channel_row, dm_name, dm_row},
};
use crate::{
    Core, Result,
    store::{Conversation, Store},
};

const LIMIT: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SwitcherRow {
    Channel(ChannelRow),
    /// Any person, or a group we have talked with.
    Dm(DmRow),
    Topic {
        channel_id: u64,
        channel_name: String,
        topic: String,
    },
}

impl SwitcherRow {
    pub fn target(&self) -> TimelineTarget {
        match self {
            Self::Channel(row) => TimelineTarget::Topic {
                channel_id: row.id,
                topic: String::new(),
            },
            Self::Dm(row) => TimelineTarget::Dm {
                user_ids: row.user_ids.clone(),
            },
            Self::Topic {
                channel_id, topic, ..
            } => TimelineTarget::Topic {
                channel_id: *channel_id,
                topic: topic.clone(),
            },
        }
    }
}

impl Core {
    /// The best matches first; without a query, the latest places. `#` at the start finds only
    /// channels, `@` only people.
    pub fn find_places(&self, account_id: i64, query: &str) -> Result<Vec<SwitcherRow>> {
        self.read_live(account_id, |live| {
            let store = live.store.as_ref();
            store.map_or_else(Vec::new, |store| find(store, live.realm(), query))
        })
    }
}

enum Place<'a> {
    Channel(u64),
    Dm(Vec<u64>),
    Topic(u64, &'a str),
}

struct Candidate<'a> {
    place: Place<'a>,
    text: String,
    /// Comes after others that match as well.
    is_unlikely: bool,
    /// The last message as far as we know, else 0.
    last_message: u64,
}

// ponytail: finds only topics that are unread or followed, as the server lists topics per
// channel; add those that the channel view (P5) loads
fn candidates(store: &Store) -> Vec<Candidate<'_>> {
    let mut out = vec![];
    let last_unread = |channel| {
        let ids = store.unreads.places().filter_map(move |place| match place {
            (Conversation::Topic(id, _), last) if *id == channel => Some(last),
            _ => None,
        });
        ids.max().unwrap_or(0)
    };
    for channel in store.channels.by_id.values().filter(|c| !c.is_archived) {
        let id = channel.stream_id;
        out.push(Candidate {
            place: Place::Channel(id),
            text: channel.name.clone(),
            is_unlikely: !store.channels.subscribed.contains_key(&id),
            last_message: last_unread(id),
        });
    }

    let last_dm = |ids: &[u64]| store.recent_dms.get(ids).copied().unwrap_or(0);
    for user in store.users.by_id.values() {
        let ids = match user.user_id {
            id if id == store.user_id => vec![],
            id => vec![id],
        };
        if user.is_active && !user.is_system_bot && !store.is_dm_muted(&ids) {
            out.push(Candidate {
                text: user.full_name.clone(),
                is_unlikely: user.is_bot,
                last_message: last_dm(&ids),
                place: Place::Dm(ids),
            });
        }
    }
    for (ids, last_message) in &store.recent_dms {
        if ids.len() > 1 && !store.is_dm_muted(ids) {
            out.push(Candidate {
                place: Place::Dm(ids.clone()),
                text: dm_name(store, ids),
                is_unlikely: false,
                last_message: *last_message,
            });
        }
    }

    let mut topics = std::collections::HashMap::new();
    for (channel, topic) in store.channels.topic_policies.keys() {
        topics.insert((*channel, topic), 0);
    }
    for (place, last) in store.unreads.places() {
        if let Conversation::Topic(channel, topic) = place {
            topics.insert((*channel, topic), last);
        }
    }
    for ((channel, topic), last_message) in topics {
        let known = store.channels.by_id.get(&channel);
        let muted = store.channels.is_topic_muted(channel, topic);
        if let Some(known) = known.filter(|c| !c.is_archived && !muted && !topic.name.is_empty()) {
            out.push(Candidate {
                place: Place::Topic(channel, &topic.name),
                // so that adding the channel narrows it down
                text: format!("{} {}", topic.name, known.name),
                is_unlikely: false,
                last_message,
            });
        }
    }
    out
}

fn find(store: &Store, realm: &Url, query: &str) -> Vec<SwitcherRow> {
    let query = query.trim();
    let (kind, words) = match query.split_at_checked(1) {
        Some((kind @ ("#" | "@"), words)) => (kind, words.trim()),
        _ => ("", query),
    };
    let mut found = candidates(store);
    found.retain(|candidate| match kind {
        "#" => matches!(candidate.place, Place::Channel(_)),
        "@" => matches!(candidate.place, Place::Dm(_)),
        _ => true,
    });
    // without anything to go by, only places where something happened
    if query.is_empty() {
        found.retain(|candidate| candidate.last_message > 0);
    }

    let mut config = Config::DEFAULT;
    config.prefer_prefix = true;
    let mut matcher = Matcher::new(config);
    let words = fold(words);
    let pattern = Pattern::new(
        &words,
        CaseMatching::Respect,
        Normalization::Never,
        AtomKind::Fuzzy,
    );
    let mut buffer = vec![];
    let mut found: Vec<_> = found
        .into_iter()
        .filter_map(|candidate| {
            let text = fold(&candidate.text);
            let score = pattern.score(Utf32Str::new(&text, &mut buffer), &mut matcher)?;
            let rank = (
                Reverse(text == words),
                Reverse(text.starts_with(&words)),
                Reverse(score),
                candidate.is_unlikely,
                Reverse(candidate.last_message),
                text.chars().count(),
                text,
            );
            Some((rank, candidate.place))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found.truncate(LIMIT);

    let counts = store.counts();
    let row = |place| match place {
        Place::Channel(id) => {
            let channel = &store.channels.by_id[&id];
            SwitcherRow::Channel(channel_row(store, &counts, channel))
        }
        Place::Dm(ids) => SwitcherRow::Dm(dm_row(store, &counts, realm, &ids)),
        Place::Topic(channel_id, topic) => SwitcherRow::Topic {
            channel_id,
            channel_name: store.channels.by_id[&channel_id].name.clone(),
            topic: topic.to_owned(),
        },
    };
    found.into_iter().map(|(_, place)| row(place)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::snapshot;

    /// Channels with `#`, topics with `>`. `names` are new names by user id.
    fn found(query: &str, names: &[(u64, &str)]) -> Vec<String> {
        let mut snapshot = snapshot();
        for user in &mut snapshot.realm_users {
            let new = names.iter().find(|(id, _)| *id == user.user_id);
            if let Some((_, name)) = new {
                user.full_name = (*name).into();
            }
        }
        // not in this one
        snapshot
            .subscriptions
            .retain(|s| s.channel.name != "sandbox");
        let store = Store::new(snapshot);
        let realm = "https://zulip.example/".parse().unwrap();
        let rows = find(&store, &realm, query).into_iter();
        rows.map(|row| match row {
            SwitcherRow::Channel(c) => format!("#{}", c.name),
            SwitcherRow::Dm(d) => d.name,
            SwitcherRow::Topic {
                channel_name,
                topic,
                ..
            } => format!("{channel_name} > {topic}"),
        })
        .collect()
    }

    #[test]
    fn best_matches_first() {
        // a start beats the middle, and letters may be left out
        assert_eq!(found("gen", &[])[0], "#general");
        assert_eq!(found("prtm", &[])[0], "#private-team");
        assert_eq!(found("BOB", &[]), ["Bob", "Bob, Carol"]);
        // the whole name beats a newer conversation
        assert_eq!(found("carol", &[(9, "Caroline")])[0], "Carol");
        // the newer conversation
        let names = [(9, "Sam B"), (10, "Sam A"), (11, "Sam C")];
        assert_eq!(found("@sam", &names)[..2], ["Sam B", "Sam A, Sam B"]);
        assert_eq!(found("nobody at all", &[]), [""; 0]);
    }

    #[test]
    fn channels_we_are_in_come_first() {
        let names = [(9, "Sandb")];
        assert_eq!(found("#sandbox", &names), ["#sandbox"]);
        let found = found("sand", &names);
        let place = |name: &str| found.iter().position(|f| f == name).unwrap();
        assert!(place("Sandb") < place("#sandbox"), "{found:?}");
    }

    #[test]
    fn accents_do_not_matter() {
        assert_eq!(found("@nguyen", &[(9, "Nguyễn Anh")])[0], "Nguyễn Anh");
        assert_eq!(found("@Đỗ", &[(9, "Do Anh")])[0], "Do Anh");
    }

    #[test]
    fn topics_by_their_name_and_channel() {
        let first = "general > backup budget 30";
        assert_eq!(found("backup budget", &[])[0], first);
        assert_eq!(found("gener 30", &[])[0], first);
        assert!(found("#backup", &[]).is_empty());
    }

    #[test]
    fn latest_places_without_a_query() {
        let found = found("", &[]);
        assert_eq!(found[..3], ["Alice", "Bob", "Bob, Carol"]);
        // nothing unread there
        assert!(!found.contains(&"#Zulip".into()), "{found:?}");
        // the server's own bots are nobody to talk with
        assert!(!found.contains(&"Welcome Bot".into()), "{found:?}");
    }
}
