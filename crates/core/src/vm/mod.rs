//! View models: rows that the apps only have to draw.

pub(crate) mod accounts;
mod channels;
pub(crate) mod composer;
mod details;
pub(crate) mod diff;
pub(crate) mod drafts;
pub(crate) mod emoji;
pub(crate) mod files;
pub(crate) mod message;
pub(crate) mod message_list;
mod people;
pub(crate) mod planned;
mod poll;
mod quote;
mod search;
mod settings;
pub(crate) mod sidebar;
mod switcher;
pub(crate) mod threads;
mod timeline;
mod todo;
pub(crate) mod unreads;

use url::Url;

pub use accounts::AccountRow;
pub use channels::{CHANNEL_COLORS, ChannelDetails, ChannelItem, ChannelLevel, legible_color};
pub use composer::{
    Attachment, AttachmentState, Blocked, Completion, CompletionKind, Completions, Composer,
    ComposerState, Edit, Format, MAX_SNIPPET_TITLE, SnippetRow, UploadError, format_poll,
    format_todo, global_time, html_to_markdown, link_over_selection, toggle_format,
};
pub use details::VersionRow;
pub use diff::{ListDiff, apply};
pub use drafts::{DraftId, DraftRow};
pub use emoji::{EmojiCategory, EmojiSection};
pub use files::{FileFilter, FilePage, MyFile, MyFiles, SharedFile, format_bytes};
pub(crate) use message::title;
pub use message::{CodePlayground, MoveOptions, MoveScope, Opening, ReportOption, Title};
pub use message_list::{ActivityKind, ListedMessage, MessageList, MessageListRow, MessageScope};
pub use people::{
    Availability, GroupRow, InviteCapabilities, InviteRole, InviteRow, MAX_STATUS, PersonRow,
    Profile, ProfileRow, STATUS_CHOICES, StatusEmoji,
};
pub use planned::{
    ReminderRow, ScheduledRow, TimeChoice, local_timestamp, next_morning, time_choices,
};
pub use poll::{Poll, PollOption};
pub use search::{
    SearchFilter, SearchFilterKind, SearchHit, SearchPage, SearchQuery, search_filters,
    without_search_filter,
};
pub use settings::{
    AccountSettings, EditableProfileField, MutedPerson, NotificationSettings, PrivacySettings,
    ServerBoolSetting, timezones,
};
pub use sidebar::{ChannelRow, DmRow, Section, SidebarFilter, SidebarKey, SidebarRow, next_place};
pub use switcher::SwitcherRow;
pub use threads::{
    ThreadItem, ThreadLevel, ThreadList, ThreadScope, ThreadState, ThreadsKey, ThreadsRow,
};
pub use timeline::{
    Allowed, MessageRow, OutboxRow, OutboxState, ReactionRow, Row, ThreadPerson, ThreadRow,
    Timeline, TimelineStart, TimelineTarget, TimelineUpdate,
};
pub(crate) use timeline::{TimelineState, amend, renames, topic_move};
pub use todo::{TodoList, TodoTask};
pub use unreads::{
    RecentConversation, RecentKey, RecentList, RecentPlace, RecentRow, UnreadChannel, UnreadDm,
    UnreadOverview, UnreadTopic,
};

use crate::store::Store;

/// The server gives many addresses relative to the realm.
fn absolute(realm: &Url, url: &str) -> String {
    realm
        .join(url)
        .map_or_else(|_| url.to_owned(), String::from)
}

/// Name and picture as they are now; else the given ones.
fn person(
    store: &Store,
    realm: &Url,
    id: u64,
    name: &str,
    avatar: Option<&str>,
) -> (String, String) {
    let known = store.users.by_id.get(&id);
    let avatar = known.and_then(|p| p.avatar_url.as_deref()).or(avatar);
    let avatar = match avatar {
        Some(url) => absolute(realm, url),
        None => absolute(realm, &format!("/avatar/{id}")),
    };
    (known.map_or(name, |p| &p.full_name).to_owned(), avatar)
}

fn name_of(store: &Store, id: u64) -> String {
    let user = store.users.by_id.get(&id);
    user.map_or("Someone", |user| &user.full_name).to_owned()
}

/// For comparing with what someone typed: without case and accents, so that "nguyen" finds
/// "Nguyễn".
fn fold(text: &str) -> String {
    let parts = icu_normalizer::DecomposingNormalizerBorrowed::new_nfd();
    let letters = parts.normalize_iter(text.chars());
    letters
        .filter(|c| !('\u{300}'..='\u{36F}').contains(c))
        .flat_map(char::to_lowercase)
        // a letter of its own, not an accent
        .map(|c| if c == 'đ' { 'd' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn folds_case_and_accents() {
        assert_eq!(
            super::fold("Đỗ NGUYỄN Ångström 東京 ✔"),
            "do nguyen angstrom 東京 ✔"
        );
    }
}
