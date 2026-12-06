//! Burreau's core: storage, encryption, search and date parsing. No UI or Tauri dependency, so it
//! can be reused by a mobile app, a CLI or a sync server.

pub mod db;
pub mod embed;
pub mod keys;
