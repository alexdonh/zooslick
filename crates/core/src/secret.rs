use crate::Result;

/// The system's protected storage, supplied by each app. Report failures as
/// [`crate::Error::Secret`], without the value.
pub trait SecretStore: Send + Sync {
    fn get(&self, key: String) -> Result<Option<Vec<u8>>>;
    fn set(&self, key: String, value: Vec<u8>) -> Result<()>;
    fn delete(&self, key: String) -> Result<()>;
}

pub(crate) fn api_key(account_id: i64) -> String {
    format!("account/{account_id}/api_key")
}
