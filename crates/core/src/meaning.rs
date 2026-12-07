//! Meaning search: every note's passages get a vector; queries are compared with all of them by
//! a plain scan (a few milliseconds even at 30 000 passages, PLAN.md §3b).
//!
//! Vectors live in the `passages` table (inside the encrypted file) and, once searched, in one
//! flat array in memory. A note is pending while `notes.embedded_rev != notes.rev`; embedding it
//! only recomputes passages whose text changed (each stores a hash of its text).

use std::collections::HashMap;

use anyhow::Result;
use rusqlite::{OptionalExtension, params};

use crate::embed::{Embedder, Passage, QVec, dot_i8, passage_text, split_passages};
use crate::notes::Store;

/// The `meta` key holding the id of the model the stored vectors came from.
const MODEL_KEY: &str = "embed_model_id";

/// Every passage vector of one model, in flat arrays (256 bytes + 16 bytes per passage).
#[derive(Default)]
pub(crate) struct VecIndex {
    dim: usize,
    rids: Vec<i64>,
    idxs: Vec<u32>,
    scales: Vec<f32>,
    data: Vec<i8>,
}

impl VecIndex {
    fn push(&mut self, rid: i64, idx: u32, v: &QVec) {
        if self.dim == 0 {
            self.dim = v.data.len();
        }
        debug_assert_eq!(v.data.len(), self.dim);
        self.rids.push(rid);
        self.idxs.push(idx);
        self.scales.push(v.scale);
        self.data.extend_from_slice(&v.data);
    }

    fn remove(&mut self, rid: i64) {
        let dim = self.dim;
        let mut w = 0;
        for r in 0..self.rids.len() {
            if self.rids[r] == rid {
                continue;
            }
            if w != r {
                self.rids[w] = self.rids[r];
                self.idxs[w] = self.idxs[r];
                self.scales[w] = self.scales[r];
                self.data.copy_within(r * dim..(r + 1) * dim, w * dim);
            }
            w += 1;
        }
        self.rids.truncate(w);
        self.idxs.truncate(w);
        self.scales.truncate(w);
        self.data.truncate(w * dim);
    }

    pub(crate) fn len(&self) -> usize {
        self.rids.len()
    }

    fn vector(&self, i: usize) -> (&[i8], f32) {
        (&self.data[i * self.dim..(i + 1) * self.dim], self.scales[i])
    }

    /// The vectors of one note.
    fn of_note(&self, rid: i64) -> Vec<QVec> {
        (0..self.len())
            .filter(|&i| self.rids[i] == rid)
            .map(|i| {
                let (d, s) = self.vector(i);
                QVec {
                    data: d.to_vec(),
                    scale: s,
                }
            })
            .collect()
    }

    /// For each note, its best similarity to any of `queries` and the passage that had it;
    /// best first. Notes in `skip` are left out.
    fn best_per_note(&self, queries: &[QVec], skip: Option<i64>) -> Vec<Match> {
        let mut best: HashMap<i64, Match> = HashMap::new();
        for i in 0..self.len() {
            let rid = self.rids[i];
            if Some(rid) == skip {
                continue;
            }
            let (d, s) = self.vector(i);
            for q in queries {
                if q.data.len() != self.dim {
                    continue;
                }
                let score = dot_i8(d, &q.data) as f32 * s * q.scale;
                let e = best.entry(rid).or_insert(Match {
                    rid,
                    score: f32::MIN,
                    passage: 0,
                });
                if score > e.score {
                    e.score = score;
                    e.passage = self.idxs[i];
                }
            }
        }
        let mut out: Vec<Match> = best.into_values().collect();
        out.sort_by(|a, b| b.score.total_cmp(&a.score));
        out
    }
}

/// A note's best similarity to a query, and where in the note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Match {
    pub rid: i64,
    pub score: f32,
    /// Index of the passage that matched best.
    pub passage: u32,
}

/// FNV-1a: a stable 64-bit hash of a passage's text (stable across builds, unlike std's).
fn text_hash(s: &str) -> i64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h as i64
}

/// The passages of a note; a note with only a title gets one passage for it.
fn passages_of(title: &str, body: &str) -> Vec<Passage> {
    let ps = split_passages(body);
    if ps.is_empty() && !title.trim().is_empty() {
        return vec![Passage { start: 0, end: 0 }];
    }
    ps
}

impl Store {
    /// How many notes wait to be embedded (new, edited, or embedded with another model).
    pub fn pending_embeddings(&self) -> Result<usize> {
        let n: i64 = self.conn.query_row(
            "SELECT count(*) FROM notes WHERE embedded_rev != rev",
            [],
            |r| r.get(0),
        )?;
        Ok(n as usize)
    }

