//! Markdown export (one note, or everything as a zip) and import (Markdown and text files, or
//! whole folders). Exports are plain, unencrypted files: the UI warns about that.
//!
//! An exported note is its Markdown with a small front matter block, which import reads back:
//!
//! ```text
//! ---
//! created: 2026-07-14T10:22:00Z
//! updated: 2026-07-14T10:30:00Z
//! tags: [family, zoo]
//! pinned: true
//! ---
//! Today I went to the zoo
//! ```

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use chrono::{DateTime, NaiveDate, NaiveDateTime, SecondsFormat, Utc};

use crate::notes::{ListFilter, Note, Store};
use crate::{Error, Millis, tags};

/// Files bigger than this are not imported.
pub const IMPORT_MAX_BYTES: u64 = 10 * 1024 * 1024;
const IMPORT_EXTENSIONS: [&str; 3] = ["md", "markdown", "txt"];

#[derive(Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub imported: usize,
    /// Files that were not imported, with the reason.
    pub skipped: Vec<(PathBuf, String)>,
}

/// A note as Markdown with front matter.
pub fn to_markdown(note: &Note) -> String {
    let mut out = String::from("---\n");
    out.push_str(&format!("created: {}\n", iso(note.created_at)));
    out.push_str(&format!("updated: {}\n", iso(note.updated_at)));
    if !note.tags.is_empty() {
        let names: Vec<&str> = note.tags.iter().map(|t| t.name.as_str()).collect();
        out.push_str(&format!("tags: [{}]\n", names.join(", ")));
    }
    if note.pinned {
        out.push_str("pinned: true\n");
    }
    out.push_str("---\n");
    out.push_str(&note.body);
    // Always exactly one: import removes exactly one, so the text survives a round trip.
    out.push('\n');
    out
}

fn iso(ms: Millis) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .unwrap_or_default()
        .to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// A safe, unique file name for a note: its title without characters that are a problem on
/// any OS, plus " (2)" etc. if taken.
pub fn file_name_for(title: &str, used: &mut HashSet<String>) -> String {
    let mut base: String = title
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches('.')
        .chars()
        .take(80)
        .collect();
    if base.is_empty() {
        base = "Untitled".into();
    }
    // Windows reserves these names whatever the extension.
    let upper = base.to_uppercase();
    if ["CON", "PRN", "AUX", "NUL"].contains(&upper.as_str())
        || ((upper.starts_with("COM") || upper.starts_with("LPT")) && upper.len() == 4)
    {
        base.push('_');
    }
    let mut name = format!("{base}.md");
    let mut n = 2;
    while used.contains(&name.to_lowercase()) {
        name = format!("{base} ({n}).md");
        n += 1;
    }
    used.insert(name.to_lowercase());
    name
}

/// What the front matter of an imported file says.
#[derive(Debug, Default, PartialEq)]
struct FrontMatter {
    created: Option<Millis>,
    updated: Option<Millis>,
    tags: Vec<String>,
    pinned: bool,
}

/// Splits off a leading `---` front matter block. Returns the body without it.
fn split_front_matter(text: &str) -> (FrontMatter, &str) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return (FrontMatter::default(), text);
    };
    let mut fm = FrontMatter::default();
    let mut offset = 0;
    let mut in_tag_list = false;
    for line in rest.split_inclusive('\n') {
        offset += line.len();
        let l = line.trim_end();
        if l == "---" || l == "..." {
            return (fm, &rest[offset..]);
        }
        if in_tag_list && let Some(item) = l.trim_start().strip_prefix("- ") {
            fm.tags
                .extend(tags::clean_name(item.trim_matches(['"', '\''])));
            continue;
        }
        in_tag_list = false;
        let Some((k, v)) = l.split_once(':') else {
            continue;
        };
        let v = v.trim();
        match k.trim().to_lowercase().as_str() {
            "created" | "date" => fm.created = parse_time(v),
            "updated" | "modified" => fm.updated = parse_time(v),
            "pinned" => fm.pinned = v == "true" || v == "yes",
            "tags" => {
                if v.is_empty() {
                    in_tag_list = true;
                } else {
                    fm.tags.extend(
                        v.trim_matches(['[', ']'])
                            .split([',', ' '])
                            .filter_map(|t| tags::clean_name(t.trim().trim_matches(['"', '\'']))),
                    );
                }
            }
            _ => {}
        }
    }
    // No closing line: it wasn't front matter.
    (FrontMatter::default(), text)
}

