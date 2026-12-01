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

/// A secret value that refuses to be printed. No `PartialEq`: compare with [`Secret::verify`],
/// which runs in constant time for equal-length inputs.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    /// Wraps a value. Only visible ASCII (no spaces, CR/LF or control characters) is accepted,
    /// because secrets end up in HTTP headers.
    pub fn new(value: String) -> Result<Self, SecretError> {
        let printable = value.bytes().all(|b| (0x21..=0x7e).contains(&b));
        if value.is_empty() || value.len() > MAX_SECRET_LEN || !printable {
            return Err(SecretError::InvalidValue);
        }
        Ok(Self(value))
    }

    /// The raw value — only for building the outgoing request header.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Constant-time comparison (for the Local API bearer token, SYS-03). Leaks only the length.
    pub fn verify(&self, candidate: &str) -> bool {
        let (a, b) = (self.0.as_bytes(), candidate.as_bytes());
        a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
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

/// Errors carry no secret material: keyring's `BadEncoding`/`BadDataFormat` hold the raw bytes,
/// so they are reduced to a data-less [`StoreFailure`] before they can reach a log.
#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    #[error("the system credential store is unavailable")]
    StoreUnavailable,
    #[error("secret value is empty, too long or not printable ASCII")]
    InvalidValue,
    #[error("credential store error: {0:?}")]
    Store(StoreFailure),
}

/// Data-less classification of a credential store failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreFailure {
    /// The OS store refused access (locked keychain, denied prompt).
    AccessDenied,
    /// The stored value is not valid text (corrupted or written by something else).
    Corrupt,
    /// Any other platform failure.
    Platform,
}

impl From<keyring::Error> for SecretError {
    fn from(e: keyring::Error) -> Self {
        match e {
            keyring::Error::NoDefaultStore => Self::StoreUnavailable,
            keyring::Error::NoStorageAccess(_) => Self::Store(StoreFailure::AccessDenied),
            keyring::Error::BadEncoding(_) | keyring::Error::BadDataFormat(..) => {
                Self::Store(StoreFailure::Corrupt)
            }
            _ => Self::Store(StoreFailure::Platform),
        }
    }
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
        keyring::Entry::new(SERVICE, key.account()).map_err(SecretError::from)
    }
}

impl SecretStore for Keychain {
    fn get(&self, key: SecretKey) -> Result<Option<Secret>, SecretError> {
        match Self::entry(key)?.get_password() {
            Ok(value) => Secret::new(value).map(Some),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn set(&self, key: SecretKey, value: &Secret) -> Result<(), SecretError> {
        Self::entry(key)?
            .set_password(value.expose())
            .map_err(SecretError::from)
    }

    fn delete(&self, key: SecretKey) -> Result<(), SecretError> {
        match Self::entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}
