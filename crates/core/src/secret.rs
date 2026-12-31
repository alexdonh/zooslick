use crate::{Account, Result};

/// The system's protected storage, supplied by each app. Report failures as
/// [`crate::Error::Secret`], without the value.
pub trait SecretStore: Send + Sync {
    fn get(&self, key: String) -> Result<Option<Vec<u8>>>;
    fn set(&self, key: String, value: Vec<u8>) -> Result<()>;
    fn delete(&self, key: String) -> Result<()>;
}

impl Account {
    /// The name under which the [`SecretStore`] has the key of this account. On phones it also
    /// has keys for notifications.
    pub fn secret_key(&self) -> String {
        api_key(self.id)
    }
}

pub(crate) fn api_key(account_id: i64) -> String {
    format!("account/{account_id}/api_key")
}

/// Without the account, because a notification names only the key.
pub(crate) fn push_key(id: u32) -> String {
    format!("push_key/{id}")
}
