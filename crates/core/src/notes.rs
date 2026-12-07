//! Notes: create, edit, Trash, pins, and version history.

use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::keys::DbKey;
use crate::tags::{self, TagRef};
use crate::text::{preview_of, title_of};
use crate::{Error, Millis, db};

const HOUR: Millis = 3_600_000;
const DAY: Millis = 24 * HOUR;

/// How long notes stay in the Trash.
pub const TRASH_DAYS: i64 = 30;
/// Saves within the same window of this length share one history entry (the last one wins).
pub const VERSION_WINDOW: Millis = 5 * 60_000;
/// Characters of body text shown under a title in the list.
pub const PREVIEW_CHARS: usize = 160;

/// The open, unlocked notes database.
pub struct Store {
    pub(crate) conn: Connection,
    device_id: String,
    clock: Box<dyn Fn() -> Millis + Send>,
    /// Passage vectors in memory, loaded by the first meaning search.
    pub(crate) vectors: Option<crate::meaning::VecIndex>,
}

/// A whole note.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    pub title: String,
    pub body: String,
    pub created_at: Millis,
    pub updated_at: Millis,
    pub pinned: bool,
    pub deleted_at: Option<Millis>,
    pub rev: i64,
    pub tags: Vec<TagRef>,
}

/// A note as shown in the list.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteSummary {
    pub id: String,
    pub title: String,
    pub preview: String,
    pub created_at: Millis,
    pub updated_at: Millis,
    pub pinned: bool,
    pub deleted_at: Option<Millis>,
    pub tags: Vec<TagRef>,
}

/// One entry in a note's history.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    pub rev: i64,
    pub saved_at: Millis,
    pub title: String,
    pub chars: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DateField {
    #[default]
    Created,
    Updated,
}

/// A date filter: `start <= t < end`, either side open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DateRange {
    pub start: Option<Millis>,
    pub end: Option<Millis>,
    pub field: DateField,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ListFilter {
    /// Notes must have all of these tags.
    pub tags: Vec<String>,
    pub range: Option<DateRange>,
    /// List the Trash instead of the notes.
    pub trash: bool,
    pub limit: Option<usize>,
    pub offset: usize,
}

const SUMMARY_COLS: &str =
    "n.rid, n.id, n.title, n.body_md, n.created_at, n.updated_at, n.pinned, n.deleted_at";

impl Store {
    /// Opens the database at `path`, creating and migrating it as needed.
    pub fn open(path: &Path, key: &DbKey) -> Result<Self> {
        let conn = db::open(path, key)?;
        let device_id = match get_meta(&conn, "device_id")? {
            Some(id) => id,
            None => {
                let id = uuid::Uuid::now_v7().to_string();
                set_meta(&conn, "device_id", &id)?;
                set_meta(&conn, "created_with_version", env!("CARGO_PKG_VERSION"))?;
                id
            }
        };
        Ok(Self {
            conn,
            device_id,
            clock: Box::new(crate::now_ms),
            vectors: None,
        })
    }

    /// Replaces the clock (tests, imports).
    pub fn with_clock(mut self, clock: impl Fn() -> Millis + Send + 'static) -> Self {
        self.clock = Box::new(clock);
        self
    }

