#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Api(#[from] zooslick_api::Error),
    #[error("database: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("database upgrade: {0}")]
    Migration(#[from] rusqlite_migration::Error),
    /// The system's key storage failed, for example because it is locked.
    #[error("key storage: {0}")]
    Secret(String),
    #[error("not a server address")]
    InvalidAddress,
    #[error("no Zulip organization at this address")]
    NoOrganization,
    #[error("no such account")]
    NoAccount,
    /// Call `Core::connect` first.
    #[error("this account is not connected")]
    NotConnected,
    #[error("the thread has no messages any more")]
    EmptyThread,
    #[error("another thread has this name")]
    NameTaken,
    #[error("this name means no topic")]
    ReservedName,
    #[error("no such channel")]
    NoSuchChannel,
    #[error("no such group")]
    NoSuchGroup,
    #[error("no such person")]
    NoSuchPerson,
    #[error("a channel needs a name")]
    NoChannelName,
    #[error("another channel has this name")]
    ChannelNameTaken,
    #[error("a group needs a name")]
    NoGroupName,
    #[error("another group has this name")]
    GroupNameTaken,
    #[error("enter at least one email address")]
    NoInviteEmail,
    #[error("not a valid channel color")]
    InvalidColor,
    #[error("empty, or already in the poll")]
    PollOptionTaken,
    #[error("empty, or already in the to-do list")]
    TodoTaskTaken,
    /// With the number of characters that fit.
    #[error("longer than {0}")]
    TooLong(usize),
    #[error("no such message")]
    NoSuchMessage,
    /// The answer was lost.
    #[error("the server may have done it")]
    MaybeDone,
    #[error("no such emoji")]
    UnknownEmoji,
    #[error("GIF search is not available in this organization")]
    GifsUnavailable,
    #[error("video calls are not available in this organization")]
    CallsUnavailable,
    #[error("not a name for an emoji")]
    BadEmojiName,
    #[error("another custom emoji has this name")]
    EmojiNameTaken,
    #[error("only administrators may replace this emoji")]
    BuiltInEmoji,
    /// A filter in a search that cannot be used, in words for the person.
    #[error("{0}")]
    Search(String),
    #[error("not a link for the browser")]
    UnsafeLink,
    /// A login link arrived although nobody is signing in, or it was used already.
    #[error("no sign-in is waiting for this link")]
    NoPendingLogin,
    #[error("this link belongs to another organization")]
    WrongRealm,
    #[error("not a valid sign-in link")]
    InvalidLoginLink,
    #[error("notification: {0}")]
    Push(#[from] zooslick_push_proto::Error),
    #[error("no key for this notification")]
    NoPushKey,
    #[error("this device is not registered for notifications")]
    NoPushDevice,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// For people. [`std::fmt::Display`] is for logs.
    pub fn message(&self) -> String {
        use zooslick_api::Error as Api;
        let text = match self {
            Self::Api(Api::Network(_)) => {
                "Cannot reach the server. Check the address and your connection."
            }
            Self::Api(Api::Unauthorized { code, .. }) if code == "AUTHENTICATION_FAILED" => {
                "Wrong email or password."
            }
            Self::Api(Api::Unauthorized { code, .. }) if code == "INVALID_API_KEY" => {
                "You were signed out. Sign in again."
            }
            Self::Api(Api::Api { code, .. }) if code == "INVALID_VIDEO_CALL_PROVIDER_TOKEN" => {
                "Authorize your video call account in Zulip on the web first."
            }
            Self::Api(Api::Unauthorized { msg, .. } | Api::Api { msg, .. }) => msg,
            Self::Api(Api::RateLimited { .. }) => "Too many tries. Wait a moment, then try again.",
            Self::Api(Api::UnsupportedServer { .. }) => {
                "This server is too old. Zooslick needs Zulip 12.0 or newer."
            }
            Self::Api(Api::InsecureRealm(_)) => {
                "This server does not use https, so signing in is not safe."
            }
            Self::Api(Api::Malformed { status, .. }) if *status >= 500 => {
                "The server has a problem. Try again later."
            }
            Self::Api(Api::Malformed { .. }) | Self::NoOrganization => {
                "There is no Zulip organization at this address."
            }
            Self::Api(Api::InvalidUrl(_)) | Self::InvalidAddress => {
                "This is not a server address. It looks like chat.example.com."
            }
            Self::Database(_) | Self::Migration(_) => "Zooslick cannot save its data.",
            Self::Secret(_) => "The system's key storage refused to save the sign-in.",
            Self::Search(text) => text,
            Self::NoAccount => "This account was removed.",
            Self::NotConnected => "Not connected.",
            Self::UnknownEmoji => "This emoji is not available here.",
            Self::GifsUnavailable => "GIF search is not available in this organization.",
            Self::CallsUnavailable => "Video calls are not available in this organization.",
            Self::BadEmojiName => {
                "Use letters from a to z, digits, - and _. A letter or a digit comes last."
            }
            Self::EmojiNameTaken => "There is already an emoji with this name.",
            Self::BuiltInEmoji => {
                "Zulip has an emoji with this name. Only administrators can replace it."
            }
            Self::UnsafeLink => "Zooslick does not open links of this kind.",
            Self::NoPendingLogin => "This sign-in link was used already. Start again.",
            Self::WrongRealm => "This sign-in link belongs to another organization.",
            Self::NameTaken => "There is already a thread with this name.",
            Self::ReservedName => "Zulip uses this name for messages outside of threads.",
            Self::NoSuchPerson => "This person is not known here.",
            Self::NoSuchChannel => "This channel is not there any more.",
            Self::NoSuchGroup => "This group is not there any more.",
            Self::NoChannelName => "A channel needs a name.",
            Self::PollOptionTaken => "The poll already has this option.",
            Self::TodoTaskTaken => "The to-do list already has this task.",
            Self::ChannelNameTaken => "There is already a channel with this name.",
            Self::NoGroupName => "A group needs a name.",
            Self::GroupNameTaken => "There is already a group with this name.",
            Self::NoInviteEmail => "Enter at least one email address.",
            Self::InvalidColor => "Choose a valid hex color such as #76ce90.",
            Self::TooLong(limit) => return format!("Use at most {limit} characters."),
            Self::NoSuchMessage => "This message is not there any more.",
            Self::MaybeDone => {
                "The connection was lost. Look whether it is in the list before you try again."
            }
            Self::EmptyThread => "This thread has no messages any more.",
            Self::InvalidLoginLink => "This is not a sign-in link. It starts with zulip://login.",
            Self::Push(_) | Self::NoPushKey => "This notification cannot be read.",
            Self::NoPushDevice => "This device is not set up for notifications yet.",
        };
        text.into()
    }
}
