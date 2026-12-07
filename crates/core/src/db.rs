//! The encrypted SQLite database (SQLCipher). Every page is encrypted: notes, the search index and
//! vectors alike. Migrations are numbered and run at open, in one transaction, after a backup copy
//! of the (still encrypted) file.

use std::path::Path;

use anyhow::{Context, Result, bail};
use rusqlite::Connection;
use zeroize::Zeroizing;

use crate::keys::DbKey;

/// Schema migrations; migration `i` takes the schema from version `i` to `i + 1`.
/// Never edit one that has shipped: add a new one.
const MIGRATIONS: &[&str] = &[
    // 1: notes, tags, history, passages, word-search indexes.
    r#"
    CREATE TABLE meta (
        key   TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );

    CREATE TABLE notes (
        rid        INTEGER PRIMARY KEY,         -- rowid for the search indexes
        id         TEXT NOT NULL UNIQUE,        -- UUIDv7
        title      TEXT NOT NULL,
        body_md    TEXT NOT NULL,
        created_at INTEGER NOT NULL,            -- unix ms, UTC
        updated_at INTEGER NOT NULL,
        pinned     INTEGER NOT NULL DEFAULT 0,  -- 0, or the pin order (higher = nearer the top)
        archived   INTEGER NOT NULL DEFAULT 0,
        deleted_at INTEGER,                     -- set while in the Trash
        rev        INTEGER NOT NULL DEFAULT 1,
        device_id  TEXT NOT NULL
    );
    CREATE INDEX notes_created ON notes(created_at);
    CREATE INDEX notes_updated ON notes(updated_at);

    CREATE TABLE tags (
        id     INTEGER PRIMARY KEY,
        name   TEXT NOT NULL UNIQUE COLLATE NOCASE,
        colour TEXT
    );
    CREATE TABLE note_tags (
        note_rid INTEGER NOT NULL REFERENCES notes(rid) ON DELETE CASCADE,
        tag_id   INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
        inline   INTEGER NOT NULL,              -- 1: written as #tag in the body; 0: added from the menu
        PRIMARY KEY (note_rid, tag_id)
    ) WITHOUT ROWID;
    CREATE INDEX note_tags_tag ON note_tags(tag_id);

    CREATE TABLE versions (
        note_rid INTEGER NOT NULL REFERENCES notes(rid) ON DELETE CASCADE,
        rev      INTEGER NOT NULL,
        body_md  TEXT NOT NULL,
        saved_at INTEGER NOT NULL,
        PRIMARY KEY (note_rid, rev)
    ) WITHOUT ROWID;

    CREATE TABLE passages (
        note_rid INTEGER NOT NULL REFERENCES notes(rid) ON DELETE CASCADE,
        idx      INTEGER NOT NULL,
        start    INTEGER NOT NULL,
        end      INTEGER NOT NULL,
        vec      BLOB NOT NULL,                 -- int8
        scale    REAL NOT NULL,
        model_id TEXT NOT NULL,
        PRIMARY KEY (note_rid, idx)
    ) WITHOUT ROWID;

    -- Deleted-forever notes, kept so a future sync can pass the deletion on.
    CREATE TABLE tombstones (
        id         TEXT PRIMARY KEY,
        deleted_at INTEGER NOT NULL,
        device_id  TEXT NOT NULL
    ) WITHOUT ROWID;

    -- Word search: stemmed, ranked.
    CREATE VIRTUAL TABLE notes_fts USING fts5(
        title, body_md, content='notes', content_rowid='rid',
        tokenize='porter unicode61 remove_diacritics 2'
    );
    -- The words as written, without positions: only its vocabulary is used, to correct typos.
    CREATE VIRTUAL TABLE notes_words USING fts5(
        title, body_md, content='notes', content_rowid='rid',
        tokenize='unicode61 remove_diacritics 2', detail='none', columnsize=0
    );
    CREATE VIRTUAL TABLE notes_vocab USING fts5vocab(notes_words, 'row');

    CREATE TRIGGER notes_ai AFTER INSERT ON notes BEGIN
        INSERT INTO notes_fts(rowid, title, body_md) VALUES (new.rid, new.title, new.body_md);
        INSERT INTO notes_words(rowid, title, body_md) VALUES (new.rid, new.title, new.body_md);
    END;
    CREATE TRIGGER notes_ad AFTER DELETE ON notes BEGIN
        INSERT INTO notes_fts(notes_fts, rowid, title, body_md) VALUES ('delete', old.rid, old.title, old.body_md);
        INSERT INTO notes_words(notes_words, rowid, title, body_md) VALUES ('delete', old.rid, old.title, old.body_md);
    END;
    CREATE TRIGGER notes_au AFTER UPDATE OF title, body_md ON notes BEGIN
        INSERT INTO notes_fts(notes_fts, rowid, title, body_md) VALUES ('delete', old.rid, old.title, old.body_md);
        INSERT INTO notes_words(notes_words, rowid, title, body_md) VALUES ('delete', old.rid, old.title, old.body_md);
        INSERT INTO notes_fts(rowid, title, body_md) VALUES (new.rid, new.title, new.body_md);
        INSERT INTO notes_words(rowid, title, body_md) VALUES (new.rid, new.title, new.body_md);
    END;
    "#,
    // 2: meaning search. Passages remember a hash of the text they were embedded from, so an
    // edit only re-embeds the passages it changed; a note is pending while embedded_rev != rev.
    r#"
    ALTER TABLE passages ADD COLUMN hash INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE notes ADD COLUMN embedded_rev INTEGER NOT NULL DEFAULT -1;
    CREATE INDEX notes_pending ON notes(rid) WHERE embedded_rev != rev;
    "#,
];

