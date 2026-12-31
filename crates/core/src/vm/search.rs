//! Finds messages by words and by filters such as `from:bob in:#general before:2026-12-24`.

use std::sync::Arc;

use chrono::{DateTime, Days, Local, NaiveDate, TimeZone};
use url::Url;
use zooslack_api::{Anchor, Client, Message, MessagePage, Narrow, Range};

use super::{
    TimelineTarget, Title, composer::quality, fold, message::title, person, threads::split_name,
    timeline::fetch,
};
use crate::{
    Core, Error,
    content::{Block, Inline, parse},
    store::{Conversation, Store},
};

const PAGE: u32 = 30;
/// Searches to offer again.
const RECENT: usize = 8;
const RECENT_KEY: &str = "recent_searches";
/// Names to tell when several match.
const NAMES: usize = 5;
const HAS: [(&str, &str); 5] = [
    ("link", "link"),
    ("file", "attachment"),
    ("attachment", "attachment"),
    ("image", "image"),
    ("reaction", "reaction"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchQuery {
    /// As the person wrote it, with filters.
    pub text: String,
    /// Look only in this channel, with its threads, or in this direct conversation. A filter
    /// `in:` goes before it.
    pub scope: Option<TimelineTarget>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchPage {
    /// The newest first.
    pub hits: Vec<SearchHit>,
    /// For the next page, if there is one.
    pub next: Option<u64>,
}

/// A message as it was when it was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub message_id: u64,
    pub target: TimelineTarget,
    pub place: Title,
    /// The name of the thread with the found words marked; empty if it is in none.
    pub thread: Vec<Block>,
    pub sender_name: String,
    pub sender_is_bot: bool,
    pub avatar_url: String,
    /// The person muted them.
    pub sender_muted: bool,
    pub timestamp: i64,
    pub is_me_message: bool,
    /// With the found words marked.
    pub content: Arc<Vec<Block>>,
}

impl Core {
    /// `before` is [`SearchPage::next`] of the page above. A mistake in a filter is an
    /// [`Error::Search`], which says what is wrong.
    ///
    /// Without a channel the server looks only through messages that this person received.
    pub async fn search(
        &self,
        account_id: i64,
        query: &SearchQuery,
        before: Option<u64>,
    ) -> crate::Result<SearchPage> {
        let client = self.client(account_id)?;
        let wanted = self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            understand(store, query, &Local, Local::now().date_naive()).map_err(Error::Search)
        })??;
        let (messages, next) = self
            .run(async move { Ok(find(&client, &wanted, before).await?) })
            .await?;
        let page = self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            let hits: Vec<_> = messages
                .iter()
                .filter_map(|message| hit(store, live.realm(), message))
                .collect();
            Ok::<_, Error>(SearchPage { hits, next })
        })??;
        if before.is_none()
            && let Err(e) = self.remember_search(account_id, query.text.trim())
        {
            tracing::warn!("cannot remember the search: {e}");
        }
        Ok(page)
    }

    /// The latest first.
    pub fn recent_searches(&self, account_id: i64) -> crate::Result<Vec<String>> {
        let saved = self.account_setting(account_id, RECENT_KEY)?;
        let saved = saved.and_then(|json| serde_json::from_str(&json).ok());
        Ok(saved.unwrap_or_default())
    }

    pub fn forget_searches(&self, account_id: i64) -> crate::Result<()> {
        self.set_account_setting(account_id, RECENT_KEY, "[]")
    }

    fn remember_search(&self, account_id: i64, text: &str) -> crate::Result<()> {
        let mut all = self.recent_searches(account_id)?;
        // each filter that is added searches again; only the last of these is worth a place
        if all
            .first()
            .is_some_and(|last| text.starts_with(&format!("{last} ")))
        {
            all.remove(0);
        }
        all.retain(|old| old != text);
        all.insert(0, text.to_owned());
        all.truncate(RECENT);
        let all = serde_json::Value::from(all).to_string();
        self.set_account_setting(account_id, RECENT_KEY, &all)
    }

    /// `text` with this filter, in place of others of its kind.
    pub fn with_search_filter(
        &self,
        account_id: i64,
        text: &str,
        filter: &SearchFilter,
    ) -> crate::Result<String> {
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            Ok(with_filter(store, text, filter, Local::now().date_naive()))
        })?
    }
}

