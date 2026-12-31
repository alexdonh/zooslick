use std::collections::{HashMap, HashSet};

use url::Url;
use zooslick_api::{Channel, DemoteInactiveStreams};

use super::{
    Availability, ListDiff, StatusEmoji, TimelineTarget, diff::Listener, fold,
    people::status_emoji, person, threads::followed_with_unread,
};
use crate::{
    Core, Result,
    store::{Count, Counts, Store},
};

/// Minimum number of subscribed channels before Zulip's automatic inactive-channel hiding kicks in.
const AUTO_DEMOTE_THRESHOLD: usize = 20;

/// Client-side filter for the sidebar list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SidebarFilter {
    /// Substring matched without case or accents against channel and DM names.
    pub query: String,
    /// Show only channels and DMs that have unread messages or mentions.
    pub unread_only: bool,
    /// Expand the hidden inactive channels section.
    pub show_inactive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SidebarRow {
    /// All unmuted unread conversations (Zulip's inbox).
    Unreads {
        /// Total unmuted unread messages.
        unread: u32,
    },
    /// Combined "All messages" feed and recent conversations.
    Feed,
    /// The list of followed threads.
    Threads {
        /// Threads, not messages.
        unread: u32,
    },
    /// Mentions, and reactions to our messages.
    Activity {
        /// Mentions in messages that we did not read.
        unread: u32,
    },
    /// Saved messages and reminders.
    Later,
    /// Drafts, scheduled and sent messages.
    Outgoing {
        drafts: u32,
        /// The server could not send a scheduled message.
        has_failed: bool,
    },
    /// The rows up to the next section belong to it. Empty sections are left out.
    Section {
        section: Section,
        /// Then only its rows with unread messages are here.
        is_collapsed: bool,
    },
    /// Collapsible disclosure row holding channels with no recent activity.
    Inactive {
        count: u32,
        is_expanded: bool,
    },
    Channel(ChannelRow),
    Dm(DmRow),
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Section {
    /// Pinned channels.
    Starred,
    Folder {
        id: u64,
        name: String,
    },
    /// All others.
    Channels,
    Dms,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ChannelRow {
    pub id: u64,
    pub name: String,
    /// Personal subscription color as hex (e.g. `#76ce90`), empty when not joined.
    pub color: String,
    pub is_private: bool,
    /// We are in it.
    pub is_joined: bool,
    pub is_pinned: bool,
    pub is_muted: bool,
    /// No messages in Zulip's recent-activity window.
    pub is_inactive: bool,
    /// After leaving, only someone else can bring us back.
    pub leaves_for_good: bool,
    /// Not counting what is muted.
    pub unread: u32,
    pub mentions: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct DmRow {
    /// Everyone but us; empty for messages to self.
    pub user_ids: Vec<u64>,
    /// The name, or all names.
    pub name: String,
    /// Only for one person.
    pub avatar_url: Option<String>,
    pub is_bot: bool,
    /// Only for one person.
    pub availability: Option<Availability>,
    pub status_emoji: Option<StatusEmoji>,
    pub unread: u32,
    pub mentions: u32,
}

impl Core {
    /// Reports the rows as soon as they are known, then every change. Ends when the account is
    /// disconnected or connected again.
    pub fn sidebar(
        &self,
        account_id: i64,
    ) -> Result<async_channel::Receiver<Vec<ListDiff<SidebarRow>>>> {
        self.with_live(account_id, |live| {
            let (listener, updates) = Listener::new();
            live.sidebars.push(listener);
            Ok(updates)
        })
    }

    /// Only the direct messages of the sidebar, whatever its filter hides or is collapsed.
    pub fn direct_messages(
        &self,
        account_id: i64,
    ) -> Result<async_channel::Receiver<Vec<ListDiff<SidebarRow>>>> {
        self.with_live(account_id, |live| {
            let (listener, updates) = Listener::new();
            live.dm_lists.push(listener);
            Ok(updates)
        })
    }
}

const COLLAPSED: &str = "collapsed";

impl Core {
    pub(crate) fn collapsed_sections(&self, account_id: i64) -> Result<HashSet<String>> {
        let saved = self.account_setting(account_id, COLLAPSED)?;
        let saved = saved.and_then(|json| serde_json::from_str(&json).ok());
        Ok(saved.unwrap_or_default())
    }

    /// Updates the sidebar filter for this account and immediately refreshes sidebar listeners.
    pub fn set_sidebar_filter(&self, account_id: i64, filter: SidebarFilter) -> Result<()> {
        self.with_live(account_id, |live| {
            live.sidebar_filter = filter;
            Ok(())
        })
    }

    /// Remembered on this device.
    pub fn collapse_section(
        &self,
        account_id: i64,
        section: &Section,
        is_collapsed: bool,
    ) -> Result<()> {
        let collapsed = self.with_live(account_id, |live| {
            if is_collapsed {
                live.collapsed.insert(section.key());
            } else {
                live.collapsed.remove(&section.key());
            }
            Ok(serde_json::json!(live.collapsed).to_string())
        })?;
        self.set_account_setting(account_id, COLLAPSED, &collapsed)
    }
}

/// Tells rows apart, whatever they show.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SidebarKey {
    Unreads,
    Feed,
    Threads,
    Activity,
    Later,
    Outgoing,
    Section(String),
    Inactive,
    Channel(u64),
    Dm(Vec<u64>),
}

impl Section {
    fn key(&self) -> String {
        match self {
            Self::Starred => "starred".into(),
            Self::Channels => "channels".into(),
            Self::Dms => "dms".into(),
            Self::Folder { id, .. } => format!("folder/{id}"),
        }
    }
}

impl SidebarRow {
    pub fn key(&self) -> SidebarKey {
        match self {
            Self::Unreads { .. } => SidebarKey::Unreads,
            Self::Feed => SidebarKey::Feed,
            Self::Threads { .. } => SidebarKey::Threads,
            Self::Activity { .. } => SidebarKey::Activity,
            Self::Later => SidebarKey::Later,
            Self::Outgoing { .. } => SidebarKey::Outgoing,
            Self::Section { section, .. } => SidebarKey::Section(section.key()),
            Self::Inactive { .. } => SidebarKey::Inactive,
            Self::Channel(row) => SidebarKey::Channel(row.id),
            Self::Dm(row) => SidebarKey::Dm(row.user_ids.clone()),
        }
    }
}

impl SidebarRow {
    /// What a click opens, if that is a conversation.
    pub fn target(&self) -> Option<TimelineTarget> {
        match self {
            Self::Unreads { .. }
            | Self::Feed
            | Self::Threads { .. }
            | Self::Activity { .. }
            | Self::Later
            | Self::Outgoing { .. }
            | Self::Section { .. }
            | Self::Inactive { .. } => None,
            Self::Channel(row) => Some(TimelineTarget::Topic {
                channel_id: row.id,
                topic: String::new(),
            }),
            Self::Dm(row) => Some(TimelineTarget::Dm {
                user_ids: row.user_ids.clone(),
            }),
        }
    }

    fn is_unread(&self) -> bool {
        match self {
            Self::Channel(row) => row.unread > 0 || row.mentions > 0,
            Self::Dm(row) => row.unread > 0,
            _ => false,
        }
    }
}

/// The conversation below or above the open one. Among the unread ones it goes on at the other
/// end of the list.
pub fn next_place(
    rows: &[SidebarRow],
    open: Option<&SidebarKey>,
    down: bool,
    only_unread: bool,
) -> Option<TimelineTarget> {
    let at = open.and_then(|open| rows.iter().position(|row| row.key() == *open));
    let (above, below) = match at {
        Some(at) => (&rows[..at], &rows[at + 1..]),
        None if down => (&rows[..0], rows),
        None => (rows, &rows[..0]),
    };
    let find = |row: &SidebarRow| row.target().filter(|_| !only_unread || row.is_unread());
    let first = |rows: &[SidebarRow]| rows.iter().find_map(find);
    let last = |rows: &[SidebarRow]| rows.iter().rev().find_map(find);
    let (next, other_end) = match down {
        true => (first(below), first(above)),
        false => (last(above), last(below)),
    };
    next.or(other_end.filter(|_| only_unread))
}

// ponytail: made anew after every event; look at what changed first if that shows in a profile
pub(crate) fn rows(
    store: &Store,
    counts: &Counts,
    realm: &Url,
    collapsed: &HashSet<String>,
    filter: &SidebarFilter,
    drafts: u32,
) -> Vec<SidebarRow> {
    let query = fold(filter.query.trim());
    let channel_query = fold(filter.query.trim().trim_start_matches('#'));
    let has_query = !query.is_empty();
    let only_unread = filter.unread_only;

    let active_subs = store
        .channels
        .subscribed
        .keys()
        .filter(|id| store.channels.by_id.get(id).is_some_and(|c| !c.is_archived))
        .count();
    let demote_inactive = !has_query
        && !only_unread
        && match store.settings.demote_inactive_streams {
            DemoteInactiveStreams::Always => true,
            DemoteInactiveStreams::Never => false,
            DemoteInactiveStreams::Automatic | DemoteInactiveStreams::Unknown => {
                active_subs >= AUTO_DEMOTE_THRESHOLD
            }
        };

    let mut folders: Vec<_> = store.channels.folders.values().collect();
    folders.retain(|folder| !folder.is_archived);
    folders.sort_by_key(|folder| (folder.order, folder.id));
    let (mut starred, mut others, mut inactive) = (vec![], vec![], vec![]);
    let mut in_folder: HashMap<u64, Vec<ChannelRow>> = HashMap::new();
    for (id, subscribed) in &store.channels.subscribed {
        let Some(channel) = store.channels.by_id.get(id).filter(|c| !c.is_archived) else {
            continue;
        };
        let row = channel_row(store, counts, channel);
        let has_unread = row.unread > 0 || row.mentions > 0;
        if only_unread && !has_unread {
            continue;
        }
        if has_query && !fold(&row.name).contains(&channel_query) {
            continue;
        }
        if demote_inactive && row.is_inactive && !subscribed.settings.pin_to_top && !has_unread {
            inactive.push(row);
            continue;
        }
        let folder = channel.folder_id;
        let section = if subscribed.settings.pin_to_top {
            &mut starred
        } else if let Some(folder) = folders.iter().find(|f| Some(f.id) == folder) {
            in_folder.entry(folder.id).or_default()
        } else {
            &mut others
        };
        section.push(row);
    }

    let mut out = if has_query {
        vec![]
    } else {
        vec![
            SidebarRow::Unreads {
                unread: counts.all.unread,
            },
            SidebarRow::Feed,
            SidebarRow::Threads {
                unread: followed_with_unread(store),
            },
            SidebarRow::Activity {
                unread: counts.all.mentions,
            },
            SidebarRow::Later,
            SidebarRow::Outgoing {
                drafts,
                has_failed: store.scheduled.values().any(|message| message.failed),
            },
        ]
    };
    let mut add = |section: Section, mut rows: Vec<ChannelRow>| {
        // When unfiltered, keep the main Channels section so its "+" button stays reachable.
        let keep_empty = section == Section::Channels && !has_query && !only_unread;
        if !rows.is_empty() || keep_empty {
            rows.sort_by_cached_key(|row| (row.is_muted, row.name.to_lowercase(), row.id));
            let is_collapsed = !has_query && collapsed.contains(&section.key());
            if is_collapsed {
                rows.retain(|row| row.unread > 0 || row.mentions > 0);
            }
            out.push(SidebarRow::Section {
                section,
                is_collapsed,
            });
            out.extend(rows.into_iter().map(SidebarRow::Channel));
        }
    };
    add(Section::Starred, starred);
    for folder in folders {
        let section = Section::Folder {
            id: folder.id,
            name: folder.name.clone(),
        };
        add(section, in_folder.remove(&folder.id).unwrap_or_default());
    }
    add(Section::Channels, others);

    if !inactive.is_empty() {
        inactive.sort_by_cached_key(|row| (row.is_muted, row.name.to_lowercase(), row.id));
        out.push(SidebarRow::Inactive {
            count: inactive.len() as u32,
            is_expanded: filter.show_inactive,
        });
        if filter.show_inactive {
            out.extend(inactive.into_iter().map(SidebarRow::Channel));
        }
    }

    let section = Section::Dms;
    let is_collapsed = !has_query && collapsed.contains(&section.key());
    let dms: Vec<_> = dm_rows(store, counts, realm)
        .filter(|row| !only_unread || row.unread > 0)
        .filter(|row| !has_query || fold(&row.name).contains(&query))
        .filter(|row| !is_collapsed || row.unread > 0)
        .collect();
    if !dms.is_empty() || (!has_query && !only_unread) {
        out.push(SidebarRow::Section {
            section,
            is_collapsed,
        });
        out.extend(dms.into_iter().map(SidebarRow::Dm));
    }
    out
}

/// The latest first.
pub(crate) fn dm_rows(store: &Store, counts: &Counts, realm: &Url) -> impl Iterator<Item = DmRow> {
    let mut dms: Vec<_> = store.recent_dms.iter().collect();
    dms.retain(|(user_ids, _)| !store.is_dm_muted(user_ids));
    dms.sort_by_key(|(_, last_message)| std::cmp::Reverse(**last_message));
    dms.into_iter()
        .map(|(user_ids, _)| dm_row(store, counts, realm, user_ids))
}

pub(crate) fn channel_row(store: &Store, counts: &Counts, channel: &Channel) -> ChannelRow {
    let id = channel.stream_id;
    let subscribed = store.channels.subscribed.get(&id);
    let Count { unread, mentions } = counts.channels.get(&id).copied().unwrap_or_default();
    ChannelRow {
        id,
        name: channel.name.clone(),
        color: subscribed
            .map(|s| s.settings.color.clone())
            .unwrap_or_default(),
        is_private: channel.invite_only,
        is_joined: subscribed.is_some(),
        is_pinned: subscribed.is_some_and(|s| s.settings.pin_to_top),
        is_muted: subscribed.is_some_and(|s| s.settings.is_muted),
        is_inactive: !channel.is_recently_active,
        leaves_for_good: !store.can_return(channel),
        unread,
        mentions,
    }
}

pub(crate) fn dm_row(store: &Store, counts: &Counts, realm: &Url, user_ids: &[u64]) -> DmRow {
    let Count { unread, mentions } = counts.dms.get(user_ids).copied().unwrap_or_default();
    let single = match user_ids {
        [] => Some(store.user_id),
        [id] => Some(*id),
        _ => None,
    };
    let user = single.and_then(|id| store.users.by_id.get(&id));
    DmRow {
        user_ids: user_ids.to_vec(),
        name: dm_name(store, user_ids),
        avatar_url: single.map(|id| person(store, realm, id, "", None).1),
        is_bot: user.is_some_and(|u| u.is_bot),
        availability: single.and_then(|id| store.availability(id)),
        status_emoji: single.and_then(|id| status_emoji(store, realm, id)),
        unread,
        mentions,
    }
}

pub(crate) fn dm_name(store: &Store, user_ids: &[u64]) -> String {
    let name = |id: &u64| {
        let user = store.users.by_id.get(id);
        user.map_or("Unknown user", |u| &u.full_name)
    };
    if user_ids.is_empty() {
        return name(&store.user_id).to_owned();
    }
    let mut names: Vec<_> = user_ids.iter().map(name).collect();
    names.sort_by_cached_key(|name| name.to_lowercase());
    names.join(", ")
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use zooslick_api::{Event, Snapshot};

    use super::*;
    use crate::{
        store::tests::snapshot,
        vm::diff::tests::{apply, random},
    };

    const BOB: u64 = 9;
    const CAROL: u64 = 10;

    fn event(mut json: Value) -> zooslick_api::EventData {
        json["id"] = 0.into();
        Event::from_json(json).unwrap().data
    }

    fn quiet() -> Snapshot {
        let mut s = snapshot();
        s.unread_msgs = Default::default();
        s.recent_private_conversations.clear();
        s
    }

    fn realm() -> Url {
        "https://zulip.example/".parse().unwrap()
    }

    fn shown(store: &Store) -> Vec<String> {
        shown_with(store, &HashSet::new())
    }

    fn shown_with(store: &Store, collapsed: &HashSet<String>) -> Vec<String> {
        shown_filtered(store, collapsed, &SidebarFilter::default())
    }

    fn shown_filtered(
        store: &Store,
        collapsed: &HashSet<String>,
        filter: &SidebarFilter,
    ) -> Vec<String> {
        let rows = rows(store, &store.counts(), &realm(), collapsed, filter, 0);
        let counts = |unread, mentions| match (unread, mentions) {
            (0, 0) => String::new(),
            _ => format!(" {unread}/{mentions}"),
        };
        let skip = if filter.query.trim().is_empty() { 6 } else { 0 };
        rows.into_iter()
            .skip(skip)
            .map(|row| match row {
                SidebarRow::Section { section, .. } => match section {
                    Section::Folder { name, .. } => format!("= {name}"),
                    section => format!("= {section:?}"),
                },
                SidebarRow::Inactive { count, is_expanded } => {
                    format!(
                        "= Inactive {count} {}",
                        if is_expanded { "open" } else { "closed" }
                    )
                }
                SidebarRow::Channel(c) => {
                    let muted = if c.is_muted { " muted" } else { "" };
                    format!("{}{muted}{}", c.name, counts(c.unread, c.mentions))
                }
                SidebarRow::Dm(d) => format!("{}{}", d.name, counts(d.unread, d.mentions)),
                _ => unreachable!(),
            })
            .collect()
    }

    fn set(channel: u64, property: &str, value: Value) -> Value {
        json!({"type": "subscription", "op": "update", "stream_id": channel,
            "property": property, "value": value})
    }

    fn change(channel: u64, property: &str, value: Value) -> Value {
        json!({"type": "stream", "op": "update", "stream_id": channel, "name": "",
            "property": property, "value": value})
    }

    fn folder(id: u64, name: &str, order: i64) -> Value {
        json!({"type": "channel_folder", "op": "add", "channel_folder": {"id": id, "name": name,
            "description": "", "rendered_description": "", "order": order,
            "is_archived": false}})
    }

    enum To<'a> {
        Topic(u64, &'a str),
        Dm(&'a [u64]),
    }

    /// From Bob to `others` and us, or to a topic.
    fn message(id: u64, to: To<'_>, flags: &[&str]) -> Value {
        let mut message = json!({"id": id, "type": "stream", "sender_id": BOB, "timestamp": 0,
            "sender_full_name": "Bob", "avatar_url": null, "content": "", "subject": "",
            "reactions": [], "submessages": [], "display_recipient": "x"});
        match to {
            To::Topic(channel, topic) => {
                message["stream_id"] = channel.into();
                message["subject"] = topic.into();
            }
            To::Dm(others) => {
                message["type"] = "private".into();
                let all = others.iter().chain([&8]);
                let all = all.map(|id| json!({"id": id, "full_name": "x"}));
                message["display_recipient"] = all.collect();
            }
        }
        json!({"type": "message", "flags": flags, "message": message})
    }

    #[test]
    fn order_of_sections_and_channels() {
        let mut store = Store::new(quiet());
        for json in [
            folder(1, "Work", 2),
            folder(2, "Play", 1),
            folder(3, "Empty", 0),
            folder(4, "Gone", 0),
            json!({"type": "channel_folder", "op": "update", "channel_folder_id": 4,
                "data": {"is_archived": true}}),
            change(3, "folder_id", json!(1)),
            change(2, "folder_id", json!(1)),
            change(4, "folder_id", json!(2)),
            change(5, "folder_id", json!(4)),
            change(6, "folder_id", json!(1)),
            set(6, "pin_to_top", json!(true)),
            set(3, "is_muted", json!(true)),
            set(8, "is_muted", json!(true)),
            change(9, "is_archived", json!(true)),
        ] {
            store.apply(event(json)).unwrap();
        }
        let expected = [
            "= Starred",
            "chat-only",
            "= Play",
            "inherit-policy",
            "= Work",
            "sandbox",
            "general muted",
            "= Channels",
            "private-team",
            "topics-required",
            // compared without case
            "Zulip",
            "no-moving muted",
            // to start one
            "= Dms",
        ];
        assert_eq!(shown(&store), expected);
    }

    #[test]
    fn newest_conversations_first_with_their_counts() {
        let mut store = Store::new(quiet());
        for json in [
            message(1, To::Dm(&[BOB]), &[]),
            message(2, To::Dm(&[BOB, CAROL]), &["mentioned"]),
            message(3, To::Dm(&[]), &["read"]),
            message(4, To::Dm(&[CAROL]), &[]),
            message(5, To::Dm(&[BOB]), &[]),
            message(6, To::Topic(3, "a"), &["mentioned"]),
            message(7, To::Topic(3, "b"), &[]),
            message(8, To::Topic(2, "a"), &["mentioned"]),
            set(2, "is_muted", json!(true)),
            json!({"type": "muted_users", "muted_users": [{"id": CAROL, "timestamp": 0}]}),
        ] {
            store.apply(event(json)).unwrap();
        }
        let shown = shown(&store);
        assert!(shown.contains(&"general 2/1".into()), "{shown:?}");
        // a mention counts even there
        assert!(shown.contains(&"sandbox muted 0/1".into()), "{shown:?}");
        let dms = shown.iter().skip_while(|row| *row != "= Dms");
        let dms: Vec<_> = dms.collect();
        // not Carol, whom we muted
        assert_eq!(dms, ["= Dms", "Bob 2/0", "Alice", "Bob, Carol 1/1"]);
        // for the icon of the app: 3 direct messages and 2 mentions in channels
        let counts = store.counts();
        assert_eq!((counts.badge, counts.all.unread), (5, 5));
    }

    #[test]
    fn a_collapsed_section_shows_only_what_is_unread() {
        let mut store = Store::new(quiet());
        for json in [
            message(1, To::Dm(&[BOB]), &[]),
            message(2, To::Dm(&[CAROL]), &["read"]),
            message(3, To::Topic(3, "a"), &[]),
        ] {
            store.apply(event(json)).unwrap();
        }
        let collapsed = [Section::Dms.key(), Section::Channels.key()];
        let shown = shown_with(&store, &collapsed.into());
        assert_eq!(shown, ["= Channels", "general 1/0", "= Dms", "Bob 1/0"]);
    }

    #[test]
    fn next_place_skips_what_is_no_conversation() {
        let section = |section| SidebarRow::Section {
            section,
            is_collapsed: false,
        };
        let channel = |id, unread, mentions| {
            SidebarRow::Channel(ChannelRow {
                id,
                name: String::new(),
                color: String::new(),
                is_private: false,
                is_joined: true,
                is_pinned: false,
                is_muted: false,
                is_inactive: false,
                leaves_for_good: false,
                unread,
                mentions,
            })
        };
        let dm = SidebarRow::Dm(DmRow {
            user_ids: vec![BOB],
            name: String::new(),
            avatar_url: None,
            is_bot: false,
            availability: None,
            status_emoji: None,
            unread: 0,
            mentions: 0,
        });
        let rows = [
            SidebarRow::Threads { unread: 1 },
            section(Section::Channels),
            channel(1, 0, 0),
            channel(2, 3, 0),
            channel(3, 0, 1),
            section(Section::Dms),
            dm,
        ];
        let next = |open: Option<SidebarKey>, down, only_unread| {
            let target = next_place(&rows, open.as_ref(), down, only_unread)?;
            Some(match target {
                TimelineTarget::Topic { channel_id, .. } => channel_id,
                TimelineTarget::Dm { user_ids } => user_ids[0],
                TimelineTarget::NewThread { .. } => unreachable!(),
            })
        };
        let at = |id| Some(SidebarKey::Channel(id));
        let bob = || Some(SidebarKey::Dm(vec![BOB]));
        assert_eq!(next(at(3), true, false), Some(BOB));
        assert_eq!(next(bob(), true, false), None);
        assert_eq!(next(bob(), false, false), Some(3));
        assert_eq!(next(at(1), false, false), None);
        assert_eq!(next(Some(SidebarKey::Threads), true, false), Some(1));
        // not in the list, or nothing is open
        assert_eq!(next(at(99), true, false), Some(1));
        assert_eq!(next(None, false, false), Some(BOB));

        assert_eq!(next(at(1), true, true), Some(2));
        assert_eq!(next(at(2), true, true), Some(3));
        assert_eq!(next(at(3), true, true), Some(2));
        assert_eq!(next(at(2), false, true), Some(3));
        assert_eq!(next_place(&rows[..3], None, true, true), None);
    }

    #[test]
    fn collapsed_sections_stay_so_after_a_restart() {
        let core = crate::tests::core_with(Default::default());
        let account = 1;
        let sql =
            "INSERT INTO accounts VALUES (1, 'https://127.0.0.1:1/', '', '', 8, '', 498, '', 0)";
        core.session.db.lock().execute(sql, []).unwrap();
        let is_collapsed = |rows: &[SidebarRow]| {
            rows.iter().any(|row| {
                matches!(
                    row,
                    SidebarRow::Section {
                        section: Section::Channels,
                        is_collapsed: true
                    }
                )
            })
        };
        let _live = core.pretend(account, quiet());
        let updates = core.sidebar(account).unwrap();
        let mut list = vec![];
        core.collapse_section(account, &Section::Channels, true)
            .unwrap();
        while let Ok(diffs) = updates.try_recv() {
            apply(&mut list, diffs);
        }
        assert!(is_collapsed(&list));
        let saved = core.collapsed_sections(account).unwrap();
        assert_eq!(saved, [Section::Channels.key()].into());
    }

    #[test]
    fn the_list_of_direct_messages_ignores_the_sidebar_filter() {
        let core = crate::tests::core_with(Default::default());
        let account = 1;
        let sql =
            "INSERT INTO accounts VALUES (1, 'https://127.0.0.1:1/', '', '', 8, '', 498, '', 0)";
        core.session.db.lock().execute(sql, []).unwrap();
        let _live = core.pretend(account, quiet());
        let (sidebar, dms) = (
            core.sidebar(account).unwrap(),
            core.direct_messages(account).unwrap(),
        );
        core.with_live(account, |live| {
            for json in [
                message(1, To::Dm(&[BOB]), &["read"]),
                message(2, To::Dm(&[CAROL]), &["read"]),
            ] {
                live.store.as_mut().unwrap().apply(event(json)).unwrap();
            }
            Ok(())
        })
        .unwrap();
        core.collapse_section(account, &Section::Dms, true).unwrap();
        let filter = SidebarFilter {
            unread_only: true,
            ..Default::default()
        };
        core.set_sidebar_filter(account, filter).unwrap();

        let shown = |updates: async_channel::Receiver<_>| {
            let mut list = vec![];
            while let Ok(diffs) = updates.try_recv() {
                apply(&mut list, diffs);
            }
            let mut names = vec![];
            for row in list {
                if let SidebarRow::Dm(row) = row {
                    names.push(row.name);
                }
            }
            names
        };
        assert!(shown(sidebar).is_empty());
        assert_eq!(shown(dms), ["Carol", "Bob"]);
    }

    #[test]
    fn filters_by_query_unread_only_and_hides_inactive_channels() {
        let mut s = quiet();
        // Force demotion of inactive channels regardless of count.
        s.user_settings.demote_inactive_streams = DemoteInactiveStreams::Always;
        // Mark sandbox (2) and general (3) inactive; pin sandbox so it stays visible.
        for sub in &mut s.subscriptions {
            if sub.channel.stream_id == 2 || sub.channel.stream_id == 3 {
                sub.channel.is_recently_active = false;
            }
            if sub.channel.stream_id == 2 {
                sub.settings.pin_to_top = true;
            }
        }
        let mut store = Store::new(s);
        for json in [
            message(1, To::Dm(&[BOB]), &[]),
            message(2, To::Dm(&[CAROL]), &["read"]),
            message(3, To::Topic(6, "a"), &[]),
        ] {
            store.apply(event(json)).unwrap();
        }

        // Default filter: sandbox stays (pinned), general is hidden under Inactive 1 closed.
        let shown = shown_filtered(&store, &HashSet::new(), &SidebarFilter::default());
        assert!(shown.contains(&"sandbox".into()), "{shown:?}");
        assert!(!shown.contains(&"general".into()), "{shown:?}");
        assert!(shown.contains(&"= Inactive 1 closed".into()), "{shown:?}");

        // Expanding inactive reveals general under the disclosure row.
        let expanded = SidebarFilter {
            show_inactive: true,
            ..Default::default()
        };
        let shown = shown_filtered(&store, &HashSet::new(), &expanded);
        assert!(shown.contains(&"= Inactive 1 open".into()), "{shown:?}");
        assert!(shown.contains(&"general".into()), "{shown:?}");

        // Query finds inactive and collapsed channels and strips leading '#'.
        let collapsed = [Section::Channels.key(), Section::Dms.key()].into();
        let by_name = SidebarFilter {
            query: "#gen".into(),
            ..Default::default()
        };
        assert_eq!(
            shown_filtered(&store, &collapsed, &by_name),
            ["= Channels", "general"]
        );
        let by_dm = SidebarFilter {
            query: "car".into(),
            ..Default::default()
        };
        assert_eq!(
            shown_filtered(&store, &collapsed, &by_dm),
            ["= Dms", "Carol"]
        );

        // Unread only shows only unread channels & DMs (chat-only + Bob).
        let unread_only = SidebarFilter {
            unread_only: true,
            ..Default::default()
        };
        assert_eq!(
            shown_filtered(&store, &HashSet::new(), &unread_only),
            ["= Channels", "chat-only 1/0", "= Dms", "Bob 1/0"]
        );

        // An inactive channel with an unread message stays visible, not hidden.
        store
            .apply(event(message(4, To::Topic(3, "x"), &[])))
            .unwrap();
        let shown = shown_filtered(&store, &HashSet::new(), &SidebarFilter::default());
        assert!(shown.contains(&"general 1/0".into()), "{shown:?}");
        assert!(
            !shown.iter().any(|row| row.starts_with("= Inactive")),
            "{shown:?}"
        );
    }

    #[test]
    fn automatic_inactive_demotion_triggers_at_twenty_channels() {
        let mut s = quiet();
        s.user_settings.demote_inactive_streams = DemoteInactiveStreams::Automatic;
        s.subscriptions[0].channel.is_recently_active = false;
        let name = s.subscriptions[0].channel.name.clone();
        // Below 20 subscriptions: inactive channel stays visible.
        let small = Store::new(s.clone());
        let shown = shown_filtered(&small, &HashSet::new(), &SidebarFilter::default());
        assert!(shown.contains(&name), "{shown:?}");

        // Add synthetic subscriptions up to 20: inactive channel moves under Inactive.
        let template = s.subscriptions[1].clone();
        let mut next_id = 100u64;
        while s.subscriptions.len() < AUTO_DEMOTE_THRESHOLD {
            let mut extra = template.clone();
            extra.channel.stream_id = next_id;
            extra.channel.name = format!("extra-{next_id}");
            extra.channel.is_recently_active = true;
            extra.settings.pin_to_top = false;
            s.streams.push(extra.channel.clone());
            s.subscriptions.push(extra);
            next_id += 1;
        }
        let large = Store::new(s.clone());
        let shown = shown_filtered(&large, &HashSet::new(), &SidebarFilter::default());
        assert!(!shown.contains(&name), "{shown:?}");
        assert!(shown.contains(&"= Inactive 1 closed".into()), "{shown:?}");

        // Never overrides the threshold.
        s.user_settings.demote_inactive_streams = DemoteInactiveStreams::Never;
        let never = Store::new(s);
        let shown = shown_filtered(&never, &HashSet::new(), &SidebarFilter::default());
        assert!(shown.contains(&name), "{shown:?}");
    }

    #[test]
    fn changes_add_up() {
        let mut below = random(0x1234_5678_9ABC_DEF1);
        let mut store = Store::new(quiet());
        let (mut listener, updates) = Listener::new();
        let mut list = vec![];
        for id in 1..2000 {
            let channel = 1 + below(9) as u64;
            let to = match below(4) {
                0 => To::Dm(&[BOB]),
                1 => To::Dm(&[BOB, CAROL]),
                _ => To::Topic(channel, "a"),
            };
            let json = match below(6) {
                0 => set(channel, "pin_to_top", json!(below(2) == 0)),
                1 => set(channel, "is_muted", json!(below(2) == 0)),
                2 => change(channel, "name", json!(format!("c{}", below(99)))),
                3 => json!({"type": "update_message_flags", "op": "add", "flag": "read",
                    "messages": [below(id) as u64], "all": false}),
                _ => message(id as u64, to, &[["mentioned", "x"][below(2)]]),
            };
            store.apply(event(json)).unwrap();
            let rows = rows(
                &store,
                &store.counts(),
                &realm(),
                &HashSet::new(),
                &SidebarFilter::default(),
                0,
            );
            assert!(listener.publish(&rows, SidebarRow::key));
            while let Ok(diffs) = updates.try_recv() {
                assert!(!diffs.is_empty());
                apply(&mut list, diffs);
            }
            assert_eq!(list, rows);
        }
        drop(updates);
        assert!(!listener.publish(&[], SidebarRow::key));
    }

    /// Bob follows his lists while Alice writes.
    #[test]
    fn live_lists_follow_messages() {
        use std::time::{Duration, Instant};

        use futures_executor::block_on;
        use zooslick_api::{Destination, FlagOp, NewMessage};

        use crate::{ConnectionState, tests::core_with, vm::AccountRow};

        if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
            return;
        }
        let core = core_with(Default::default());
        let accounts = core.account_rows().unwrap();
        let mut account_rows: Vec<AccountRow> = vec![];
        let login = |name: &str| {
            let login = core.login_password(
                "zulip.localhost:8443".into(),
                format!("{name}@zooslick.test"),
                "zooslick-dev-password".into(),
            );
            block_on(login).unwrap()
        };
        let (alice, bob) = (login("alice"), login("bob"));
        let client = core.session.client(alice.id).unwrap().unwrap();
        let _states = core.connect(bob.id).unwrap();
        let sidebar = core.sidebar(bob.id).unwrap();
        let mut rows = vec![];

        let start = Instant::now();
        // waits until Alice's row has `unread` more than `before`, and reports row and badge
        let mut wait = |done: &dyn Fn(&DmRow, u32) -> bool| loop {
            while let Ok(diffs) = sidebar.try_recv() {
                apply(&mut rows, diffs);
            }
            while let Ok(diffs) = accounts.try_recv() {
                apply(&mut account_rows, diffs);
            }
            let account = account_rows.iter().find(|row| row.id == bob.id).unwrap();
            let dm = rows.iter().find_map(|row| match row {
                SidebarRow::Dm(dm) if dm.user_ids == [alice.user_id] => Some(dm.clone()),
                _ => None,
            });
            if let Some(dm) = dm
                && account.state == Some(ConnectionState::Live)
                && done(&dm, account.badge)
            {
                return (dm, account.badge);
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{account:?} {rows:#?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        };
        let (before, badge) = wait(&|_, _| true);

        let id = {
            let client = client.clone();
            block_on(core.run(async move {
                let to = [bob.user_id];
                let message = NewMessage {
                    to: Destination::Direct(&to),
                    content: "for the sidebar",
                    queue_id: "",
                    local_id: "",
                    idempotency_key: "8e03978e-40d5-43e8-bc93-6894a57f9324",
                };
                Ok(client.send_message(message).await?.id)
            }))
            .unwrap()
        };
        wait(&|dm, sum| dm.unread == before.unread + 1 && sum == badge + 1);
        let reader = core.session.client(bob.id).unwrap().unwrap();
        block_on(core.run(async move {
            reader.update_flags(&[id], FlagOp::Add, "read").await?;
            Ok(client.delete_message(id).await?)
        }))
        .unwrap();
        wait(&|dm, sum| dm.unread == before.unread && sum == badge);

        core.disconnect(bob.id);
        while block_on(sidebar.recv()).is_ok() {}
        core.remove_account(bob.id).unwrap();
        while let Ok(diffs) = accounts.try_recv() {
            apply(&mut account_rows, diffs);
        }
        let ids: Vec<_> = account_rows.iter().map(|row| row.id).collect();
        assert_eq!(ids, [alice.id]);
    }
}
