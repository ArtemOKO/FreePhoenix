use std::sync::Mutex;

use keyring::v1::{Entry, Error};

use crate::SecretToken;

/// Where a token stays between runs.
///
/// The calls may block for a long time, because the system can ask the user to
/// unlock the keyring. Never call them on the interface thread.
pub trait TokenStore: Send + Sync {
    fn load(&self) -> Result<Option<SecretToken>, TokenStoreError>;
    fn save(&self, token: &SecretToken) -> Result<(), TokenStoreError>;
    /// Succeeds if there is nothing to delete.
    fn delete(&self) -> Result<(), TokenStoreError>;
}

/// Keyring errors can contain the stored bytes, so the original error is
/// turned into text that has none.
#[derive(Debug, thiserror::Error)]
pub enum TokenStoreError {
    #[error("the system keyring is not available: {0}")]
    Unavailable(String),
    #[error("the entry in the system keyring is damaged")]
    Damaged,
}

/// Secret Service on Linux, Credential Manager on Windows.
pub struct KeyringStore {
    service: String,
    account: String,
}

impl KeyringStore {
    /// `account` names the sign-in method, see [`crate::SignIn::id`].
    pub fn new(account: &str) -> Self {
        Self::with_service("FreePhoenix", account)
    }

    fn with_service(service: &str, account: &str) -> Self {
        Self {
            service: service.to_owned(),
            account: account.to_owned(),
        }
    }

    fn entry(&self) -> Result<Entry, TokenStoreError> {
        if let Err(error) = Entry::store_status() {
            return Err(TokenStoreError::Unavailable(describe(error)));
        }
        Entry::new(&self.service, &self.account).map_err(convert)
    }
}

impl TokenStore for KeyringStore {
    fn load(&self) -> Result<Option<SecretToken>, TokenStoreError> {
        match self.entry()?.get_password() {
            Ok(value) => match SecretToken::new(value) {
                Some(token) => Ok(Some(token)),
                None => Err(TokenStoreError::Damaged),
            },
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(convert(error)),
        }
    }

    fn save(&self, token: &SecretToken) -> Result<(), TokenStoreError> {
        self.entry()?.set_password(token.expose()).map_err(convert)
    }

    fn delete(&self) -> Result<(), TokenStoreError> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(error) => Err(convert(error)),
        }
    }
}

fn convert(error: Error) -> TokenStoreError {
    match error {
        Error::BadEncoding(_) | Error::BadDataFormat(..) => TokenStoreError::Damaged,
        error => TokenStoreError::Unavailable(describe(&error)),
    }
}

fn describe(error: &Error) -> String {
    match error {
        Error::BadEncoding(_) | Error::BadDataFormat(..) => "unreadable data".to_owned(),
        error => error.to_string(),
    }
}

/// Keeps the token until the program ends. For tests and for people who do not
/// want to save the token.
#[derive(Default)]
pub struct MemoryStore(Mutex<Option<SecretToken>>);

impl MemoryStore {
    fn slot(&self) -> std::sync::MutexGuard<'_, Option<SecretToken>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl TokenStore for MemoryStore {
    fn load(&self) -> Result<Option<SecretToken>, TokenStoreError> {
        Ok(self.slot().clone())
    }

    fn save(&self, token: &SecretToken) -> Result<(), TokenStoreError> {
        *self.slot() = Some(token.clone());
        Ok(())
    }

    fn delete(&self) -> Result<(), TokenStoreError> {
        *self.slot() = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(store: &dyn TokenStore) {
        store.delete().unwrap();
        assert!(store.load().unwrap().is_none());
        let token = SecretToken::new("not-a-real-token".into()).unwrap();
        store.save(&token).unwrap();
        assert_eq!(store.load().unwrap().unwrap().expose(), "not-a-real-token");
        store.delete().unwrap();
        store.delete().unwrap();
        assert!(store.load().unwrap().is_none());
    }

    #[test]
    fn memory_round_trip() {
        round_trip(&MemoryStore::default());
    }

    /// Touches the real keyring of the user, under its own service name.
    /// Run with `cargo test -p freephoenix-auth -- --ignored`.
    #[test]
    #[ignore = "needs an unlocked system keyring"]
    fn system_keyring_round_trip() {
        let account = format!("test-{}", std::process::id());
        round_trip(&KeyringStore::with_service("FreePhoenix tests", &account));
    }
}
