//! Tags: `#family` written anywhere in a note, or added from the menu. Each tag can have a colour
//! from a small palette; the UI maps the names to colours that work in both themes.

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};

use crate::notes::Store;

/// The tag colour palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TagColour {
    Red,
    Orange,
    Amber,
    Green,
    Teal,
    Blue,
    Indigo,
    Purple,
    Pink,
    Grey,
}

impl TagColour {
    pub const ALL: [TagColour; 10] = [
        Self::Red,
        Self::Orange,
        Self::Amber,
        Self::Green,
        Self::Teal,
        Self::Blue,
        Self::Indigo,
        Self::Purple,
        Self::Pink,
        Self::Grey,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Amber => "amber",
            Self::Green => "green",
            Self::Teal => "teal",
            Self::Blue => "blue",
            Self::Indigo => "indigo",
            Self::Purple => "purple",
            Self::Pink => "pink",
            Self::Grey => "grey",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.as_str() == s)
    }
}

/// A tag on a note.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagRef {
    pub name: String,
    pub colour: Option<TagColour>,
    /// Written as `#name` in the text (removed by editing the text), as opposed to added from
    /// the menu.
    pub inline: bool,
}

/// A tag with the number of notes that have it (not counting the Trash).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagInfo {
    pub name: String,
    pub colour: Option<TagColour>,
    pub count: usize,
}

/// Longest tag name, in characters.
pub const TAG_MAX: usize = 50;

/// The `#tags` written in a note, in order of first appearance, without duplicates (case is
/// ignored; the first spelling wins). Skips code (fenced and inline), headings (`# Title`),
/// numbers (`#1`), and `#` inside words or URLs.
pub fn parse_inline(body: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut in_fence = false;
    for line in body.lines() {
        if line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let mut in_code = false;
        let mut prev: Option<char> = None;
        let chars: Vec<(usize, char)> = line.char_indices().collect();
        let mut i = 0;
        while i < chars.len() {
            let (_, c) = chars[i];
            if c == '`' {
                in_code = !in_code;
            } else if c == '#'
                && !in_code
                && prev.is_none_or(|p| p.is_whitespace() || "([{,;\"'".contains(p))
            {
                let start = i + 1;
                let mut end = start;
                while end < chars.len() && is_tag_char(chars[end].1) {
                    end += 1;
                }
                // Trailing separators belong to the sentence, not the tag.
                while end > start && matches!(chars[end - 1].1, '-' | '/' | '_') {
                    end -= 1;
                }
                if end > start && chars[start].1.is_alphabetic() {
                    let name: String = chars[start..end]
                        .iter()
                        .map(|&(_, c)| c)
                        .take(TAG_MAX)
                        .collect();
                    if !out.iter().any(|t| t.to_lowercase() == name.to_lowercase()) {
                        out.push(name);
                    }
                    i = end;
                    prev = chars.get(end - 1).map(|&(_, c)| c);
                    continue;
                }
            }
            prev = Some(c);
            i += 1;
        }
    }
    out
}

fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_' | '/')
}

/// Cleans a tag typed in the menu: no leading `#`, no spaces, at most [`TAG_MAX`] characters.
pub fn clean_name(name: &str) -> Option<String> {
    let n: String = name
        .trim()
        .trim_start_matches('#')
        .chars()
        .filter(|c| is_tag_char(*c))
        .take(TAG_MAX)
        .collect();
    n.chars().next().filter(|c| c.is_alphabetic()).map(|_| n)
}

/// Makes the note's inline tags match its text.
pub(crate) fn sync_inline(conn: &Connection, rid: i64, body: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM note_tags WHERE note_rid = ?1 AND inline = 1",
        [rid],
    )?;
    for name in parse_inline(body) {
        attach(conn, rid, &name, true)?;
    }
    delete_unused(conn)?;
    Ok(())
}

