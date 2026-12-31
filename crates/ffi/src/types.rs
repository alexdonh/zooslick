use zooslick_api::{
    ExternalAuthenticationMethod, ProfileFieldType, ReactionType, Role, ServerSettings,
};
use zooslick_core::{
    CallProvider, GifProvider,
    content::Block,
    vm::{
        AccountSettings, ActivityKind, Attachment, Blocked, ChannelDetails, ChannelLevel,
        Completion, Completions, ComposerState, Edit, EditableProfileField, InviteCapabilities,
        ListedMessage, MessageListRow, MessageRow, MoveOptions, MutedPerson, NotificationSettings,
        Opening, OutboxRow, Poll, PrivacySettings, ReactionRow, RecentConversation, RecentRow,
        ReminderRow, Row, ScheduledRow, SearchHit, SearchPage, SearchQuery, StatusEmoji,
        ThreadLevel, ThreadRow, TimelineTarget, TimelineUpdate, Title, TodoList,
    },
};

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiExternalAuthMethod {
    pub name: String,
    pub display_name: String,
    pub display_icon: Option<String>,
    pub login_url: String,
}

impl From<ExternalAuthenticationMethod> for FfiExternalAuthMethod {
    fn from(m: ExternalAuthenticationMethod) -> Self {
        Self {
            name: m.name,
            display_name: m.display_name,
            display_icon: m.display_icon,
            login_url: m.login_url,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiServerSettings {
    pub zulip_version: String,
    pub zulip_feature_level: u32,
    pub accepts_password: bool,
    pub external_authentication_methods: Vec<FfiExternalAuthMethod>,
    pub require_email_format_usernames: bool,
    pub realm_url: Option<String>,
    pub realm_name: Option<String>,
    pub realm_icon: Option<String>,
    pub realm_description: Option<String>,
}

impl From<ServerSettings> for FfiServerSettings {
    fn from(s: ServerSettings) -> Self {
        let accepts_password = s.accepts_password();
        Self {
            zulip_version: s.zulip_version,
            zulip_feature_level: s.zulip_feature_level,
            accepts_password,
            external_authentication_methods: s
                .external_authentication_methods
                .into_iter()
                .map(Into::into)
                .collect(),
            require_email_format_usernames: s.require_email_format_usernames,
            realm_url: s.realm_url.map(String::from),
            realm_name: s.realm_name,
            realm_icon: s.realm_icon,
            realm_description: s.realm_description,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiReactionType {
    UnicodeEmoji,
    RealmEmoji,
    ZulipExtraEmoji,
    Unknown,
}

impl From<ReactionType> for FfiReactionType {
    fn from(r: ReactionType) -> Self {
        match r {
            ReactionType::UnicodeEmoji => Self::UnicodeEmoji,
            ReactionType::RealmEmoji => Self::RealmEmoji,
            ReactionType::ZulipExtraEmoji => Self::ZulipExtraEmoji,
            ReactionType::Unknown => Self::Unknown,
        }
    }
}

impl From<FfiReactionType> for ReactionType {
    fn from(r: FfiReactionType) -> Self {
        match r {
            FfiReactionType::UnicodeEmoji => Self::UnicodeEmoji,
            FfiReactionType::RealmEmoji => Self::RealmEmoji,
            FfiReactionType::ZulipExtraEmoji => Self::ZulipExtraEmoji,
            FfiReactionType::Unknown => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiReactionRow {
    pub kind: FfiReactionType,
    pub name: String,
    pub code: String,
    pub emoji: Option<String>,
    pub image_url: Option<String>,
    pub user_ids: Vec<u64>,
    pub names: Vec<String>,
    pub mine: bool,
}

impl From<ReactionRow> for FfiReactionRow {
    fn from(r: ReactionRow) -> Self {
        Self {
            kind: r.kind.into(),
            name: r.name,
            code: r.code,
            emoji: r.emoji,
            image_url: r.image_url,
            user_ids: r.user_ids,
            names: r.names,
            mine: r.mine,
        }
    }
}

impl From<FfiReactionRow> for ReactionRow {
    fn from(r: FfiReactionRow) -> Self {
        Self {
            kind: r.kind.into(),
            name: r.name,
            code: r.code,
            emoji: r.emoji,
            image_url: r.image_url,
            user_ids: r.user_ids,
            names: r.names,
            mine: r.mine,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiMessageRow {
    pub id: u64,
    pub sender_id: u64,
    pub sender_name: String,
    pub sender_is_bot: bool,
    pub avatar_url: String,
    pub sender_status: Option<StatusEmoji>,
    pub timestamp: i64,
    pub show_header: bool,
    pub content: Vec<Block>,
    pub poll: Option<Poll>,
    pub todo: Option<TodoList>,
    pub is_me_message: bool,
    pub reactions: Vec<FfiReactionRow>,
    pub edited: bool,
    pub collapsed: bool,
    pub hides_previews: bool,
    pub starred: bool,
    pub unread: bool,
    pub mentions_us: bool,
    pub sender_muted: bool,
    pub thread: Option<ThreadRow>,
}

impl From<MessageRow> for FfiMessageRow {
    fn from(m: MessageRow) -> Self {
        Self {
            id: m.id,
            sender_id: m.sender_id,
            sender_name: m.sender_name,
            sender_is_bot: m.sender_is_bot,
            avatar_url: m.avatar_url,
            sender_status: m.sender_status,
            timestamp: m.timestamp,
            show_header: m.show_header,
            content: m.content,
            poll: m.poll,
            todo: m.todo,
            is_me_message: m.is_me_message,
            reactions: m.reactions.into_iter().map(Into::into).collect(),
            edited: m.edited,
            collapsed: m.collapsed,
            hides_previews: m.hides_previews,
            starred: m.starred,
            unread: m.unread,
            mentions_us: m.mentions_us,
            sender_muted: m.sender_muted,
            thread: m.thread,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
#[allow(clippy::large_enum_variant)]
pub enum FfiRow {
    Loading,
    LoadOlder { failed: bool, paused: bool },
    LoadNewer { failed: bool, paused: bool },
    DateSeparator { timestamp: i64 },
    UnreadMarker,
    Message { row: FfiMessageRow },
    Outbox { row: OutboxRow },
}

impl From<Row> for FfiRow {
    fn from(r: Row) -> Self {
        match r {
            Row::Loading => Self::Loading,
            Row::LoadOlder { failed, paused } => Self::LoadOlder { failed, paused },
            Row::LoadNewer { failed, paused } => Self::LoadNewer { failed, paused },
            Row::DateSeparator { timestamp } => Self::DateSeparator { timestamp },
            Row::UnreadMarker => Self::UnreadMarker,
            Row::Message(row) => Self::Message { row: row.into() },
            Row::Outbox(row) => Self::Outbox { row },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiTimelineUpdate {
    pub is_linked: bool,
    pub level: ThreadLevel,
    pub new_replies: u32,
    /// These messages were saved on this device, and the server did not answer yet.
    pub is_outdated: bool,
    pub target: TimelineTarget,
    pub diffs: Vec<crate::diffs::TimelineDiff>,
}

impl From<TimelineUpdate> for FfiTimelineUpdate {
    fn from(u: TimelineUpdate) -> Self {
        Self {
            is_linked: u.is_linked,
            level: u.level,
            new_replies: u.new_replies,
            is_outdated: u.is_outdated,
            target: u.target,
            diffs: u.diffs.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiBlocked {
    NotConnected,
    Empty,
    TooLong { over: u32 },
    Uploading,
    UploadFailed,
    NoPermission,
    NeedsTopic,
    NoTopics,
}

impl From<Blocked> for FfiBlocked {
    fn from(b: Blocked) -> Self {
        match b {
            Blocked::NotConnected => Self::NotConnected,
            Blocked::Empty => Self::Empty,
            Blocked::TooLong(over) => Self::TooLong {
                over: over.min(u32::MAX as usize) as u32,
            },
            Blocked::Uploading => Self::Uploading,
            Blocked::UploadFailed => Self::UploadFailed,
            Blocked::NoPermission => Self::NoPermission,
            Blocked::NeedsTopic => Self::NeedsTopic,
            Blocked::NoTopics => Self::NoTopics,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiComposerState {
    pub target: TimelineTarget,
    pub attachments: Vec<Attachment>,
    pub can_copy_to_channel: bool,
    pub names: u32,
    pub revision: u64,
    pub can_schedule: bool,
    pub can_write: bool,
    pub gif_providers: Vec<GifProvider>,
    pub call_provider: Option<CallProvider>,
    pub blocked: Option<FfiBlocked>,
    pub blocked_message: Option<String>,
}

impl From<ComposerState> for FfiComposerState {
    fn from(s: ComposerState) -> Self {
        let blocked_message = s.blocked.as_ref().and_then(Blocked::message);
        Self {
            target: s.target,
            attachments: s.attachments,
            can_copy_to_channel: s.can_copy_to_channel,
            names: s.names.min(u32::MAX as usize) as u32,
            revision: s.revision,
            can_schedule: s.can_schedule,
            can_write: s.can_write,
            gif_providers: s.gif_providers,
            call_provider: s.call_provider,
            blocked: s.blocked.map(Into::into),
            blocked_message,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiCompletions {
    pub start: u32,
    pub end: u32,
    pub rows: Vec<Completion>,
}

impl From<Completions> for FfiCompletions {
    fn from(c: Completions) -> Self {
        Self {
            start: c.start.min(u32::MAX as usize) as u32,
            end: c.end.min(u32::MAX as usize) as u32,
            rows: c.rows,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiEdit {
    pub start: u32,
    pub end: u32,
    pub insert: String,
    pub select_start: u32,
    pub select_end: u32,
}

impl From<Edit> for FfiEdit {
    fn from(e: Edit) -> Self {
        Self {
            start: e.start.min(u32::MAX as usize) as u32,
            end: e.end.min(u32::MAX as usize) as u32,
            insert: e.insert,
            select_start: e.select_start.min(u32::MAX as usize) as u32,
            select_end: e.select_end.min(u32::MAX as usize) as u32,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiSearchQuery {
    pub text: String,
    pub scope: Option<TimelineTarget>,
}

impl From<FfiSearchQuery> for SearchQuery {
    fn from(q: FfiSearchQuery) -> Self {
        Self {
            text: q.text,
            scope: q.scope,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiSearchHit {
    pub message_id: u64,
    pub target: TimelineTarget,
    pub place: Title,
    pub thread: Vec<Block>,
    pub sender_name: String,
    pub sender_is_bot: bool,
    pub avatar_url: String,
    pub sender_muted: bool,
    pub timestamp: i64,
    pub is_me_message: bool,
    pub content: Vec<Block>,
}

impl From<SearchHit> for FfiSearchHit {
    fn from(h: SearchHit) -> Self {
        Self {
            message_id: h.message_id,
            target: h.target,
            place: h.place,
            thread: h.thread,
            sender_name: h.sender_name,
            sender_is_bot: h.sender_is_bot,
            avatar_url: h.avatar_url,
            sender_muted: h.sender_muted,
            timestamp: h.timestamp,
            is_me_message: h.is_me_message,
            content: (*h.content).clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiSearchPage {
    pub hits: Vec<FfiSearchHit>,
    pub next: Option<u64>,
}

impl From<SearchPage> for FfiSearchPage {
    fn from(p: SearchPage) -> Self {
        Self {
            hits: p.hits.into_iter().map(Into::into).collect(),
            next: p.next,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiListedMessage {
    pub message: FfiSearchHit,
    pub is_unread: bool,
    pub reactions: Vec<FfiReactionRow>,
    pub kind: Option<ActivityKind>,
}

impl From<ListedMessage> for FfiListedMessage {
    fn from(m: ListedMessage) -> Self {
        Self {
            message: m.message.into(),
            is_unread: m.is_unread,
            reactions: m.reactions.into_iter().map(Into::into).collect(),
            kind: m.kind,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
#[allow(clippy::large_enum_variant)]
pub enum FfiMessageListRow {
    Message { row: FfiListedMessage },
    Loading,
    LoadMore { failed: bool },
}

impl From<MessageListRow> for FfiMessageListRow {
    fn from(r: MessageListRow) -> Self {
        match r {
            MessageListRow::Message(row) => Self::Message { row: (*row).into() },
            MessageListRow::Loading => Self::Loading,
            MessageListRow::LoadMore { failed } => Self::LoadMore { failed },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
#[allow(clippy::large_enum_variant)]
pub enum FfiRecentRow {
    Conversation { row: RecentConversation },
    Loading,
    LoadMore { failed: bool },
}

impl From<RecentRow> for FfiRecentRow {
    fn from(r: RecentRow) -> Self {
        match r {
            RecentRow::Conversation(row) => Self::Conversation { row: *row },
            RecentRow::Loading => Self::Loading,
            RecentRow::LoadMore { failed } => Self::LoadMore { failed },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiChannelDetails {
    pub id: u64,
    pub name: String,
    pub description: Vec<Block>,
    pub description_source: String,
    pub is_private: bool,
    pub is_archived: bool,
    pub is_joined: bool,
    pub is_starred: bool,
    pub members: u32,
    pub created_at: i64,
    pub creator: Option<String>,
    pub level: Option<ChannelLevel>,
    pub cannot_join: Option<String>,
    pub cannot_edit: Option<String>,
    pub cannot_change_privacy: Option<String>,
    pub cannot_archive: Option<String>,
    pub cannot_add: Option<String>,
    pub cannot_remove: Option<String>,
    pub leaves_for_good: bool,
}

impl From<ChannelDetails> for FfiChannelDetails {
    fn from(d: ChannelDetails) -> Self {
        Self {
            id: d.id,
            name: d.name,
            description: (*d.description).clone(),
            description_source: d.description_source,
            is_private: d.is_private,
            is_archived: d.is_archived,
            is_joined: d.is_joined,
            is_starred: d.is_starred,
            members: d.members,
            created_at: d.created_at,
            creator: d.creator,
            level: d.level,
            cannot_join: d.cannot_join,
            cannot_edit: d.cannot_edit,
            cannot_change_privacy: d.cannot_change_privacy,
            cannot_archive: d.cannot_archive,
            cannot_add: d.cannot_add,
            cannot_remove: d.cannot_remove,
            leaves_for_good: d.leaves_for_good,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiChannelChoice {
    pub id: u64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiMoveOptions {
    pub channel_id: u64,
    pub topic: String,
    pub channels: Vec<FfiChannelChoice>,
}

impl From<MoveOptions> for FfiMoveOptions {
    fn from(o: MoveOptions) -> Self {
        Self {
            channel_id: o.channel_id,
            topic: o.topic,
            channels: o
                .channels
                .into_iter()
                .map(|(id, name)| FfiChannelChoice { id, name })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiOpening {
    Timeline {
        target: TimelineTarget,
        near: Option<u64>,
    },
    Browser {
        url: String,
    },
    File {
        path: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiAppLink {
    pub account_id: i64,
    pub opening: FfiOpening,
}

impl From<Opening> for FfiOpening {
    fn from(o: Opening) -> Self {
        match o {
            Opening::Timeline { target, near } => Self::Timeline { target, near },
            Opening::Browser(url) => Self::Browser { url },
            Opening::File(path) => Self::File {
                path: path.to_string_lossy().into_owned(),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiScheduledRow {
    pub id: u64,
    pub target: TimelineTarget,
    pub place: Title,
    pub text: String,
    pub content: Vec<Block>,
    pub deliver_at: i64,
    pub failed: bool,
}

impl From<ScheduledRow> for FfiScheduledRow {
    fn from(s: ScheduledRow) -> Self {
        Self {
            id: s.id,
            target: s.target,
            place: s.place,
            text: s.text,
            content: (*s.content).clone(),
            deliver_at: s.deliver_at,
            failed: s.failed,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiReminderRow {
    pub id: u64,
    pub message_id: u64,
    pub content: Vec<Block>,
    pub deliver_at: i64,
    pub failed: bool,
}

impl From<ReminderRow> for FfiReminderRow {
    fn from(r: ReminderRow) -> Self {
        Self {
            id: r.id,
            message_id: r.message_id,
            content: (*r.content).clone(),
            deliver_at: r.deliver_at,
            failed: r.failed,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiProfileFieldKind {
    ShortText,
    LongText,
    Choice,
    Date,
    Link,
    User,
    ExternalAccount,
    Pronouns,
    Unknown,
}

impl From<ProfileFieldType> for FfiProfileFieldKind {
    fn from(k: ProfileFieldType) -> Self {
        match k {
            ProfileFieldType::ShortText => Self::ShortText,
            ProfileFieldType::LongText => Self::LongText,
            ProfileFieldType::Choice => Self::Choice,
            ProfileFieldType::Date => Self::Date,
            ProfileFieldType::Link => Self::Link,
            ProfileFieldType::User => Self::User,
            ProfileFieldType::ExternalAccount => Self::ExternalAccount,
            ProfileFieldType::Pronouns => Self::Pronouns,
            ProfileFieldType::Unknown => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiChoiceOption {
    pub key: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiEditableProfileField {
    pub id: u64,
    pub name: String,
    pub hint: String,
    pub kind: FfiProfileFieldKind,
    pub required: bool,
    pub editable: bool,
    pub value: String,
    pub choices: Vec<FfiChoiceOption>,
}

impl From<EditableProfileField> for FfiEditableProfileField {
    fn from(f: EditableProfileField) -> Self {
        Self {
            id: f.id,
            name: f.name,
            hint: f.hint,
            kind: f.kind.into(),
            required: f.required,
            editable: f.editable,
            value: f.value,
            choices: f
                .choices
                .into_iter()
                .map(|(key, text)| FfiChoiceOption { key, text })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiAccountSettings {
    pub full_name: String,
    pub email: String,
    pub avatar_url: String,
    pub can_change_name: bool,
    pub can_change_avatar: bool,
    pub can_change_password: bool,
    pub password_min_length: u32,
    pub max_avatar_mib: u64,
    pub twenty_four_hour_time: bool,
    pub timezone: String,
    pub custom_fields: Vec<FfiEditableProfileField>,
    pub alert_words: Vec<String>,
    pub muted_people: Vec<MutedPerson>,
    pub notifications: NotificationSettings,
    pub privacy: PrivacySettings,
}

impl From<AccountSettings> for FfiAccountSettings {
    fn from(s: AccountSettings) -> Self {
        Self {
            full_name: s.full_name,
            email: s.email,
            avatar_url: s.avatar_url,
            can_change_name: s.can_change_name,
            can_change_avatar: s.can_change_avatar,
            can_change_password: s.can_change_password,
            password_min_length: s.password_min_length.min(u32::MAX as usize) as u32,
            max_avatar_mib: s.max_avatar_mib,
            twenty_four_hour_time: s.twenty_four_hour_time,
            timezone: s.timezone,
            custom_fields: s.custom_fields.into_iter().map(Into::into).collect(),
            alert_words: s.alert_words,
            muted_people: s.muted_people,
            notifications: s.notifications,
            privacy: s.privacy,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiInviteRole {
    Owner,
    Administrator,
    Moderator,
    Member,
    Guest,
    Unknown,
}

impl From<Role> for FfiInviteRole {
    fn from(r: Role) -> Self {
        match r {
            Role::Owner => Self::Owner,
            Role::Administrator => Self::Administrator,
            Role::Moderator => Self::Moderator,
            Role::Member => Self::Member,
            Role::Guest => Self::Guest,
            Role::Unknown => Self::Unknown,
        }
    }
}

impl From<FfiInviteRole> for Role {
    fn from(r: FfiInviteRole) -> Self {
        match r {
            FfiInviteRole::Owner => Self::Owner,
            FfiInviteRole::Administrator => Self::Administrator,
            FfiInviteRole::Moderator => Self::Moderator,
            FfiInviteRole::Member => Self::Member,
            FfiInviteRole::Guest => Self::Guest,
            FfiInviteRole::Unknown => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiInviteCapabilities {
    pub can_invite_by_email: bool,
    pub can_create_invite_link: bool,
    pub roles: Vec<FfiInviteRole>,
}

impl From<InviteCapabilities> for FfiInviteCapabilities {
    fn from(c: InviteCapabilities) -> Self {
        Self {
            can_invite_by_email: c.can_invite_by_email,
            can_create_invite_link: c.can_create_invite_link,
            roles: c.roles.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiColorOption {
    pub hex: String,
    pub name: String,
}

/// A task that is written in the dialog for a to-do list.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiTodoDraft {
    pub task: String,
    pub desc: String,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiPushState {
    pub is_on: bool,
    pub message: String,
}
