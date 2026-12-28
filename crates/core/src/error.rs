#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Api(#[from] zoolip_api::Error),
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
    /// A login link arrived although nobody is signing in, or it was used already.
    #[error("no sign-in is waiting for this link")]
    NoPendingLogin,
    #[error("this link belongs to another organization")]
    WrongRealm,
    #[error("not a valid sign-in link")]
    InvalidLoginLink,
}

pub type Result<T> = std::result::Result<T, Error>;