/// Adds a tag to a note, creating the tag if it is new.
pub(crate) fn attach(conn: &Connection, rid: i64, name: &str, inline: bool) -> Result<()> {
    conn.execute(
        "INSERT INTO tags(name) VALUES (?1) ON CONFLICT(name) DO NOTHING",
        [name],
    )?;
    conn.execute(
        "INSERT INTO note_tags(note_rid, tag_id, inline)
         SELECT ?1, id, ?3 FROM tags WHERE name = ?2
         ON CONFLICT(note_rid, tag_id) DO UPDATE SET inline = max(inline, excluded.inline)",
        params![rid, name, inline as i64],
    )?;
    Ok(())
}

/// Removes tags no note uses, unless they were given a colour (a deliberate choice to keep).
pub(crate) fn delete_unused(conn: &Connection) -> Result<()> {
    conn.execute(
        "DELETE FROM tags WHERE colour IS NULL AND id NOT IN (SELECT tag_id FROM note_tags)",
        [],
    )?;
    Ok(())
}

pub(crate) fn of_note(conn: &Connection, rid: i64) -> Result<Vec<TagRef>> {
    let mut stmt = conn.prepare_cached(
        "SELECT t.name, t.colour, nt.inline FROM note_tags nt JOIN tags t ON t.id = nt.tag_id
         WHERE nt.note_rid = ?1 ORDER BY t.name COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([rid], |r| {
        Ok(TagRef {
            name: r.get(0)?,
            colour: r
                .get::<_, Option<String>>(1)?
                .as_deref()
                .and_then(TagColour::parse),
            inline: r.get::<_, i64>(2)? != 0,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

impl Store {
    /// All tags, most used first.
    pub fn tags(&self) -> Result<Vec<TagInfo>> {
        let mut stmt = self.conn.prepare(
            "SELECT t.name, t.colour,
                    (SELECT count(*) FROM note_tags nt JOIN notes n ON n.rid = nt.note_rid
                     WHERE nt.tag_id = t.id AND n.deleted_at IS NULL) AS c
             FROM tags t ORDER BY c DESC, t.name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(TagInfo {
                name: r.get(0)?,
                colour: r
                    .get::<_, Option<String>>(1)?
                    .as_deref()
                    .and_then(TagColour::parse),
                count: r.get::<_, i64>(2)? as usize,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Adds a tag from the menu (not written in the text). Returns the cleaned name, or `None` if
    /// nothing usable was given.
    pub fn add_tag(&mut self, note_id: &str, name: &str) -> Result<Option<String>> {
        let Some(name) = clean_name(name) else {
            return Ok(None);
        };
        let rid = self.rid(note_id)?;
        // Reuse an existing tag's spelling.
        let name = self
            .conn
            .query_row("SELECT name FROM tags WHERE name = ?1", [&name], |r| {
                r.get(0)
            })
            .optional()?
            .unwrap_or(name);
        attach(&self.conn, rid, &name, false)?;
        self.touch(rid)?;
        Ok(Some(name))
    }

    /// Removes a tag that was added from the menu. Tags written in the text are removed by
    /// editing the text: for those this returns `false` and changes nothing.
    pub fn remove_tag(&mut self, note_id: &str, name: &str) -> Result<bool> {
        let rid = self.rid(note_id)?;
        let removed = self.conn.execute(
            "DELETE FROM note_tags WHERE note_rid = ?1 AND inline = 0
               AND tag_id = (SELECT id FROM tags WHERE name = ?2)",
            params![rid, name],
        )?;
        if removed > 0 {
            delete_unused(&self.conn)?;
            self.touch(rid)?;
        }
        Ok(removed > 0)
    }

    /// Sets or clears a tag's colour. Creates the tag if needed, so a colour can be picked before
    /// the tag is used.
    pub fn set_tag_colour(&mut self, name: &str, colour: Option<TagColour>) -> Result<()> {
        let Some(name) = clean_name(name) else {
            return Ok(());
        };
        self.conn.execute(
            "INSERT INTO tags(name, colour) VALUES (?1, ?2)
             ON CONFLICT(name) DO UPDATE SET colour = excluded.colour",
            params![name, colour.map(TagColour::as_str)],
        )?;
        delete_unused(&self.conn)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::ListFilter;
    use crate::notes::tests::TestStore;

    #[test]
    fn parsing() {
        let body = "#family trip with #Family and #zoo-day.\n\
                    # Heading\n\
                    see https://x.com/#anchor and issue #12 and a#b\n\
                    `#code` and (#paren) #trailing- #a/b\n\
                    ```\n#fenced\n```\n\
                    #über";
        assert_eq!(
            parse_inline(body),
            ["family", "zoo-day", "paren", "trailing", "a/b", "über"]
        );
        assert_eq!(clean_name("  #Work Stuff "), Some("WorkStuff".into()));
        assert_eq!(clean_name("#1"), None);
        assert_eq!(clean_name(""), None);
    }

    #[test]
    fn inline_and_menu_tags() {
        let mut t = TestStore::new();
        let n = t.store.create_note("Zoo #family #fun").unwrap();
        let names = |n: &crate::Note| {
            n.tags
                .iter()
                .map(|t| (t.name.clone(), t.inline))
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&n), [("family".into(), true), ("fun".into(), true)]);

        assert_eq!(
            t.store.add_tag(&n.id, "#Summer").unwrap(),
            Some("Summer".into())
        );
        assert_eq!(
            t.store.add_tag(&n.id, "FAMILY").unwrap(),
            Some("family".into()),
            "existing spelling"
        );
        let n = t.store.update_body(&n.id, "Zoo #family").unwrap();
        assert_eq!(
            names(&n),
            [("family".into(), true), ("Summer".into(), false)]
        );
        assert!(
            !t.store.tags().unwrap().iter().any(|t| t.name == "fun"),
            "unused tag is gone"
        );

        assert!(
            !t.store.remove_tag(&n.id, "family").unwrap(),
            "inline tags are edited in the text"
        );
        assert!(t.store.remove_tag(&n.id, "Summer").unwrap());
        assert_eq!(
            names(&t.store.get(&n.id).unwrap().unwrap()),
            [("family".into(), true)]
        );
    }

    #[test]
    fn colours_counts_and_filter() {
        let mut t = TestStore::new();
        let a = t.store.create_note("A #family #zoo").unwrap();
        t.store.create_note("B #family").unwrap();
        let c = t.store.create_note("C #zoo").unwrap();
        t.store.trash(&c.id).unwrap();

        t.store
            .set_tag_colour("family", Some(TagColour::Teal))
            .unwrap();
        t.store
            .set_tag_colour("ideas", Some(TagColour::Amber))
            .unwrap(); // not used yet: kept
        let tags = t.store.tags().unwrap();
        assert_eq!(
            tags.iter()
                .map(|t| (t.name.as_str(), t.colour, t.count))
                .collect::<Vec<_>>(),
            [
                ("family", Some(TagColour::Teal), 2),
                ("zoo", None, 1),
                ("ideas", Some(TagColour::Amber), 0)
            ]
        );
        assert_eq!(
            t.store.get(&a.id).unwrap().unwrap().tags[0].colour,
            Some(TagColour::Teal)
        );

        let f = |tags: &[&str]| ListFilter {
            tags: tags.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        let titles = |f: ListFilter| {
            t.store
                .list(&f)
                .unwrap()
                .into_iter()
                .map(|n| n.title)
                .collect::<Vec<_>>()
        };
        assert_eq!(titles(f(&["family"])), ["B #family", "A #family #zoo"]);
        assert_eq!(
            titles(f(&["family", "zoo"])),
            ["A #family #zoo"],
            "tags combine with AND"
        );
        assert_eq!(
            titles(f(&["Family"])),
            ["B #family", "A #family #zoo"],
            "case is ignored"
        );

        t.store.set_tag_colour("ideas", None).unwrap();
        assert!(!t.store.tags().unwrap().iter().any(|t| t.name == "ideas"));
    }
}
