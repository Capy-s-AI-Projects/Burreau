//! The encrypted SQLite database (SQLCipher). Every page is encrypted: notes, the search index and
//! vectors alike.

use std::path::Path;

use anyhow::{Context, Result, bail};
use rusqlite::Connection;
use zeroize::Zeroizing;

use crate::keys::DbKey;

/// Opens (or creates) the database at `path` with a raw 256-bit key. Fails if the key is wrong.
pub fn open(path: &Path, key: &DbKey) -> Result<Connection> {
    let conn = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
    // A raw key skips SQLCipher's own key derivation: the key is already random.
    let pragma = Zeroizing::new(format!(
        "PRAGMA key = \"x'{}'\";",
        hex::encode(key.as_bytes())
    ));
    conn.execute_batch(&pragma)?;
    // Reading the schema is the first point where a wrong key shows up.
    if conn
        .query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        })
        .is_err()
    {
        bail!("the database key is wrong or the file is damaged");
    }
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;", // no plaintext temp files
    )?;
    Ok(conn)
}

/// Versions of SQLite and SQLCipher compiled in, and whether FTS5 (with the trigram tokenizer) is
/// available.
pub fn build_info(conn: &Connection) -> Result<BuildInfo> {
    let sqlite: String = conn.query_row("SELECT sqlite_version()", [], |r| r.get(0))?;
    let sqlcipher: String = conn.query_row("PRAGMA cipher_version", [], |r| r.get(0))?;
    let fts5 = conn
        .execute_batch("CREATE VIRTUAL TABLE temp.__probe USING fts5(x, tokenize='trigram'); DROP TABLE temp.__probe;")
        .is_ok();
    Ok(BuildInfo {
        sqlite,
        sqlcipher,
        fts5_trigram: fts5,
    })
}

#[derive(Debug)]
pub struct BuildInfo {
    pub sqlite: String,
    pub sqlcipher: String,
    pub fts5_trigram: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_round_trip_with_fts5() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.db");
        let key = DbKey::generate();
        {
            let conn = open(&path, &key).unwrap();
            let info = build_info(&conn).unwrap();
            assert!(info.fts5_trigram, "{info:?}");
            conn.execute_batch(
                "CREATE TABLE notes(id INTEGER PRIMARY KEY, title TEXT, body TEXT);
                 CREATE VIRTUAL TABLE notes_fts USING fts5(title, body, content='notes', content_rowid='id',
                     tokenize='porter unicode61');
                 CREATE VIRTUAL TABLE notes_tri USING fts5(title, body, content='notes', content_rowid='id',
                     tokenize='trigram');
                 INSERT INTO notes(id, title, body) VALUES (1, 'Today I went to the zoo', 'Saw the red pandas sleeping');
                 INSERT INTO notes_fts(rowid, title, body) SELECT id, title, body FROM notes;
                 INSERT INTO notes_tri(rowid, title, body) SELECT id, title, body FROM notes;
                 PRAGMA wal_checkpoint(TRUNCATE);",
            )
            .unwrap();
            // Stemming: "sleep" finds "sleeping".
            let hit: i64 = conn
                .query_row(
                    "SELECT rowid FROM notes_fts WHERE notes_fts MATCH 'sleep'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(hit, 1);
            // Trigram: substring match for typo tolerance.
            let hit: i64 = conn
                .query_row(
                    "SELECT rowid FROM notes_tri WHERE notes_tri MATCH 'pand'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(hit, 1);
        }
        // Nothing readable on disk.
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(5).any(|w| w == b"panda"));
        assert!(!raw.starts_with(b"SQLite format 3"));
        // Wrong key is refused; right key works again.
        assert!(open(&path, &DbKey::generate()).is_err());
        let conn = open(&path, &key).unwrap();
        let n: i64 = conn
            .query_row("SELECT count(*) FROM notes", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }
}