    fn stored_model(&self) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [MODEL_KEY], |r| {
                r.get(0)
            })
            .optional()?)
    }

    /// A different model's vectors can't be compared with this one's: start over with it.
    fn ensure_model(&mut self, model_id: &str) -> Result<()> {
        if self.stored_model()?.as_deref() == Some(model_id) {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM passages", [])?;
        tx.execute("UPDATE notes SET embedded_rev = -1", [])?;
        tx.execute(
            "INSERT OR REPLACE INTO meta(key, value) VALUES (?1, ?2)",
            params![MODEL_KEY, model_id],
        )?;
        tx.commit()?;
        self.vectors = None;
        Ok(())
    }

    /// Embeds up to `max_notes` pending notes; returns how many were done. Only passages whose
    /// text changed are embedded again. Call it repeatedly (it holds the store for one batch).
    pub fn embed_pending(&mut self, emb: &Embedder, max_notes: usize) -> Result<usize> {
        self.ensure_model(emb.model_id())?;
        let todo: Vec<(i64, i64, String, String)> = {
            let mut stmt = self.conn.prepare(
                "SELECT rid, rev, title, body_md FROM notes WHERE embedded_rev != rev LIMIT ?1",
            )?;
            stmt.query_map([max_notes as i64], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?
            .collect::<Result<_, _>>()?
        };
        for (rid, rev, title, body) in &todo {
            self.embed_note(emb, *rid, *rev, title, body)?;
        }
        Ok(todo.len())
    }

    fn embed_note(
        &mut self,
        emb: &Embedder,
        rid: i64,
        rev: i64,
        title: &str,
        body: &str,
    ) -> Result<()> {
        let model = emb.model_id();
        let passages = passages_of(title, body);
        let texts: Vec<String> = passages
            .iter()
            .map(|p| passage_text(title, body, p))
            .collect();
        let hashes: Vec<i64> = texts.iter().map(|t| text_hash(t)).collect();

        let mut known: HashMap<i64, QVec> = HashMap::new();
        {
            let mut stmt = self.conn.prepare_cached(
                "SELECT hash, vec, scale FROM passages WHERE note_rid = ?1 AND model_id = ?2",
            )?;
            let rows = stmt.query_map(params![rid, model], |r| {
                let data: Vec<u8> = r.get(1)?;
                Ok((
                    r.get::<_, i64>(0)?,
                    QVec {
                        data: data.into_iter().map(|b| b as i8).collect(),
                        scale: r.get(2)?,
                    },
                ))
            })?;
            for row in rows {
                let (h, v) = row?;
                known.insert(h, v);
            }
        }
        let missing: Vec<usize> = (0..texts.len())
            .filter(|&i| !known.contains_key(&hashes[i]))
            .collect();
        let fresh = emb.embed(
            &missing
                .iter()
                .map(|&i| texts[i].clone())
                .collect::<Vec<_>>(),
        );
        for (&i, v) in missing.iter().zip(fresh) {
            known.insert(hashes[i], QVec::quantize(&v));
        }

        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM passages WHERE note_rid = ?1", [rid])?;
        {
            let mut ins = tx.prepare_cached(
                "INSERT INTO passages(note_rid, idx, start, end, vec, scale, model_id, hash)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            for (i, p) in passages.iter().enumerate() {
                let v = &known[&hashes[i]];
                let bytes: Vec<u8> = v.data.iter().map(|&x| x as u8).collect();
                ins.execute(params![
                    rid,
                    i as i64,
                    p.start as i64,
                    p.end as i64,
                    bytes,
                    v.scale,
                    model,
                    hashes[i]
                ])?;
            }
        }
        tx.execute(
            "UPDATE notes SET embedded_rev = ?2 WHERE rid = ?1",
            params![rid, rev],
        )?;
        tx.commit()?;

        if let Some(ix) = &mut self.vectors {
            ix.remove(rid);
            for (i, h) in hashes.iter().enumerate() {
                ix.push(rid, i as u32, &known[h]);
            }
        }
        Ok(())
    }

    /// The in-memory vectors, loaded on first use.
    fn vectors(&mut self) -> Result<&VecIndex> {
        if self.vectors.is_none() {
            let mut ix = VecIndex::default();
            if let Some(model) = self.stored_model()? {
                let mut stmt = self.conn.prepare(
                    "SELECT note_rid, idx, vec, scale FROM passages WHERE model_id = ?1
                     ORDER BY note_rid, idx",
                )?;
                let mut rows = stmt.query([model])?;
                while let Some(r) = rows.next()? {
                    let data: Vec<u8> = r.get(2)?;
                    let v = QVec {
                        data: data.into_iter().map(|b| b as i8).collect(),
                        scale: r.get(3)?,
                    };
                    ix.push(r.get(0)?, r.get::<_, i64>(1)? as u32, &v);
                }
            }
            self.vectors = Some(ix);
        }
        Ok(self.vectors.as_ref().expect("just loaded"))
    }

    /// Drops a deleted note's vectors from memory (the database cascade removes the rows).
    pub(crate) fn forget_vectors(&mut self, rid: i64) {
        if let Some(ix) = &mut self.vectors {
            ix.remove(rid);
        }
    }

    /// Notes by meaning, best first: at most `limit`, each with its best passage. Empty when the
    /// stored vectors come from another model (they are being redone).
    pub(crate) fn meaning_matches(
        &mut self,
        emb: &Embedder,
        text: &str,
        limit: usize,
    ) -> Result<Vec<Match>> {
        if self.stored_model()?.as_deref() != Some(emb.model_id()) {
            return Ok(Vec::new());
        }
        let q = QVec::quantize(&emb.embed_one(text));
        let mut out = self.vectors()?.best_per_note(&[q], None);
        out.truncate(limit);
        Ok(out)
    }

    /// Notes closest in meaning to note `rid` (any of its passages against any of theirs).
    pub(crate) fn similar_notes(&mut self, rid: i64, limit: usize) -> Result<Vec<Match>> {
        let ix = self.vectors()?;
        let mine = ix.of_note(rid);
        if mine.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = ix.best_per_note(&mine, Some(rid));
        out.truncate(limit);
        Ok(out)
    }

    /// The Markdown of passage `idx` of note `rid` as one plain line, if the note still has it.
    pub(crate) fn passage_line(&self, rid: i64, idx: u32, max: usize) -> Result<Option<String>> {
        let row: Option<(i64, i64, String)> = self
            .conn
            .query_row(
                "SELECT p.start, p.end, n.body_md FROM passages p JOIN notes n ON n.rid = p.note_rid
                 WHERE p.note_rid = ?1 AND p.idx = ?2",
                params![rid, idx],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        Ok(row.and_then(|(s, e, body)| {
            let text = body.get(s as usize..e as usize)?;
            let line = crate::text::plain_line(text, max);
            (!line.is_empty()).then_some(line)
        }))
    }

    /// Each embedded note's vector: the normalised average of its passages.
    pub(crate) fn note_vectors(&mut self) -> Result<HashMap<i64, Vec<f32>>> {
        let ix = self.vectors()?;
        let mut sums: HashMap<i64, Vec<f32>> = HashMap::new();
        for i in 0..ix.len() {
            let (d, s) = ix.vector(i);
            let sum = sums.entry(ix.rids[i]).or_insert_with(|| vec![0.0; d.len()]);
            sum.iter_mut()
                .zip(d)
                .for_each(|(acc, &x)| *acc += f32::from(x) * s);
        }
        for v in sums.values_mut() {
            let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            if n > 0.0 {
                v.iter_mut().for_each(|x| *x /= n);
            }
        }
        Ok(sums)
    }

    /// Passages in memory (for measurements).
    pub fn vector_count(&mut self) -> Result<usize> {
        Ok(self.vectors()?.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(v: &[f32]) -> QVec {
        QVec::quantize(v)
    }

    #[test]
    fn index_ranks_by_best_passage_and_removes_notes() {
        let mut ix = VecIndex::default();
        ix.push(1, 0, &q(&[1.0, 0.0, 0.0]));
        ix.push(1, 1, &q(&[0.0, 1.0, 0.0]));
        ix.push(2, 0, &q(&[0.6, 0.8, 0.0]));
        ix.push(3, 0, &q(&[0.0, 0.0, 1.0]));
        let best = ix.best_per_note(&[q(&[0.0, 1.0, 0.0])], None);
        assert_eq!(best[0].rid, 1);
        assert_eq!(best[0].passage, 1);
        assert_eq!(best[1].rid, 2);
        assert!((best[1].score - 0.8).abs() < 0.02);

        ix.remove(1);
        assert_eq!(ix.len(), 2);
        let best = ix.best_per_note(&[q(&[0.0, 1.0, 0.0])], Some(3));
        assert_eq!(best.iter().map(|m| m.rid).collect::<Vec<_>>(), vec![2]);
        assert_eq!(ix.of_note(3).len(), 1);
    }

    #[test]
    fn hash_is_stable() {
        assert_eq!(text_hash("zoo"), text_hash("zoo"));
        assert_ne!(text_hash("zoo"), text_hash("zoo "));
        // Fixed value: stored hashes must survive a rebuild of the app.
        assert_eq!(text_hash(""), 0xcbf2_9ce4_8422_2325_u64 as i64);
    }
}
