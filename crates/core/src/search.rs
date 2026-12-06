//! Word search: SQLite FTS5 with BM25 ranking, stemming and search-as-you-type prefixes, title
//! matches weighted up. When that finds little, misspelt words are matched against the words the
//! notes actually use ("sanctary" → "sanctuary") and the search runs again. Meaning search joins
//! in M3.

use anyhow::Result;
use rusqlite::types::Value;

use crate::notes::{
    DateRange, ListFilter, NoteSummary, SUMMARY_SELECT, Store, push_filters, summary_from_row,
};
use crate::tags;

/// Marks around matched words in snippets. Control characters, so the UI can highlight them
/// without parsing HTML.
pub const MARK_START: char = '\u{2}';
pub const MARK_END: char = '\u{3}';

/// BM25 weight of the title relative to the body.
const TITLE_WEIGHT: f64 = 4.0;
/// Below this many word matches, typo matches are added.
const TYPO_FALLBACK_BELOW: usize = 3;
/// How alike (Dice coefficient of trigrams, 0–1) a word in the notes must be to a misspelt one.
const TYPO_MIN_SIMILARITY: f64 = 0.5;
/// At most this many corrections are tried per word.
const TYPO_ALTERNATIVES: usize = 5;
/// Words shorter than this are not typo-matched (too few trigrams to tell).
const TYPO_MIN_LEN: usize = 4;
/// Words of context in a snippet.
const SNIPPET_WORDS: usize = 16;

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchQuery {
    pub text: String,
    /// Notes must have all of these tags.
    pub tags: Vec<String>,
    pub range: Option<DateRange>,
    /// Defaults to 50.
    pub limit: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MatchKind {
    /// No search text: the note just passed the filters.
    Filter,
    /// Its words match.
    Words,
    /// Its words match allowing for typos.
    Typo,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub note: NoteSummary,
    /// Text around the match, with [`MARK_START`]/[`MARK_END`] around matched words.
    pub snippet: String,
    /// Higher is better; only comparable within one kind.
    pub score: f64,
    pub kind: MatchKind,
}

/// The words of a query, lowercased (what the FTS tokenizer sees).
pub fn words_of(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// An FTS5 query: every word must appear; the last one may be unfinished (prefix) while typing.
fn fts_query(words: &[String], last_is_prefix: bool) -> String {
    let mut parts: Vec<String> = words.iter().map(|w| format!("\"{w}\"")).collect();
    if last_is_prefix && let Some(last) = parts.last_mut() {
        last.push('*');
    }
    parts.join(" ")
}

fn trigrams(word: &str) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    let mut out: Vec<String> = chars.windows(3).map(|w| w.iter().collect()).collect();
    out.sort();
    out.dedup();
    out
}

impl Store {
    pub fn search(&self, q: &SearchQuery) -> Result<Vec<Hit>> {
        let limit = q.limit.unwrap_or(50);
        let words = words_of(&q.text);
        if words.is_empty() {
            let filter = ListFilter {
                tags: q.tags.clone(),
                range: q.range,
                limit: Some(limit),
                ..Default::default()
            };
            return Ok(self
                .list(&filter)?
                .into_iter()
                .map(|note| Hit {
                    snippet: note.preview.clone(),
                    note,
                    score: 0.0,
                    kind: MatchKind::Filter,
                })
                .collect());
        }
        let last_is_prefix = !q.text.ends_with(char::is_whitespace);
        let mut hits = self.word_hits(&fts_query(&words, last_is_prefix), q, limit)?;
        if hits.len() < TYPO_FALLBACK_BELOW
            && words.iter().any(|w| w.chars().count() >= TYPO_MIN_LEN)
        {
            let seen: Vec<String> = hits.iter().map(|h| h.note.id.clone()).collect();
            let more = self.typo_hits(&words, q, limit)?;
            hits.extend(more.into_iter().filter(|h| !seen.contains(&h.note.id)));
            hits.truncate(limit);
        }
        Ok(hits)
    }

    fn word_hits(&self, fts: &str, q: &SearchQuery, limit: usize) -> Result<Vec<Hit>> {
        let mut sql = format!(
            "SELECT {SUMMARY_SELECT}, bm25(notes_fts, {TITLE_WEIGHT}, 1.0),
                    snippet(notes_fts, 1, char(2), char(3), '…', {SNIPPET_WORDS})
             FROM notes_fts JOIN notes n ON n.rid = notes_fts.rowid
             WHERE notes_fts MATCH ? AND n.deleted_at IS NULL"
        );
        let mut args: Vec<Value> = vec![fts.to_owned().into()];
        push_filters(&mut sql, &mut args, &q.tags, q.range.as_ref());
        sql.push_str(&format!(" ORDER BY 9 LIMIT {limit}"));
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args), |r| {
            let (rid, note) = summary_from_row(r, 0)?;
            Ok((rid, note, r.get::<_, f64>(8)?, r.get::<_, String>(9)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (rid, mut note, bm25, snippet) = row?;
            note.tags = tags::of_note(&self.conn, rid)?;
            out.push(Hit {
                note,
                snippet: one_line(&snippet),
                score: -bm25,
                kind: MatchKind::Words,
            });
        }
        Ok(out)
    }

    /// Corrects each word against the notes' own vocabulary, then runs the word search with the
    /// corrections.
    fn typo_hits(&self, words: &[String], q: &SearchQuery, limit: usize) -> Result<Vec<Hit>> {
        let mut groups = Vec::with_capacity(words.len());
        for w in words {
            let len = w.chars().count();
            if len < TYPO_MIN_LEN {
                groups.push(format!("\"{w}\"*"));
                continue;
            }
            let close = self.close_terms(w)?;
            if close.is_empty() {
                return Ok(Vec::new()); // every word has to match something
            }
            let alts: Vec<String> = close.iter().map(|t| format!("\"{t}\"")).collect();
            groups.push(format!("({})", alts.join(" OR ")));
        }
        let mut hits = self.word_hits(&groups.join(" AND "), q, limit)?;
        for h in &mut hits {
            h.kind = MatchKind::Typo;
        }
        Ok(hits)
    }

    /// Up to [`TYPO_ALTERNATIVES`] words in the notes that are spelt like `word`.
    fn close_terms(&self, word: &str) -> Result<Vec<String>> {
        let len = word.chars().count() as i64;
        let wg = trigrams(word);
        let mut stmt = self
            .conn
            .prepare_cached("SELECT term FROM notes_vocab WHERE length(term) BETWEEN ?1 AND ?2")?;
        let mut scored: Vec<(f64, String)> = Vec::new();
        let mut rows = stmt.query([len - 2, len + 2])?;
        while let Some(r) = rows.next()? {
            let term: String = r.get(0)?;
            let tg = trigrams(&term);
            let shared = wg.iter().filter(|g| tg.contains(g)).count();
            if shared == 0 {
                continue;
            }
            // Dice coefficient: fair to longer and shorter words alike.
            let score = 2.0 * shared as f64 / (wg.len() + tg.len()) as f64;
            if score >= TYPO_MIN_SIMILARITY {
                scored.push((score, term));
            }
        }
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        scored.truncate(TYPO_ALTERNATIVES);
        Ok(scored.into_iter().map(|(_, t)| t).collect())
    }
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::tests::TestStore;
    use crate::{DateField, Millis};

    fn titles(hits: &[Hit]) -> Vec<&str> {
        hits.iter().map(|h| h.note.title.as_str()).collect()
    }

    fn q(text: &str) -> SearchQuery {
        SearchQuery {
            text: text.into(),
            ..Default::default()
        }
    }

    fn sample() -> TestStore {
        let mut t = TestStore::new();
        for body in [
            "Today I went to the zoo\nSaw the red pandas, they were asleep. #family",
            "Animal sanctuary ideas\nThe donkey sanctuary near Sidmouth looks lovely.",
            "Groceries\neggs, oat milk, spinach",
            "Walking notes\nWalked 10k along the canal on Sunday.",
            "Zoology reading list\nBooks about animal behaviour.",
        ] {
            t.store.create_note(body).unwrap();
            t.advance(1000);
        }
        t
    }

    #[test]
    fn words_prefix_stemming_and_title_weight() {
        let t = sample();
        let s = &t.store;
        assert_eq!(
            titles(&s.search(&q("pandas")).unwrap()),
            ["Today I went to the zoo"]
        );
        // Search as you type: an unfinished last word is a prefix.
        assert_eq!(titles(&s.search(&q("gro")).unwrap()), ["Groceries"]);
        // ...but a finished one (followed by a space) is a whole word.
        assert!(
            s.search(&q("zoo "))
                .unwrap()
                .iter()
                .all(|h| h.note.title != "Zoology reading list")
        );
        // Stemming: "walking" finds "walked".
        assert_eq!(
            titles(&s.search(&q("walking ")).unwrap()),
            ["Walking notes"]
        );
        // All words must match.
        assert_eq!(
            titles(&s.search(&q("red asleep")).unwrap()),
            ["Today I went to the zoo"]
        );
        // Title matches rank above body matches.
        let hits = s.search(&q("sanctuary")).unwrap();
        assert_eq!(hits[0].note.title, "Animal sanctuary ideas");
        assert_eq!(hits[0].kind, MatchKind::Words);
        // Punctuation and quotes in the query can't break the FTS syntax.
        assert_eq!(
            titles(&s.search(&q("\"pandas\" (")).unwrap()),
            ["Today I went to the zoo"]
        );
        assert!(s.search(&q("NEAR(* AND")).is_ok());
    }

    #[test]
    fn snippets_mark_matches() {
        let t = sample();
        let hit = &t.store.search(&q("asleep ")).unwrap()[0];
        assert!(
            hit.snippet
                .contains(&format!("{MARK_START}asleep{MARK_END}")),
            "{:?}",
            hit.snippet
        );
        assert!(!hit.snippet.contains('\n'));
    }

    #[test]
    fn typos() {
        let t = sample();
        let hits = t.store.search(&q("sanctary")).unwrap();
        assert_eq!(hits[0].note.title, "Animal sanctuary ideas");
        assert_eq!(hits[0].kind, MatchKind::Typo);
        assert!(
            hits[0].snippet.contains(&format!("{MARK_START}sanctuary")),
            "{:?}",
            hits[0].snippet
        );

        assert_eq!(
            titles(&t.store.search(&q("spinnach eggs")).unwrap()),
            ["Groceries"]
        );
        // Every word has to match something.
        assert!(t.store.search(&q("spinnach volcano")).unwrap().is_empty());
        // Short gibberish doesn't match everything.
        assert!(t.store.search(&q("xqz")).unwrap().is_empty());
    }

    #[test]
    fn filters_and_trash() {
        let mut t = sample();
        let zoo = t.store.search(&q("pandas")).unwrap()[0].note.id.clone();
        let with_tag = SearchQuery {
            text: "zoo".into(),
            tags: vec!["family".into()],
            ..Default::default()
        };
        assert_eq!(
            titles(&t.store.search(&with_tag).unwrap()),
            ["Today I went to the zoo"]
        );

        // Empty text lists by filter.
        let only_tag = SearchQuery {
            tags: vec!["family".into()],
            ..Default::default()
        };
        let hits = t.store.search(&only_tag).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, MatchKind::Filter);

        // Date range: the zoo note was created first.
        let created: Millis = hits[0].note.created_at;
        let later = SearchQuery {
            text: "animal".into(),
            range: Some(DateRange {
                start: Some(created + 1),
                end: None,
                field: DateField::Created,
            }),
            ..Default::default()
        };
        assert_eq!(titles(&t.store.search(&later).unwrap()).len(), 2);

        t.store.trash(&zoo).unwrap();
        assert!(t.store.search(&q("pandas")).unwrap().is_empty());
    }

    #[test]
    fn edits_reindex() {
        let mut t = sample();
        let id = t.store.search(&q("spinach")).unwrap()[0].note.id.clone();
        t.store
            .update_body(&id, "Groceries\nbread, butter")
            .unwrap();
        assert!(t.store.search(&q("spinach")).unwrap().is_empty());
        assert_eq!(
            titles(&t.store.search(&q("butter")).unwrap()),
            ["Groceries"]
        );
        t.store.delete_forever(&id).unwrap();
        assert!(t.store.search(&q("butter")).unwrap().is_empty());
    }
}
