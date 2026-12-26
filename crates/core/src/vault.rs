use crate::AppResult;

/// OS credential store. Secrets never go to the database, logs or events.
pub trait SecretVault: Send + Sync {
    fn set(&self, account: &str, secret: &[u8]) -> AppResult<()>;
    fn get(&self, account: &str) -> AppResult<Option<Vec<u8>>>;
    /// Removing a missing entry succeeds.
    fn delete(&self, account: &str) -> AppResult<()>;
}
