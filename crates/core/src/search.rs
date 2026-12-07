//! Search. Words: SQLite FTS5 with BM25 ranking, stemming and search-as-you-type prefixes, title
//! matches weighted up; when that finds little, misspelt words are matched against the words the
//! notes actually use ("sanctary" → "sanctuary") and the search runs again. Meaning: the query's
//! vector against every passage (see `meaning`). The two lists are merged by Reciprocal Rank
//! Fusion (PLAN.md §3c); notes found only by meaning are labelled Related.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use rusqlite::types::Value;

use crate::embed::Embedder;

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

/// Reciprocal Rank Fusion constant: a note at rank r in a list scores 1 / (RRF_K + r).
const RRF_K: f64 = 60.0;
/// The meaning list counts a little less than the word list, so exact words stay on top.
const MEANING_WEIGHT: f64 = 0.8;
/// Notes compared by meaning (best passages first) before filtering.
const MEANING_CANDIDATES: usize = 300;
/// A word match also counts as close in meaning from this similarity on.
const MEANING_SUPPORT_MIN: f32 = 0.25;
/// A note found only by meaning needs at least this similarity, and only the best few are shown.
/// Tuned on the quality set (docs/M3.md): 0.20 and 3 keep 86.7 % of the right notes in the top 5
/// with 2.8 Related results per query; a rule relative to the best match lost right notes
/// without removing much noise.
pub const RELATED_MIN: f32 = 0.20;
const RELATED_MAX: usize = 3;
/// A pinned note moves up about as much as two places near the top.
const PINNED_BOOST: f64 = 0.0006;
/// Related notes under a note: at least this similar. On the quality set, pairs a person would
/// call related scored 0.44–0.67 and unrelated best neighbours 0.20–0.30 (docs/M3.md).
pub const SIMILAR_NOTE_MIN: f32 = 0.40;
/// Characters of a Related snippet.
const RELATED_SNIPPET: usize = 160;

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
    /// Only its meaning matches.
    Related,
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
    /// Word search only (no model needed).
    pub fn search(&self, q: &SearchQuery) -> Result<Vec<Hit>> {
        Ok(self.word_search(q)?.into_iter().map(|(_, h)| h).collect())
    }

    /// Word and meaning search, merged. Without a model (or before notes are embedded) this is
    /// the word search.
    pub fn search_hybrid(&mut self, q: &SearchQuery, emb: Option<&Embedder>) -> Result<Vec<Hit>> {
        let limit = q.limit.unwrap_or(50);
        let words = self.word_search(q)?;
        let Some(emb) = emb else {
            return Ok(words.into_iter().map(|(_, h)| h).collect());
        };
        let text = meaning_text(&q.text);
        if text.is_empty() {
            return Ok(words.into_iter().map(|(_, h)| h).collect());
        }
        let meaning = self.meaning_matches(emb, &text, MEANING_CANDIDATES)?;
        let rank_m: HashMap<i64, (usize, f32)> = meaning
            .iter()
            .enumerate()
            .map(|(i, m)| (m.rid, (i, m.score)))
            .collect();
        let rrf = |rank: usize| 1.0 / (RRF_K + rank as f64 + 1.0);

        let mut fused: Vec<(f64, Hit)> = Vec::new();
        let mut seen = HashSet::new();
        for (i, (rid, mut hit)) in words.into_iter().enumerate() {
            let mut score = rrf(i);
            if let Some(&(r, sim)) = rank_m.get(&rid)
                && sim >= MEANING_SUPPORT_MIN
            {
                score += MEANING_WEIGHT * rrf(r);
            }
            if hit.note.pinned {
                score += PINNED_BOOST;
            }
            hit.score = score;
            seen.insert(rid);
            fused.push((score, hit));
        }

        // Notes found only by meaning: the closest few, if close enough.
        let related: Vec<(usize, &crate::meaning::Match)> = meaning
            .iter()
            .enumerate()
            .filter(|(_, m)| !seen.contains(&m.rid) && m.score >= RELATED_MIN)
            .take(RELATED_MAX)
            .collect();
        let rids: Vec<i64> = related.iter().map(|(_, m)| m.rid).collect();
        let mut notes = self.summaries_for(&rids, &q.tags, q.range.as_ref())?;
        for (rank, m) in related {
            let Some(note) = notes.remove(&m.rid) else {
                continue; // filtered out, in the Trash, or gone
            };
            let snippet = self
                .passage_line(m.rid, m.passage, RELATED_SNIPPET)?
                .unwrap_or_else(|| note.preview.clone());
            let mut score = MEANING_WEIGHT * rrf(rank);
            if note.pinned {
                score += PINNED_BOOST;
            }
            fused.push((
                score,
                Hit {
                    note,
                    snippet,
                    score,
                    kind: MatchKind::Related,
                },
            ));
        }

        // Ties (common in RRF) go to the more recently edited note.
        fused.sort_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then(b.1.note.updated_at.cmp(&a.1.note.updated_at))
        });
        fused.truncate(limit);
        Ok(fused.into_iter().map(|(_, h)| h).collect())
    }

    /// Notes closest in meaning to note `id`, for the strip under it (not in the Trash).
    pub fn related(&mut self, id: &str, n: usize) -> Result<Vec<Hit>> {
        let rid = self.rid(id)?;
        let close: Vec<_> = self
            .similar_notes(rid, n * 4)?
            .into_iter()
            .filter(|m| m.score >= SIMILAR_NOTE_MIN)
            .collect();
        let rids: Vec<i64> = close.iter().map(|m| m.rid).collect();
        let mut notes = self.summaries_for(&rids, &[], None)?;
        Ok(close
            .into_iter()
            .filter_map(|m| {
                let note = notes.remove(&m.rid)?;
                Some(Hit {
                    snippet: note.preview.clone(),
                    note,
                    score: f64::from(m.score),
                    kind: MatchKind::Related,
                })
            })
            .take(n)
            .collect())
    }

    /// Summaries of the notes in `rids` that pass the filters and are not in the Trash.
    fn summaries_for(
        &self,
        rids: &[i64],
        tags: &[String],
        range: Option<&DateRange>,
    ) -> Result<HashMap<i64, NoteSummary>> {
        if rids.is_empty() {
            return Ok(HashMap::new());
        }
        let marks = vec!["?"; rids.len()].join(",");
        let mut sql = format!(
            "SELECT {SUMMARY_SELECT} FROM notes n WHERE n.rid IN ({marks}) AND n.deleted_at IS NULL"
        );
        let mut args: Vec<Value> = rids.iter().map(|&r| r.into()).collect();
        push_filters(&mut sql, &mut args, tags, range);
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args), |r| summary_from_row(r, 0))?;
        let mut out = HashMap::new();
        for row in rows {
            let (rid, mut note) = row?;
            note.tags = tags::of_note(&self.conn, rid)?;
            out.insert(rid, note);
        }
        Ok(out)
    }

    fn word_search(&self, q: &SearchQuery) -> Result<Vec<(i64, Hit)>> {
        let limit = q.limit.unwrap_or(50);
        let words = words_of(&q.text);
        if words.is_empty() {
            let filter = ListFilter {
                tags: q.tags.clone(),
                range: q.range,
                limit: Some(limit),
                ..Default::default()
            };
            return self
                .list(&filter)?
                .into_iter()
                .map(|note| {
                    Ok((
                        self.rid(&note.id)?,
                        Hit {
                            snippet: note.preview.clone(),
                            note,
                            score: 0.0,
                            kind: MatchKind::Filter,
                        },
                    ))
                })
                .collect();
        }
        let last_is_prefix = !q.text.ends_with(char::is_whitespace);
        let mut hits = self.word_hits(&fts_query(&words, last_is_prefix), q, limit)?;
        if hits.len() < TYPO_FALLBACK_BELOW
            && words.iter().any(|w| w.chars().count() >= TYPO_MIN_LEN)
        {
            let seen: Vec<i64> = hits.iter().map(|h| h.0).collect();
            let more = self.typo_hits(&words, q, limit)?;
            hits.extend(more.into_iter().filter(|h| !seen.contains(&h.0)));
            hits.truncate(limit);
        }
        Ok(hits)
    }

    fn word_hits(&self, fts: &str, q: &SearchQuery, limit: usize) -> Result<Vec<(i64, Hit)>> {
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
            out.push((
                rid,
                Hit {
                    note,
                    snippet: one_line(&snippet),
                    score: -bm25,
                    kind: MatchKind::Words,
                },
            ));
        }
        Ok(out)
    }

    /// Corrects each word against the notes' own vocabulary, then runs the word search with the
    /// corrections.
    fn typo_hits(
        &self,
        words: &[String],
        q: &SearchQuery,
        limit: usize,
    ) -> Result<Vec<(i64, Hit)>> {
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
        for (_, h) in &mut hits {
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

/// What meaning search embeds: the query without an unfinished last word too short to mean
/// anything yet ("zo" while typing "zoo").
fn meaning_text(text: &str) -> String {
    let mut words: Vec<&str> = text.split_whitespace().collect();
    if !text.ends_with(char::is_whitespace)
        && words
            .last()
            .is_some_and(|w| w.chars().filter(|c| c.is_alphanumeric()).count() < 3)
    {
        words.pop();
    }
    words.join(" ")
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