fn parse_time(v: &str) -> Option<Millis> {
    let v = v.trim_matches(['"', '\'']);
    if let Ok(t) = DateTime::parse_from_rfc3339(v) {
        return Some(t.timestamp_millis());
    }
    for f in [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
    ] {
        if let Ok(t) = NaiveDateTime::parse_from_str(v, f) {
            return Some(t.and_utc().timestamp_millis());
        }
    }
    NaiveDate::parse_from_str(v, "%Y-%m-%d").ok().map(|d| {
        d.and_hms_opt(12, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis()
    })
}

fn file_time(meta: &std::fs::Metadata) -> Option<Millis> {
    let t = meta.created().or_else(|_| meta.modified()).ok()?;
    let d = t.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(d.as_millis() as Millis)
}

impl Store {
    /// One note as `(file name, Markdown)`.
    pub fn export_note(&self, id: &str) -> Result<(String, String)> {
        let note = self.get(id)?.ok_or(Error::NotFound)?;
        Ok((
            file_name_for(&note.title, &mut HashSet::new()),
            to_markdown(&note),
        ))
    }

    /// Writes every note (not the Trash) as Markdown files into a zip. Returns how many.
    pub fn export_all(&self, zip_path: &Path) -> Result<usize> {
        let folder = format!(
            "Burreau export {}",
            DateTime::<Utc>::from_timestamp_millis(self.now())
                .unwrap_or_default()
                .format("%Y-%m-%d")
        );
        let tmp = zip_path.with_extension("zip.part");
        let file =
            std::fs::File::create(&tmp).with_context(|| format!("writing {}", tmp.display()))?;
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let mut used = HashSet::new();
        let mut n = 0;
        for summary in self.list(&ListFilter::default())? {
            let Some(note) = self.get(&summary.id)? else {
                continue;
            };
            let name = file_name_for(&note.title, &mut used);
            zip.start_file(format!("{folder}/{name}"), opts)?;
            zip.write_all(to_markdown(&note).as_bytes())?;
            n += 1;
        }
        zip.finish()?.sync_all()?;
        std::fs::rename(&tmp, zip_path)
            .with_context(|| format!("writing {}", zip_path.display()))?;
        Ok(n)
    }

    /// Imports one Markdown text. `fallback_time` is used when the front matter has no dates.
    pub fn import_markdown(&mut self, text: &str, fallback_time: Millis) -> Result<Note> {
        let (fm, body) = split_front_matter(text);
        let body = body.trim_start_matches(['\n', '\r']);
        let body = body
            .strip_suffix("\r\n")
            .or_else(|| body.strip_suffix('\n'))
            .unwrap_or(body);
        let created = fm.created.unwrap_or(fallback_time);
        let updated = fm.updated.unwrap_or(created).max(created);
        let note = self.insert_note(body, created, updated, &fm.tags)?;
        if fm.pinned {
            self.set_pinned(&note.id, true)?;
        }
        Ok(self.get(&note.id)?.ok_or(Error::NotFound)?)
    }

    /// Imports a `.md`, `.markdown` or `.txt` file, or every such file in a folder (and its
    /// subfolders; hidden ones are skipped).
    pub fn import_path(&mut self, path: &Path) -> Result<ImportReport> {
        let meta =
            std::fs::metadata(path).with_context(|| format!("reading {}", path.display()))?;
        let mut report = ImportReport::default();
        if meta.is_dir() {
            self.import_dir(path, &mut report)?;
        } else {
            self.import_file(path, &mut report);
        }
        Ok(report)
    }

    fn import_dir(&mut self, dir: &Path, report: &mut ImportReport) -> Result<()> {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .with_context(|| format!("reading {}", dir.display()))?
            .filter_map(|e| e.ok())
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            // Don't follow links: they can loop or lead out of the chosen folder.
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                self.import_dir(&path, report)?;
            } else if ft.is_file() {
                let ext = path
                    .extension()
                    .map(|e| e.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if IMPORT_EXTENSIONS.contains(&ext.as_str()) {
                    self.import_file(&path, report);
                }
            }
        }
        Ok(())
    }

    fn import_file(&mut self, path: &Path, report: &mut ImportReport) {
        match self.try_import_file(path) {
            Ok(()) => report.imported += 1,
            Err(e) => report.skipped.push((path.to_owned(), format!("{e:#}"))),
        }
    }

    fn try_import_file(&mut self, path: &Path) -> Result<()> {
        let meta = std::fs::metadata(path)?;
        if meta.len() > IMPORT_MAX_BYTES {
            bail!("larger than {} MB", IMPORT_MAX_BYTES / 1024 / 1024);
        }
        let bytes = std::fs::read(path)?;
        let text = String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("not UTF-8 text"))?;
        if text.trim().is_empty() {
            bail!("empty");
        }
        let fallback = file_time(&meta).unwrap_or_else(|| self.now());
        self.import_markdown(&text, fallback)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;
    use crate::notes::tests::TestStore;

    #[test]
    fn file_names() {
        let mut used = HashSet::new();
        assert_eq!(
            file_name_for("Today: zoo / pandas?", &mut used),
            "Today zoo pandas.md"
        );
        assert_eq!(
            file_name_for("Today: zoo / pandas?", &mut used),
            "Today zoo pandas (2).md"
        );
        assert_eq!(
            file_name_for("today zoo pandas", &mut used),
            "today zoo pandas (3).md",
            "case-insensitive FS"
        );
        assert_eq!(file_name_for("", &mut used), "Untitled.md");
        assert_eq!(file_name_for("...", &mut used), "Untitled (2).md");
        assert_eq!(file_name_for("con", &mut used), "con_.md");
        assert_eq!(
            file_name_for(&"x".repeat(200), &mut used).chars().count(),
            83
        );
    }

    #[test]
    fn front_matter() {
        let (fm, body) = split_front_matter(
            "---\ncreated: 2026-07-14T10:22:00Z\ntags: [family, \"zoo\"]\npinned: true\n---\nHi",
        );
        assert_eq!(body, "Hi");
        assert_eq!(fm.created, Some(1_784_024_520_000));
        assert_eq!(fm.tags, ["family", "zoo"]);
        assert!(fm.pinned);

        let (fm, body) = split_front_matter(
            "---\r\ndate: 2025-03-01\r\ntags:\r\n  - work\r\n  - '#ideas'\r\n---\r\nBody",
        );
        assert_eq!(body, "Body");
        assert_eq!(fm.tags, ["work", "ideas"]);
        assert_eq!(fm.created, Some(1_740_830_400_000));

        // A horizontal rule at the top with no closing line is not front matter.
        let text = "---\nJust a note with a rule";
        assert_eq!(split_front_matter(text), (FrontMatter::default(), text));
    }

    #[test]
    fn export_import_round_trip() {
        let mut a = TestStore::new();
        let n = a
            .store
            .create_note("Today I went to the zoo\nSaw pandas #family")
            .unwrap();
        a.store.add_tag(&n.id, "summer").unwrap();
        a.store.set_pinned(&n.id, true).unwrap();
        a.advance(60_000);
        a.store
            .update_body(&n.id, "Today I went to the zoo\nSaw red pandas #family")
            .unwrap();
        a.store.create_note("Groceries\neggs").unwrap();
        let gone = a.store.create_note("In the trash").unwrap();
        a.store.trash(&gone.id).unwrap();

        let (name, md) = a.store.export_note(&n.id).unwrap();
        assert_eq!(name, "Today I went to the zoo.md");
        assert!(md.starts_with("---\ncreated: 2026-"), "{md}");
        assert!(
            md.contains("tags: [family, summer]\npinned: true\n---\nToday I went"),
            "{md}"
        );

        let mut b = TestStore::new();
        let imported = b.store.import_markdown(&md, 0).unwrap();
        let orig = a.store.get(&n.id).unwrap().unwrap();
        assert_eq!(imported.body, orig.body);
        assert_eq!(imported.created_at / 1000, orig.created_at / 1000);
        assert_eq!(imported.updated_at / 1000, orig.updated_at / 1000);
        assert!(imported.pinned);
        let tags: Vec<_> = imported
            .tags
            .iter()
            .map(|t| (t.name.as_str(), t.inline))
            .collect();
        assert_eq!(tags, [("family", true), ("summer", false)]);

        // Everything as a zip: the Trash is left out.
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("export.zip");
        assert_eq!(a.store.export_all(&zip_path).unwrap(), 2);
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
        let mut names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        names.sort();
        assert!(
            names[0].starts_with("Burreau export 2026-") && names[0].ends_with("/Groceries.md"),
            "{names:?}"
        );
        let mut text = String::new();
        zip.by_name(&names[1])
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert!(text.contains("Saw red pandas"));
    }

    #[test]
    fn import_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(
            root.join("a.md"),
            "---\ncreated: 2025-01-02\n---\n# Alpha\ntext",
        )
        .unwrap();
        std::fs::write(root.join("b.TXT"), "Beta\nplain text").unwrap();
        std::fs::write(root.join("skip.pdf"), "not a note").unwrap();
        std::fs::write(root.join("empty.md"), "  \n").unwrap();
        std::fs::write(root.join("binary.md"), [0xff, 0xfe, 0x00]).unwrap();
        std::fs::create_dir(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/c.markdown"), "Gamma").unwrap();
        std::fs::create_dir(root.join(".hidden")).unwrap();
        std::fs::write(root.join(".hidden/d.md"), "Delta").unwrap();

        let mut t = TestStore::new();
        let report = t.store.import_path(root).unwrap();
        assert_eq!(report.imported, 3);
        let mut reasons: Vec<String> = report
            .skipped
            .iter()
            .map(|(p, r)| format!("{}: {r}", p.file_name().unwrap().to_string_lossy()))
            .collect();
        reasons.sort();
        assert_eq!(reasons, ["binary.md: not UTF-8 text", "empty.md: empty"]);

        let mut titles: Vec<String> = t
            .store
            .list(&ListFilter::default())
            .unwrap()
            .into_iter()
            .map(|n| n.title)
            .collect();
        titles.sort();
        assert_eq!(titles, ["Alpha", "Beta", "Gamma"]);
        let alpha = t
            .store
            .search(&crate::SearchQuery {
                text: "alpha".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(iso(alpha[0].note.created_at), "2025-01-02T12:00:00Z");

        // A single file works too.
        assert_eq!(
            t.store.import_path(&root.join("b.TXT")).unwrap().imported,
            1
        );
    }
}