/// What a person can choose instead of writing it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SearchFilter {
    From {
        user_id: u64,
    },
    /// A channel, or a person with whom we talk.
    In {
        target: TimelineTarget,
    },
    /// `link`, `file`, `image` or `reaction`.
    Has {
        what: String,
    },
    /// The last days with today; 1 is only today.
    Days {
        count: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SearchFilterKind {
    From,
    In,
    Has,
    Date,
}

/// The kinds of filters in a text.
pub fn search_filters(text: &str) -> Vec<SearchFilterKind> {
    let mut kinds = vec![];
    for kind in split(text).iter().filter_map(|(f, _)| f.map(Filter::kind)) {
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    kinds
}

pub fn without_search_filter(text: &str, kind: SearchFilterKind) -> String {
    let parts = split(text).into_iter();
    let parts = parts.filter(|(filter, _)| filter.is_none_or(|f| f.kind() != kind));
    let parts = parts.map(|(filter, value)| match filter {
        Some(filter) => filter.written(&value),
        None => value,
    });
    parts.collect::<Vec<_>>().join(" ")
}

fn with_filter(store: &Store, text: &str, filter: &SearchFilter, today: NaiveDate) -> String {
    // a name that others have too, or that cannot be in quotes, needs the id
    let person = |id: &u64| {
        let users = store.users.by_id.values();
        let users = users.map(|user| (user.user_id, &*user.full_name));
        exact(users, *id)
    };
    let (filter, value) = match filter {
        SearchFilter::From { user_id } => (Filter::From, person(user_id)),
        SearchFilter::In {
            target:
                TimelineTarget::Topic { channel_id, .. } | TimelineTarget::NewThread { channel_id, .. },
        } => {
            let channels = store.channels.by_id.values();
            let channels = channels.map(|c| (c.stream_id, &*c.name));
            (Filter::In, format!("#{}", exact(channels, *channel_id)))
        }
        SearchFilter::In {
            target: TimelineTarget::Dm { user_ids },
        } => {
            let id = user_ids.first().unwrap_or(&store.user_id);
            (Filter::In, format!("@{}", person(id)))
        }
        SearchFilter::Has { what } => (Filter::Has, what.clone()),
        SearchFilter::Days { count } => {
            let before = Days::new(u64::from((*count).max(1)));
            let day = today.checked_sub_days(before).unwrap_or(today);
            (Filter::After, day.to_string())
        }
    };
    let rest = without_search_filter(text, filter.kind());
    let written = filter.written(&value);
    format!("{rest} {written}").trim_start().to_owned()
}

/// A name that finds only this one.
fn exact<'a>(all: impl Iterator<Item = (u64, &'a str)>, id: u64) -> String {
    let all: Vec<_> = all.collect();
    let name = all.iter().find(|(theirs, _)| *theirs == id);
    let name = name.map_or("", |(_, name)| *name);
    let same = all.iter().filter(|(_, n)| fold(n) == fold(name)).count();
    let start = name.split(['"', '“', '”', '„']).next().unwrap_or_default();
    if same > 1 || start != name {
        format!("{}|{id}", start.trim())
    } else {
        name.to_owned()
    }
}

/// What the query means here.
#[derive(Debug, PartialEq)]
struct Wanted {
    narrow: Narrow,
    /// Only messages from this second on.
    from: Option<i64>,
    /// Only messages before this second.
    until: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Filter {
    From,
    In,
    Has,
    Before,
    After,
}

impl Filter {
    fn named(name: &str) -> Option<Self> {
        Some(match &*name.to_lowercase() {
            "from" => Self::From,
            "in" => Self::In,
            "has" => Self::Has,
            "before" => Self::Before,
            "after" => Self::After,
            _ => return None,
        })
    }