    pub(crate) fn now(&self) -> Millis {
        (self.clock)()
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub(crate) fn rid(&self, id: &str) -> Result<i64> {
        self.conn
            .query_row("SELECT rid FROM notes WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::NotFound.into())
    }

    // ---- create and edit ------------------------------------------------------------------

    /// Creates a note. The title is its first line.
    pub fn create_note(&mut self, body: &str) -> Result<Note> {
        let now = self.now();
        self.insert_note(body, now, now, &[])
    }

    /// Inserts a note with explicit times and extra (non-inline) tags: imports use this.
    pub(crate) fn insert_note(
        &mut self,
        body: &str,
        created_at: Millis,
        updated_at: Millis,
        extra_tags: &[String],
    ) -> Result<Note> {
        let id = uuid::Uuid::now_v7().to_string();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO notes(id, title, body_md, created_at, updated_at, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id,
                title_of(body),
                body,
                created_at,
                updated_at,
                self.device_id
            ],
        )?;
        let rid = tx.last_insert_rowid();
        tags::sync_inline(&tx, rid, body)?;
        for t in extra_tags {
            tags::attach(&tx, rid, t, false)?;
        }
        tx.commit()?;
        self.get(&id)?.ok_or_else(|| Error::NotFound.into())
    }

    /// Replaces a note's text (autosave). Does nothing if the text is unchanged.
    pub fn update_body(&mut self, id: &str, body: &str) -> Result<Note> {
        self.write_body(id, body, true)
    }

    /// History keeps the last text of each [`VERSION_WINDOW`]: the text being replaced goes into
    /// it only if it was saved in an earlier window. With `coalesce` off (restoring a version) it
    /// always goes in. The current text lives in `notes` only, never twice.
    fn write_body(&mut self, id: &str, body: &str, coalesce: bool) -> Result<Note> {
        let now = self.now();
        let rid = self.rid(id)?;
        let tx = self.conn.transaction()?;
        let (old, rev, old_at): (String, i64, Millis) = tx.query_row(
            "SELECT body_md, rev, updated_at FROM notes WHERE rid = ?1",
            [rid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if old != body {
            if !coalesce || old_at / VERSION_WINDOW != now / VERSION_WINDOW {
                tx.execute(
                    "INSERT OR REPLACE INTO versions(note_rid, rev, body_md, saved_at) VALUES (?1, ?2, ?3, ?4)",
                    params![rid, rev, old, old_at],
                )?;
            }
            tx.execute(
                "UPDATE notes SET title = ?2, body_md = ?3, updated_at = ?4, rev = ?5, device_id = ?6
                 WHERE rid = ?1",
                params![rid, title_of(body), body, now, rev + 1, self.device_id],
            )?;
            tags::sync_inline(&tx, rid, body)?;
        }
        tx.commit()?;
        self.get(id)?.ok_or_else(|| Error::NotFound.into())
    }

    /// Records a change that isn't the text (pin, tags, Trash) for a future sync.
    pub(crate) fn touch(&self, rid: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE notes SET rev = rev + 1, device_id = ?2 WHERE rid = ?1",
            params![rid, self.device_id],
        )?;
        Ok(())
    }

    // ---- read -------------------------------------------------------------------------------

    pub fn get(&self, id: &str) -> Result<Option<Note>> {
        let row = self
            .conn
            .query_row(
                "SELECT rid, id, title, body_md, created_at, updated_at, pinned, deleted_at, rev
                 FROM notes WHERE id = ?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        Note {
                            id: r.get(1)?,
                            title: r.get(2)?,
                            body: r.get(3)?,
                            created_at: r.get(4)?,
                            updated_at: r.get(5)?,
                            pinned: r.get::<_, i64>(6)? > 0,
                            deleted_at: r.get(7)?,
                            rev: r.get(8)?,
                            tags: Vec::new(),
                        },
                    ))
                },
            )
            .optional()?;
        let Some((rid, mut note)) = row else {
            return Ok(None);
        };
        note.tags = tags::of_note(&self.conn, rid)?;
        Ok(Some(note))
    }

    /// Pinned notes first (in pin order), then the rest, most recently edited first.
    pub fn list(&self, filter: &ListFilter) -> Result<Vec<NoteSummary>> {
        let mut sql = format!("SELECT {SUMMARY_COLS} FROM notes n WHERE ");
        let mut args: Vec<rusqlite::types::Value> = Vec::new();
        sql.push_str(if filter.trash {
            "n.deleted_at IS NOT NULL"
        } else {
            "n.deleted_at IS NULL"
        });
        push_filters(&mut sql, &mut args, &filter.tags, filter.range.as_ref());
        if filter.trash {
            sql.push_str(" ORDER BY n.deleted_at DESC");
        } else {
            sql.push_str(" ORDER BY n.pinned DESC, n.updated_at DESC, n.rid DESC");
        }
        sql.push_str(&format!(
            " LIMIT {} OFFSET {}",
            filter.limit.map_or(-1, |l| l as i64),
            filter.offset
        ));
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args), |r| summary_from_row(r, 0))?;
        let mut out = Vec::new();
        for row in rows {
            let (rid, mut s) = row?;
            s.tags = tags::of_note(&self.conn, rid)?;
            out.push(s);
        }
        Ok(out)
    }

    /// Number of notes (not in the Trash).
    pub fn count(&self) -> Result<usize> {
        Ok(self.conn.query_row(
            "SELECT count(*) FROM notes WHERE deleted_at IS NULL",
            [],
            |r| r.get::<_, i64>(0),
        )? as usize)
    }

    pub fn trash_count(&self) -> Result<usize> {
        Ok(self.conn.query_row(
            "SELECT count(*) FROM notes WHERE deleted_at IS NOT NULL",
            [],
            |r| r.get::<_, i64>(0),
        )? as usize)
    }

    // ---- pins -------------------------------------------------------------------------------

    /// Pins a note to the top of the pinned group, or unpins it.
    pub fn set_pinned(&mut self, id: &str, pinned: bool) -> Result<()> {
        let rid = self.rid(id)?;
        let value: i64 = if pinned {
            self.conn
                .query_row("SELECT coalesce(max(pinned), 0) + 1 FROM notes", [], |r| {
                    r.get(0)
                })?
        } else {
            0
        };
        self.conn.execute(
            "UPDATE notes SET pinned = ?2 WHERE rid = ?1",
            params![rid, value],
        )?;
        self.touch(rid)
    }

    /// Sets the order of pinned notes, top first (after a drag). Notes not listed are unpinned.
    pub fn reorder_pins(&mut self, ids_top_first: &[&str]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE notes SET pinned = 0 WHERE pinned > 0", [])?;
        let n = ids_top_first.len() as i64;
        for (i, id) in ids_top_first.iter().enumerate() {
            let changed = tx.execute(
                "UPDATE notes SET pinned = ?2 WHERE id = ?1",
                params![id, n - i as i64],
            )?;
            if changed == 0 {
                return Err(Error::NotFound.into());
            }
        }
        tx.commit()?;
        Ok(())
    }

    // ---- Trash ------------------------------------------------------------------------------

    /// Moves a note to the Trash. It stays there for [`TRASH_DAYS`].
    pub fn trash(&mut self, id: &str) -> Result<()> {
        let rid = self.rid(id)?;
        self.conn.execute(
            "UPDATE notes SET deleted_at = ?2, pinned = 0 WHERE rid = ?1 AND deleted_at IS NULL",
            params![rid, self.now()],
        )?;
        self.touch(rid)
    }

    /// Brings a note back from the Trash.
    pub fn restore(&mut self, id: &str) -> Result<()> {
        let rid = self.rid(id)?;
        self.conn
            .execute("UPDATE notes SET deleted_at = NULL WHERE rid = ?1", [rid])?;
        self.touch(rid)
    }

    /// Notes per local day in `[start, end)` by created or edited date, for the calendar:
    /// ("2026-12-06", 3) pairs, days without notes left out. Notes in the Trash don't count.
    pub fn day_counts(
        &self,
        field: DateField,
        start: Millis,
        end: Millis,
    ) -> Result<Vec<(String, u32)>> {
        let col = match field {
            DateField::Created => "created_at",
            DateField::Updated => "updated_at",
        };
        let mut stmt = self.conn.prepare(&format!(
            "SELECT date({col} / 1000, 'unixepoch', 'localtime') AS day, count(*) FROM notes
             WHERE deleted_at IS NULL AND {col} >= ?1 AND {col} < ?2 GROUP BY day ORDER BY day"
        ))?;
        let rows = stmt.query_map([start, end], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Deletes a note and its history for good, leaving a tombstone for a future sync.
    pub fn delete_forever(&mut self, id: &str) -> Result<()> {
        let rid = self.rid(id)?;
        let now = self.now();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO tombstones(id, deleted_at, device_id) VALUES (?1, ?2, ?3)",
            params![id, now, self.device_id],
        )?;
        tx.execute("DELETE FROM notes WHERE rid = ?1", [rid])?;
        tags::delete_unused(&tx)?;
        tx.commit()?;
        self.forget_vectors(rid);
        Ok(())
    }

    /// Deletes everything in the Trash for good. Returns how many notes went.
    pub fn empty_trash(&mut self) -> Result<usize> {
        self.purge_trash_before(Millis::MAX)
    }

    /// Deletes notes that have been in the Trash longer than [`TRASH_DAYS`].
    pub fn purge_old_trash(&mut self) -> Result<usize> {
        let cutoff = self.now() - TRASH_DAYS * DAY;
        self.purge_trash_before(cutoff)
    }

    fn purge_trash_before(&mut self, cutoff: Millis) -> Result<usize> {
        let ids: Vec<String> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id FROM notes WHERE deleted_at IS NOT NULL AND deleted_at < ?1")?;
            stmt.query_map([cutoff], |r| r.get(0))?
                .collect::<Result<_, _>>()?
        };
        for id in &ids {
            self.delete_forever(id)?;
        }
        Ok(ids.len())
    }

    // ---- history ----------------------------------------------------------------------------

    /// A note's saved versions, newest first. The first is the current text.
    pub fn versions(&self, id: &str) -> Result<Vec<VersionInfo>> {
        let rid = self.rid(id)?;
        let mut stmt = self.conn.prepare(
            "SELECT 0 AS past, rev, updated_at, body_md FROM notes WHERE rid = ?1
             UNION ALL
             SELECT 1, rev, saved_at, body_md FROM versions WHERE note_rid = ?1
             ORDER BY past, rev DESC",
        )?;
        let rows = stmt.query_map([rid], |r| {
            let body: String = r.get(3)?;
            Ok(VersionInfo {
                rev: r.get(1)?,
                saved_at: r.get(2)?,
                title: title_of(&body),
                chars: body.chars().count(),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn version_body(&self, id: &str, rev: i64) -> Result<String> {
        let rid = self.rid(id)?;
        if let Some(body) = self
            .conn
            .query_row(
                "SELECT body_md FROM notes WHERE rid = ?1 AND rev = ?2",
                params![rid, rev],
                |r| r.get(0),
            )
            .optional()?
        {
            return Ok(body);
        }
        self.conn
            .query_row(
                "SELECT body_md FROM versions WHERE note_rid = ?1 AND rev = ?2",
                params![rid, rev],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| Error::NotFound.into())
    }

    /// Makes an earlier version the current text. The text it replaces stays in the history.
    pub fn restore_version(&mut self, id: &str, rev: i64) -> Result<Note> {
        let body = self.version_body(id, rev)?;
        self.write_body(id, &body, false)
    }

    /// Thins old history: everything from the last day, the last version of each hour for a
    /// week, then the last of each day. The current text is never touched.
    pub fn thin_versions(&mut self) -> Result<usize> {
        let now = self.now();
        let tx = self.conn.transaction()?;
        let deleted = tx.execute(
            "DELETE FROM versions WHERE (note_rid, rev) IN (
                SELECT note_rid, rev FROM (
                    SELECT note_rid, rev,
                           row_number() OVER (
                               PARTITION BY note_rid,
                                   CASE WHEN ?1 - saved_at < ?2 THEN 'all:' || rev
                                        WHEN ?1 - saved_at < ?3 THEN 'h:' || (saved_at / ?4)
                                        ELSE 'd:' || (saved_at / ?5) END
                               ORDER BY rev DESC) AS nth
                    FROM versions)
                WHERE nth > 1)",
            params![now, DAY, 7 * DAY, HOUR, DAY],
        )?;
        tx.commit()?;
        Ok(deleted)
    }
}

/// Appends tag and date conditions on `notes n`.
pub(crate) fn push_filters(
    sql: &mut String,
    args: &mut Vec<rusqlite::types::Value>,
    tags: &[String],
    range: Option<&DateRange>,
) {
    if !tags.is_empty() {
        let marks = vec!["?"; tags.len()].join(",");
        sql.push_str(&format!(
            " AND n.rid IN (SELECT nt.note_rid FROM note_tags nt JOIN tags t ON t.id = nt.tag_id
               WHERE t.name IN ({marks}) GROUP BY nt.note_rid HAVING count(DISTINCT t.id) = {})",
            tags.len()
        ));
        args.extend(tags.iter().map(|t| t.clone().into()));
    }
    if let Some(r) = range {
        let col = match r.field {
            DateField::Created => "n.created_at",
            DateField::Updated => "n.updated_at",
        };
        if let Some(s) = r.start {
            sql.push_str(&format!(" AND {col} >= ?"));
            args.push(s.into());
        }
        if let Some(e) = r.end {
            sql.push_str(&format!(" AND {col} < ?"));
            args.push(e.into());
        }
    }
}

/// Reads [`SUMMARY_COLS`] starting at column `at`; returns the rid too.
pub(crate) fn summary_from_row(r: &Row, at: usize) -> rusqlite::Result<(i64, NoteSummary)> {
    let body: String = r.get(at + 3)?;
    Ok((
        r.get(at)?,
        NoteSummary {
            id: r.get(at + 1)?,
            title: r.get(at + 2)?,
            preview: preview_of(&body, PREVIEW_CHARS),
            created_at: r.get(at + 4)?,
            updated_at: r.get(at + 5)?,
            pinned: r.get::<_, i64>(at + 6)? > 0,
            deleted_at: r.get(at + 7)?,
            tags: Vec::new(),
        },
    ))
}

pub(crate) const SUMMARY_SELECT: &str = SUMMARY_COLS;

fn get_meta(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
        .optional()?)
}

fn set_meta(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )
    .context("writing meta")?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};

    use super::*;

    /// A store in a temp dir with a clock the test controls.
    pub struct TestStore {
        pub store: Store,
        pub clock: Arc<AtomicI64>,
        _dir: tempfile::TempDir,
    }

    impl TestStore {
        pub fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let clock = Arc::new(AtomicI64::new(1_780_000_000_000)); // mid-2026
            let c = clock.clone();
            let store = Store::open(&dir.path().join("t.db"), &DbKey::generate())
                .unwrap()
                .with_clock(move || c.load(Ordering::SeqCst));
            Self {
                store,
                clock,
                _dir: dir,
            }
        }

        pub fn advance(&self, ms: Millis) {
            self.clock.fetch_add(ms, Ordering::SeqCst);
        }
    }

    #[test]
    fn create_edit_and_title() {
        let mut t = TestStore::new();
        let n = t
            .store
            .create_note("Today I went to the zoo\nSaw the red pandas")
            .unwrap();
        assert_eq!(n.title, "Today I went to the zoo");
        assert_eq!(n.rev, 1);
        assert_eq!(n.created_at, n.updated_at);

        t.advance(1000);
        let n2 = t
            .store
            .update_body(&n.id, "# Zoo trip\nSaw the red pandas")
            .unwrap();
        assert_eq!(n2.title, "Zoo trip");
        assert_eq!(n2.rev, 2);
        assert_eq!(n2.created_at, n.created_at);
        assert_eq!(n2.updated_at, n.updated_at + 1000);

        // Unchanged text is not a new revision.
        t.advance(1000);
        let n3 = t
            .store
            .update_body(&n.id, "# Zoo trip\nSaw the red pandas")
            .unwrap();
        assert_eq!(n3.rev, 2);
        assert_eq!(n3.updated_at, n2.updated_at);

        assert!(matches!(
            t.store
                .update_body("nope", "x")
                .unwrap_err()
                .downcast_ref::<Error>(),
            Some(Error::NotFound)
        ));
    }

    #[test]
    fn list_order_pins_and_trash() {
        let mut t = TestStore::new();
        let a = t.store.create_note("A").unwrap();
        t.advance(10);
        let b = t.store.create_note("B").unwrap();
        t.advance(10);
        let c = t.store.create_note("C").unwrap();
        let titles = |s: &Store, f: &ListFilter| {
            s.list(f)
                .unwrap()
                .into_iter()
                .map(|n| n.title)
                .collect::<Vec<_>>()
        };

        assert_eq!(titles(&t.store, &ListFilter::default()), ["C", "B", "A"]);

        t.store.set_pinned(&a.id, true).unwrap();
        t.store.set_pinned(&b.id, true).unwrap(); // pinned later → higher
        assert_eq!(titles(&t.store, &ListFilter::default()), ["B", "A", "C"]);
        t.store.reorder_pins(&[&a.id, &b.id]).unwrap();
        assert_eq!(titles(&t.store, &ListFilter::default()), ["A", "B", "C"]);

        // Editing moves a note up among the unpinned.
        t.advance(10);
        t.store.set_pinned(&a.id, false).unwrap();
        t.store.update_body(&a.id, "A edited").unwrap();
        assert_eq!(
            titles(&t.store, &ListFilter::default()),
            ["B", "A edited", "C"]
        );

        t.store.trash(&b.id).unwrap();
        assert_eq!(titles(&t.store, &ListFilter::default()), ["A edited", "C"]);
        assert_eq!(t.store.trash_count().unwrap(), 1);
        let trash = t
            .store
            .list(&ListFilter {
                trash: true,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(trash[0].title, "B");
        assert!(!trash[0].pinned, "trashing unpins");

        t.store.restore(&b.id).unwrap();
        assert_eq!(t.store.count().unwrap(), 3);

        let page = t
            .store
            .list(&ListFilter {
                limit: Some(1),
                offset: 1,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(page.len(), 1);
        let _ = c;
    }

    #[test]
    fn trash_expires_and_leaves_tombstones() {
        let mut t = TestStore::new();
        let a = t.store.create_note("old").unwrap();
        let b = t.store.create_note("recent").unwrap();
        t.store.trash(&a.id).unwrap();
        t.advance(20 * DAY);
        t.store.trash(&b.id).unwrap();
        t.advance(11 * DAY);
        assert_eq!(t.store.purge_old_trash().unwrap(), 1);
        assert!(t.store.get(&a.id).unwrap().is_none());
        assert!(t.store.get(&b.id).unwrap().is_some());
        let tomb: i64 = t
            .store
            .conn
            .query_row(
                "SELECT count(*) FROM tombstones WHERE id = ?1",
                [&a.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tomb, 1);
        assert_eq!(t.store.empty_trash().unwrap(), 1);
        assert_eq!(t.store.trash_count().unwrap(), 0);
        let versions: i64 = t
            .store
            .conn
            .query_row("SELECT count(*) FROM versions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(versions, 0, "history goes with the note");
    }

    #[test]
    fn history_windows_and_restore() {
        let mut t = TestStore::new();
        let n = t.store.create_note("v1").unwrap();
        t.advance(VERSION_WINDOW); // new window
        t.store.update_body(&n.id, "v2 typing").unwrap();
        t.advance(1000);
        t.store.update_body(&n.id, "v2 typed").unwrap(); // same window: replaces "v2 typing"
        let v = t.store.versions(&n.id).unwrap();
        assert_eq!(
            v.iter().map(|v| v.title.as_str()).collect::<Vec<_>>(),
            ["v2 typed", "v1"]
        );

        let old_rev = v[1].rev;
        t.advance(1000);
        let restored = t.store.restore_version(&n.id, old_rev).unwrap();
        assert_eq!(restored.body, "v1");
        let v = t.store.versions(&n.id).unwrap();
        assert_eq!(
            v.iter().map(|v| v.title.as_str()).collect::<Vec<_>>(),
            ["v1", "v2 typed", "v1"]
        );
        assert_eq!(t.store.version_body(&n.id, v[1].rev).unwrap(), "v2 typed");
    }

    #[test]
    fn history_thinning() {
        let mut t = TestStore::new();
        let n = t.store.create_note("start").unwrap();
        // One save every 10 minutes for 10 days.
        for i in 0..(10 * 24 * 6) {
            t.advance(10 * 60_000);
            t.store.update_body(&n.id, &format!("edit {i}")).unwrap();
        }
        let before = t.store.versions(&n.id).unwrap().len();
        t.store.thin_versions().unwrap();
        let after = t.store.versions(&n.id).unwrap();
        // ~144 from the last day, ~24 per day for the 6 days before, ~1 per day before that.
        assert!(before > 1400, "{before}");
        assert!((280..=320).contains(&after.len()), "{}", after.len());
        assert_eq!(after[0].title, "edit 1439", "newest kept");
        // Idempotent.
        assert_eq!(t.store.thin_versions().unwrap(), 0);
    }

    /// Space per table (dev tool): `cargo test -p burreau-core --release --lib -- --ignored space --nocapture`
    #[test]
    #[ignore]
    fn space_breakdown() {
        let mut t = TestStore::new();
        let mut raw = 0;
        for i in 0..3000 {
            let body = format!(
                "Note {i} about the garden\n\n{}",
                "The red pandas near the harbour were asleep in the afternoon sun today. "
                    .repeat(8)
            );
            raw += body.len();
            t.store.create_note(&body).unwrap();
        }
        t.store
            .conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
        let mut stmt = t
            .store
            .conn
            .prepare("SELECT name, sum(pgsize) FROM dbstat GROUP BY name ORDER BY 2 DESC")
            .unwrap();
        let rows: Vec<(String, i64)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        let total: i64 = rows.iter().map(|r| r.1).sum();
        println!(
            "raw text {:.2} MB, database {:.2} MB ({:.1}×)",
            raw as f64 / 1e6,
            total as f64 / 1e6,
            total as f64 / raw as f64
        );
        for (name, size) in rows.iter().take(12) {
            println!(
                "  {name:<28} {:>7.2} MB  {:>4.1}×",
                *size as f64 / 1e6,
                *size as f64 / raw as f64
            );
        }
    }

    #[test]
    fn date_filter() {
        let mut t = TestStore::new();
        let start = t.store.now();
        t.store.create_note("first").unwrap();
        t.advance(DAY);
        t.store.create_note("second").unwrap();
        let f = ListFilter {
            range: Some(DateRange {
                start: Some(start + 1),
                end: None,
                field: DateField::Created,
            }),
            ..Default::default()
        };
        let got: Vec<_> = t
            .store
            .list(&f)
            .unwrap()
            .into_iter()
            .map(|n| n.title)
            .collect();
        assert_eq!(got, ["second"]);
    }

    #[test]
    fn day_counts_by_local_day() {
        let mut t = TestStore::new();
        let a = t.store.create_note("one").unwrap();
        t.store.create_note("two").unwrap();
        t.advance(2 * DAY);
        t.store.create_note("three").unwrap();
        let trashed = t.store.create_note("four").unwrap();
        t.store.trash(&trashed.id).unwrap();
        let counts = t
            .store
            .day_counts(DateField::Created, 0, Millis::MAX)
            .unwrap();
        assert_eq!(counts.iter().map(|c| c.1).collect::<Vec<_>>(), vec![2, 1]);
        assert!(counts[0].0 < counts[1].0, "{counts:?}");
        assert_eq!(counts[0].0.len(), 10, "YYYY-MM-DD");
        // The window is [start, end).
        let created = t.store.get(&a.id).unwrap().unwrap().created_at;
        assert!(
            t.store
                .day_counts(DateField::Created, 0, created)
                .unwrap()
                .is_empty()
        );
    }
}
