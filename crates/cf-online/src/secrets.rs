//! API tokens for online providers, stored only in the OS credential store (SECURITY.md §1
//! "Secrets"): Keychain on macOS, Credential Manager on Windows, Secret Service on Linux.
//!
//! Never in SQLite, settings files, logs, backups or crash reports. Keys are a closed enum so no
//! caller can read or overwrite arbitrary credentials of other apps, and [`Secret`] redacts itself
//! in `Debug`/`Display`.

use std::fmt;

/// Service name under which every CrateForge credential is stored.
const SERVICE: &str = "dev.crateforge.desktop";

/// Longest token we accept; real provider tokens are < 1 KiB.
const MAX_SECRET_LEN: usize = 8 * 1024;

/// Every secret CrateForge may store. Add a variant per provider (TAG-05).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecretKey {
    DiscogsToken,
    SpotifyClientSecret,
    LocalApiToken,
}

impl SecretKey {
    fn account(self) -> &'static str {
        match self {
            Self::DiscogsToken => "discogs-token",
            Self::SpotifyClientSecret => "spotify-client-secret",
            Self::LocalApiToken => "local-api-token",
        }
    }
}

/// A secret value that refuses to be printed.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// Wraps a value, rejecting empty or oversized input.
    pub fn new(value: String) -> Result<Self, SecretError> {
        if value.is_empty() || value.len() > MAX_SECRET_LEN {
            return Err(SecretError::InvalidValue);
        }
        Ok(Self(value))
    }

    /// The raw value — only for building the outgoing request header.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    #[error("the system credential store is unavailable")]
    StoreUnavailable,
    #[error("secret value is empty or too long")]
    InvalidValue,
    #[error("credential store error")]
    Store(#[source] keyring::Error),
}

/// Storage backend. The app uses [`Keychain`]; tests can provide an in-memory store.
pub trait SecretStore: Send + Sync {
    fn get(&self, key: SecretKey) -> Result<Option<Secret>, SecretError>;
    fn set(&self, key: SecretKey, value: &Secret) -> Result<(), SecretError>;
    fn delete(&self, key: SecretKey) -> Result<(), SecretError>;
}

/// The OS credential store.
#[derive(Debug, Default, Clone, Copy)]
pub struct Keychain;

impl Keychain {
    fn entry(key: SecretKey) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(SERVICE, key.account()).map_err(|e| match e {
            keyring::Error::NoDefaultStore => SecretError::StoreUnavailable,
            other => SecretError::Store(other),
        })
    }
}

impl SecretStore for Keychain {
    fn get(&self, key: SecretKey) -> Result<Option<Secret>, SecretError> {
        match Self::entry(key)?.get_password() {
            Ok(value) => Secret::new(value).map(Some),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(SecretError::Store(e)),
        }
    }

    fn set(&self, key: SecretKey, value: &Secret) -> Result<(), SecretError> {
        Self::entry(key)?
            .set_password(value.expose())
            .map_err(SecretError::Store)
    }

    fn delete(&self, key: SecretKey) -> Result<(), SecretError> {
        match Self::entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(SecretError::Store(e)),
        }
    }
}