    fn kind(self) -> SearchFilterKind {
        match self {
            Self::From => SearchFilterKind::From,
            Self::In => SearchFilterKind::In,
            Self::Has => SearchFilterKind::Has,
            Self::Before | Self::After => SearchFilterKind::Date,
        }
    }

    /// The way back from [`split`].
    fn written(self, value: &str) -> String {
        let name = match self {
            Self::From => "from",
            Self::In => "in",
            Self::Has => "has",
            Self::Before => "before",
            Self::After => "after",
        };
        let sign = usize::from(value.starts_with(['#', '@']));
        let (sign, value) = value.split_at(sign);
        if value.contains(char::is_whitespace) {
            format!("{name}:{sign}\"{value}\"")
        } else {
            format!("{name}:{sign}{value}")
        }
    }
}

/// Words, quoted phrases with their quotes, and values of filters without them.
fn split(text: &str) -> Vec<(Option<Filter>, String)> {
    // macOS likes to change quotes to these
    let text = text.replace(['“', '”', '„'], "\"");
    let mut rest = text.trim_start();
    let mut out = vec![];
    while !rest.is_empty() {
        let filter = rest.split_once(':');
        let filter = filter.and_then(|(name, value)| Some((Filter::named(name)?, value)));
        let start = filter.map_or(rest, |(_, value)| value.trim_start());
        let sign = usize::from(filter.is_some() && start.starts_with(['#', '@']));
        let (sign, value) = start.split_at(sign);
        let end = match value.strip_prefix('"') {
            Some(inside) => inside.find('"').map_or(value.len(), |end| end + 2),
            None => value.find(char::is_whitespace).unwrap_or(value.len()),
        };
        let (value, after) = value.split_at(end);
        out.push(match filter {
            Some((filter, _)) => (
                Some(filter),
                format!("{sign}{}", value.trim_matches('"').trim()),
            ),
            None => (None, value.to_owned()),
        });
        rest = after.trim_start();
    }
    out
}

/// Fails with a text for the person.
fn understand(
    store: &Store,
    query: &SearchQuery,
    zone: &impl TimeZone,
    today: NaiveDate,
) -> Result<Wanted, String> {
    let terms = split(&query.text);
    if terms.is_empty() {
        return Err("Write what to look for.".into());
    }
    let mut narrow = Narrow::default();
    let (mut from, mut until) = (None, None);
    let (mut words, mut people) = (vec![], vec![]);
    let mut has_place = false;
    for (filter, value) in terms {
        let Some(filter) = filter else {
            words.push(value);
            continue;
        };
        if value.trim_start_matches(['#', '@']).is_empty() {
            return Err("There is a filter with nothing after it.".into());
        }
        match filter {
            Filter::From => {
                let name = value.trim_start_matches('@');
                let id = find_person(store, name)?.ok_or_else(|| nobody(name))?;
                narrow = narrow.term("sender", id);
            }
            Filter::In => {
                has_place = true;
                match place(store, &value)? {
                    Place::Channel(id) => narrow = narrow.channel(id),
                    Place::Person(id) => people.push(id),
                }
            }
            Filter::Has => {
                let name = value.to_lowercase();
                let name = name.strip_suffix('s').unwrap_or(&name);
                let known = HAS.iter().find(|(ours, _)| *ours == name);
                let (_, theirs) = known.ok_or("After has: write link, file, image or reaction.")?;
                narrow = narrow.term("has", *theirs);
            }
            Filter::Before => {
                let start = start_of(day(&value, today)?, zone);
                until = Some(until.map_or(start, |old: i64| old.min(start)));
            }
            Filter::After => {
                let next = day(&value, today)?.succ_opt();
                let start = start_of(next.ok_or_else(bad_day)?, zone);
                from = Some(from.map_or(start, |old: i64| old.max(start)));
            }
        }
    }
    let mut dm = |mut ids: Vec<u64>| {
        ids.retain(|id| *id != store.user_id);
        let ids = if ids.is_empty() {
            vec![store.user_id]
        } else {
            ids
        };
        narrow = std::mem::take(&mut narrow).dm(&ids);
    };
    match &query.scope {
        // several people are one conversation
        _ if !people.is_empty() => dm(people),
        Some(
            TimelineTarget::Topic { channel_id, .. } | TimelineTarget::NewThread { channel_id, .. },
        ) if !has_place => narrow = narrow.channel(*channel_id),
        Some(TimelineTarget::Dm { user_ids }) if !has_place => dm(user_ids.clone()),
        _ => {}
    }
    if !words.is_empty() {
        narrow = narrow.term("search", &*words.join(" "));
    }
    Ok(Wanted {
        narrow,
        from,
        until,
    })
}

enum Place {
    Channel(u64),
    Person(u64),
}

/// `#` finds only channels, `@` only people; without either, channels come first.
fn place(store: &Store, value: &str) -> Result<Place, String> {
    let name = value.trim_start_matches(['#', '@']);
    if !value.starts_with('@') {
        let channels = store.channels.by_id.values();
        let channels = channels.map(|c| (c.stream_id, &*c.name));
        if let Some(id) = pick(channels, name, "channels")? {
            return Ok(Place::Channel(id));
        }
    }
    if !value.starts_with('#')
        && let Some(id) = find_person(store, name)?
    {
        return Ok(Place::Person(id));
    }
    Err(match value.starts_with('@') {
        true => nobody(name),
        false => format!("There is no channel “{name}”."),
    })
}

fn nobody(name: &str) -> String {
    format!("There is nobody called “{name}”.")
}

fn find_person(store: &Store, name: &str) -> Result<Option<u64>, String> {
    if name.eq_ignore_ascii_case("me") {
        return Ok(Some(store.user_id));
    }
    let users = |is_active| {
        let users = store.users.by_id.values();
        let users = users.filter(move |user| user.is_active == is_active);
        users.map(|user| (user.user_id, &*user.full_name))
    };
    match pick(users(true), name, "people")? {
        Some(id) => Ok(Some(id)),
        // who left may have written something
        None => pick(users(false), name, "people"),
    }
}

/// The one that matches best. Fails if there are several.
fn pick<'a>(
    all: impl Iterator<Item = (u64, &'a str)>,
    name: &str,
    kind: &str,
) -> Result<Option<u64>, String> {
    // `Bob|12`, as in mentions, for people with the same name
    let with_id = name.rsplit_once('|');
    let with_id = with_id.and_then(|(name, id)| Some((name, id.parse::<u64>().ok()?)));
    let (name, id) = with_id.map_or((name, None), |(name, id)| (name, Some(id)));
    let query = fold(name);
    let mut found = vec![];
    for (theirs, full) in all.filter(|(theirs, _)| id.is_none_or(|id| id == *theirs)) {
        if let Some(quality) = quality(&fold(full), &query) {
            found.push((quality, full, theirs));
        }
    }
    found.sort_unstable();
    let best = found.first().map(|(quality, ..)| *quality);
    found.retain(|(quality, ..)| Some(*quality) == best);
    match &found[..] {
        [] => Ok(None),
        [(_, _, id)] => Ok(Some(*id)),
        several => {
            let is_shared = |name| several.iter().filter(|(_, n, _)| *n == name).count() > 1;
            let names = several.iter().take(NAMES).map(|(_, name, id)| {
                if is_shared(*name) {
                    format!("{name}|{id}")
                } else {
                    (*name).to_owned()
                }
            });
            let mut names = names.collect::<Vec<_>>().join(", ");
            if several.len() > NAMES {
                names += " and others";
            }
            Err(format!(
                "Several {kind} match “{name}”: {names}. Write the whole name, in quotes if it has spaces."
            ))
        }
    }
}

fn bad_day() -> String {
    "Write days like 2026-12-24, today or yesterday.".into()
}

fn day(value: &str, today: NaiveDate) -> Result<NaiveDate, String> {
    let day = match &*value.to_lowercase() {
        "today" => Some(today),
        "yesterday" => today.pred_opt(),
        date => NaiveDate::parse_from_str(date, "%Y-%m-%d").ok(),
    };
    // also keeps out years with two digits, and some that the server cannot read
    let is_sane = |day: &NaiveDate| ("1970-01-02"..="9999-12-30").contains(&&*day.to_string());
    day.filter(is_sane).ok_or_else(bad_day)
}

/// In some places and years the clock goes from 23:59 to 1:00.
fn start_of(day: NaiveDate, zone: &impl TimeZone) -> i64 {
    let times = (0..24).filter_map(|hour| day.and_hms_opt(hour, 0, 0));
    let mut times = times.filter_map(|time| zone.from_local_datetime(&time).earliest());
    let start = times.next().map(|time| time.timestamp());
    start.unwrap_or_else(|| day.and_time(chrono::NaiveTime::MIN).and_utc().timestamp())
}

/// The next messages, the newest first, and where to go on.
async fn find(
    client: &Client,
    wanted: &Wanted,
    mut before: Option<u64>,
) -> zooslack_api::Result<(Vec<Message>, Option<u64>)> {
    loop {
        let start = wanted.until.and_then(|t| DateTime::from_timestamp(t, 0));
        let range = Range {
            anchor: match (before, start) {
                (Some(id), _) => Anchor::Id(id),
                (None, Some(time)) => Anchor::Date(time),
                (None, None) => Anchor::Newest,
            },
            // the one at a date may be older, if there is nothing later
            include_anchor: before.is_none(),
            num_before: PAGE,
            num_after: 0,
        };
        let page = fetch(client, &wanted.narrow, &range).await?;
        let (messages, next) = cut(page, wanted);
        if !messages.is_empty() || next.is_none() {
            return Ok((messages, next));
        }
        before = next;
    }
}

// ponytail: takes later ids for later messages, as the server does with dates; where imported
// messages are out of order, `after:` can miss some
fn cut(page: MessagePage, wanted: &Wanted) -> (Vec<Message>, Option<u64>) {
    let is_late = |m: &Message| wanted.from.is_none_or(|from| m.timestamp >= from);
    let is_early = |m: &Message| wanted.until.is_none_or(|until| m.timestamp < until);
    let oldest = page.messages.first();
    let next = oldest.filter(|m| !page.found_oldest && is_late(m));
    let next = next.map(|m| m.id);
    let messages = page.messages.into_iter().rev();
    (
        messages.filter(|m| is_late(m) && is_early(m)).collect(),
        next,
    )
}

fn hit(store: &Store, realm: &Url, message: &Message) -> Option<SearchHit> {
    let marked = message.match_content.as_ref();
    let content = parse(marked.unwrap_or(&message.content), realm);
    hit_with(store, realm, message, Arc::new(content))
}

pub(super) fn hit_with(
    store: &Store,
    realm: &Url,
    message: &Message,
    content: Arc<Vec<Block>>,
) -> Option<SearchHit> {
    let target = TimelineTarget::of(Conversation::of(message, store.user_id).ok()?)?;
    let (sender_name, avatar_url) = person(
        store,
        realm,
        message.sender_id,
        &message.sender_full_name,
        message.avatar_url.as_deref(),
    );
    let place = title(store, realm, &target);
    // both are empty in direct messages, and in a channel's main messages
    let marked = message.match_subject.as_deref();
    let thread = match (&place.topic, marked.filter(|html| !html.is_empty())) {
        (None, _) => vec![],
        (Some(_), Some(html)) => parse(split_name(html).0, realm),
        (Some(topic), None) => vec![Block::Paragraph(vec![Inline::Text {
            text: split_name(topic).0.to_owned(),
            mark: None,
        }])],
    };
    Some(SearchHit {
        message_id: message.id,
        place,
        thread,
        sender_name,
        sender_is_bot: store
            .users
            .by_id
            .get(&message.sender_id)
            .is_some_and(|user| user.is_bot),
        avatar_url,
        sender_muted: store.users.muted.contains(&message.sender_id),
        timestamp: message.timestamp,
        is_me_message: message.is_me_message,
        content,
        target,
    })
}

#[cfg(test)]
mod tests;
