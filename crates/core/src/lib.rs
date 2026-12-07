//! Burreau's core: storage, encryption, search and date parsing. No UI or Tauri dependency, so it
//! can be reused by a mobile app, a CLI or a sync server.

pub mod dates;
pub mod db;
pub mod embed;
pub mod export;
pub mod keys;
mod meaning;
pub mod mesh;
pub mod notes;
pub mod search;
pub mod tags;
pub mod text;
pub mod vault;

pub use dates::{DateMatch, ParsedQuery, parse_query};
pub use export::ImportReport;
pub use mesh::Mesh;
pub use notes::{DateField, DateRange, ListFilter, Note, NoteSummary, Store, VersionInfo};
pub use search::{Hit, MatchKind, SearchQuery};
pub use tags::{TagColour, TagInfo, TagRef};
pub use vault::{Mode, Protection, Unlock, Vault};

/// Errors the UI is expected to tell apart. Everything else is an `anyhow::Error` with context.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the key for these notes is wrong, or the file is damaged")]
    WrongKey,
    #[error("that passphrase is not right")]
    WrongPassphrase,
    #[error("that recovery key is not right")]
    WrongRecoveryKey,
    #[error("the key for these notes is not in the system keychain")]
    KeyMissing,
    #[error("note not found")]
    NotFound,
}

/// Milliseconds since the Unix epoch, UTC. All timestamps in the core use this.
pub type Millis = i64;

pub fn now_ms() -> Millis {
    chrono::Utc::now().timestamp_millis()
}