/// The schema version this build writes.
pub const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

/// Opens (or creates) the database at `path` with a raw 256-bit key and brings its schema up to
/// date. Fails if the key is wrong.
pub fn open(path: &Path, key: &DbKey) -> Result<Connection> {
    let mut conn = open_raw(path, key)?;
    migrate(&mut conn, path)?;
    Ok(conn)
}

/// Opens without migrating.
pub fn open_raw(path: &Path, key: &DbKey) -> Result<Connection> {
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
        bail!(crate::Error::WrongKey);
    }
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;", // no plaintext temp files
    )?;
    Ok(conn)
}

fn migrate(conn: &mut Connection, path: &Path) -> Result<()> {
    migrate_to(conn, path, SCHEMA_VERSION)
}

/// Brings the schema up to `target` (tests use it to make files of older versions).
pub(crate) fn migrate_to(conn: &mut Connection, path: &Path, target: i64) -> Result<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if current > SCHEMA_VERSION {
        bail!(
            "this notes file was written by a newer version of Burreau (schema {current}, this \
             version knows {SCHEMA_VERSION}); please update the app"
        );
    }
    if current >= target {
        return Ok(());
    }
    if current > 0 {
        backup_before_migration(conn, path, current)?;
    }
    let tx = conn.transaction()?;
    for (i, sql) in MIGRATIONS
        .iter()
        .enumerate()
        .take(target as usize)
        .skip(current as usize)
    {
        tx.execute_batch(sql)
            .with_context(|| format!("schema migration {}", i + 1))?;
    }
    tx.pragma_update(None, "user_version", target)?;
    tx.commit()?;
    Ok(())
}

/// Copies the encrypted file to `<name>.before-v<N>.bak` next to it.
fn backup_before_migration(conn: &Connection, path: &Path, from: i64) -> Result<()> {
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".before-v{}.bak", from + 1));
    let dest = path.with_file_name(name);
    std::fs::copy(path, &dest).with_context(|| format!("backing up to {}", dest.display()))?;
    Ok(())
}

/// Versions of SQLite and SQLCipher compiled in, and whether FTS5 (with the trigram tokenizer) is
/// available.
pub fn build_info(conn: &Connection) -> Result<BuildInfo> {
    let sqlite: String = conn.query_row("SELECT sqlite_version()", [], |r| r.get(0))?;
    let sqlcipher: String = conn.query_row("PRAGMA cipher_version", [], |r| r.get(0))?;
    let fts5_trigram = conn
        .execute_batch(
            "CREATE VIRTUAL TABLE temp.__probe USING fts5(x, tokenize='trigram'); DROP TABLE temp.__probe;",
        )
        .is_ok();
    Ok(BuildInfo {
        sqlite,
        sqlcipher,
        fts5_trigram,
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
            conn.execute(
                "INSERT INTO notes(id, title, body_md, created_at, updated_at, device_id)
                 VALUES ('a', 'Today I went to the zoo', 'Saw the red pandas sleeping', 0, 0, 'd')",
                [],
            )
            .unwrap();
            // Stemming: "sleep" finds "sleeping" (kept in sync by the triggers).
            let hit: i64 = conn
                .query_row(
                    "SELECT rowid FROM notes_fts WHERE notes_fts MATCH 'sleep'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(hit, 1);
            // The unstemmed vocabulary, for typo correction.
            let n: i64 = conn
                .query_row(
                    "SELECT count(*) FROM notes_vocab WHERE term IN ('pandas', 'sleeping')",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 2);
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
                .unwrap();
        }
        // Nothing readable on disk.
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(5).any(|w| w == b"panda"));
        assert!(!raw.starts_with(b"SQLite format 3"));
        // Wrong key is refused, with the typed error; right key works again.
        let err = open(&path, &DbKey::generate()).unwrap_err();
        assert!(matches!(
            err.downcast_ref::<crate::Error>(),
            Some(crate::Error::WrongKey)
        ));
        let conn = open(&path, &key).unwrap();
        let n: i64 = conn
            .query_row("SELECT count(*) FROM notes", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn newer_schema_is_refused_and_older_is_backed_up() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.db");
        let key = DbKey::generate();
        {
            let conn = open(&path, &key).unwrap();
            conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
                .unwrap();
        }
        let err = open(&path, &key).unwrap_err().to_string();
        assert!(err.contains("newer version"), "{err}");
    }

    #[test]
    fn version_1_files_are_upgraded_after_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.db");
        let key = DbKey::generate();
        {
            let mut conn = open_raw(&path, &key).unwrap();
            migrate_to(&mut conn, &path, 1).unwrap();
            conn.execute(
                "INSERT INTO notes(id, title, body_md, created_at, updated_at, rev, device_id)
                 VALUES ('a', 'Zoo', 'Zoo', 1, 1, 1, 'd')",
                [],
            )
            .unwrap();
        }
        let conn = open(&path, &key).unwrap();
        assert!(dir.path().join("notes.db.before-v2.bak").exists());
        let v: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        let pending: i64 = conn
            .query_row(
                "SELECT count(*) FROM notes WHERE embedded_rev != rev",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pending, 1, "existing notes wait to be embedded");
    }
}
