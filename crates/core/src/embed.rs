//! Meaning search: static Model2Vec embeddings, passage chunking and int8 vectors.
//!
//! The model is only a lookup table (word piece → vector); a text's vector is the average of its
//! pieces. Vectors are stored as int8 with one f32 scale each, so a passage costs 256 bytes.

use std::path::Path;

use anyhow::{Context, Result};
use model2vec_rs::model::StaticModel;

/// A loaded embedding model.
pub struct Embedder {
    model: StaticModel,
    model_id: String,
    /// Keep only the first `dims` dimensions. Model2Vec dimensions are PCA components in order
    /// of importance, so truncating is a PCA reduction.
    dims: Option<usize>,
}

impl Embedder {
    /// Loads a Model2Vec model from a local folder (config.json, tokenizer.json,
    /// model.safetensors). Never touches the network.
    pub fn load(dir: &Path) -> Result<Self> {
        let model = StaticModel::from_pretrained(dir, None, Some(true), None)
            .with_context(|| format!("loading embedding model from {}", dir.display()))?;
        let model_id = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "unknown".into());
        Ok(Self {
            model,
            model_id,
            dims: None,
        })
    }

    /// Quantises the model's own table to int8: a quarter of the memory, nearly the same vectors.
    pub fn quantized(self) -> Self {
        Self {
            model: self.model.quantize_int8(),
            model_id: format!("{}-int8", self.model_id),
            ..self
        }
    }

    /// Truncates output vectors to the first `dims` dimensions (renormalised).
    pub fn truncated(self, dims: usize) -> Self {
        Self {
            model_id: format!("{}-{dims}d", self.model_id),
            dims: Some(dims),
            ..self
        }
    }

    pub fn model_id(&self) -> &str {
        &self.model_id
    }

    pub fn dim(&self) -> usize {
        self.dims
            .map_or(self.model.dim(), |d| d.min(self.model.dim()))
    }

    fn finish(&self, mut v: Vec<f32>) -> Vec<f32> {
        if let Some(d) = self.dims {
            v.truncate(d);
            let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            if norm > 0.0 {
                v.iter_mut().for_each(|x| *x /= norm);
            }
        }
        v
    }

    /// L2-normalised f32 vectors, one per text.
    pub fn embed(&self, texts: &[String]) -> Vec<Vec<f32>> {
        self.model
            .encode(texts)
            .into_iter()
            .map(|v| self.finish(v))
            .collect()
    }

    pub fn embed_one(&self, text: &str) -> Vec<f32> {
        self.finish(self.model.encode_single(text))
    }
}

/// An int8 vector with one scale: `value[i] ≈ data[i] as f32 * scale`.
#[derive(Clone, Debug, PartialEq)]
pub struct QVec {
    pub data: Vec<i8>,
    pub scale: f32,
}

impl QVec {
    pub fn quantize(v: &[f32]) -> Self {
        let max = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let scale = if max > 0.0 { max / 127.0 } else { 1.0 };
        let data = v
            .iter()
            .map(|x| (x / scale).round().clamp(-127.0, 127.0) as i8)
            .collect();
        Self { data, scale }
    }

    /// Approximate dot product with another quantised vector. For normalised inputs this is the
    /// cosine similarity.
    pub fn dot(&self, other: &QVec) -> f32 {
        dot_i8(&self.data, &other.data) as f32 * self.scale * other.scale
    }
}

#[inline]
pub fn dot_i8(a: &[i8], b: &[i8]) -> i32 {
    a.iter().zip(b).map(|(&x, &y)| x as i32 * y as i32).sum()
}

#[inline]
pub fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// A slice of a note's body that gets its own vector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passage {
    /// Byte offsets into the body.
    pub start: usize,
    pub end: usize,
}

/// Target passage length in words. Paragraphs are grouped until they reach about this size; a
/// single paragraph longer than twice this is split at sentence ends.
pub const PASSAGE_WORDS: usize = 150;

/// Splits a note body into passages of roughly 1–3 paragraphs (~150 words).
pub fn split_passages(body: &str) -> Vec<Passage> {
    let mut out = Vec::new();
    let mut cur: Option<(usize, usize, usize)> = None; // start, end, words

    for (start, end) in paragraphs(body) {
        let para = &body[start..end];
        let words = para.split_whitespace().count();
        if words > PASSAGE_WORDS * 2 {
            if let Some((s, e, _)) = cur.take() {
                out.push(Passage { start: s, end: e });
            }
            out.extend(split_long(body, start, end));
            continue;
        }
        cur = match cur {
            Some((s, _, w)) if w + words <= PASSAGE_WORDS => Some((s, end, w + words)),
            Some((s, e, _)) => {
                out.push(Passage { start: s, end: e });
                Some((start, end, words))
            }
            None => Some((start, end, words)),
        };
    }
    if let Some((s, e, _)) = cur {
        out.push(Passage { start: s, end: e });
    }
    out
}

/// Byte ranges of non-blank paragraphs (separated by blank lines).
fn paragraphs(body: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let mut last_end = 0;
    let mut pos = 0;
    for line in body.split_inclusive('\n') {
        let blank = line.trim().is_empty();
        match (blank, start) {
            (false, None) => start = Some(pos),
            (true, Some(s)) => {
                out.push((s, last_end));
                start = None;
            }
            _ => {}
        }
        if !blank {
            last_end = pos + line.trim_end().len();
        }
        pos += line.len();
    }
    if let Some(s) = start {
        out.push((s, last_end));
    }
    out
}

/// Splits one long paragraph at sentence ends into pieces of about PASSAGE_WORDS words.
fn split_long(body: &str, start: usize, end: usize) -> Vec<Passage> {
    let text = &body[start..end];
    let mut out = Vec::new();
    let mut piece_start = 0;
    let mut words = 0;
    let mut in_word = false;
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            in_word = false;
        } else if !in_word {
            in_word = true;
            words += 1;
        }
        let sentence_end = matches!(c, '.' | '!' | '?') && words >= PASSAGE_WORDS;
        if sentence_end || words >= PASSAGE_WORDS * 2 {
            let e = i + c.len_utf8();
            out.push(Passage {
                start: start + piece_start,
                end: start + e,
            });
            piece_start = e;
            words = 0;
        }
    }
    if !text[piece_start..].trim().is_empty() {
        let lead = text[piece_start..].len() - text[piece_start..].trim_start().len();
        out.push(Passage {
            start: start + piece_start + lead,
            end,
        });
    } else if out.is_empty() {
        out.push(Passage { start, end });
    }
    out
}

/// The text that gets embedded for one passage: the title gives every passage its context.
pub fn passage_text(title: &str, body: &str, p: &Passage) -> String {
    format!("{title}\n{}", &body[p.start..p.end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantize_round_trip_keeps_cosine() {
        let a: Vec<f32> = (0..256)
            .map(|i| ((i * 7 % 13) as f32 - 6.0) / 10.0)
            .collect();
        let b: Vec<f32> = (0..256)
            .map(|i| ((i * 5 % 11) as f32 - 5.0) / 10.0)
            .collect();
        let norm = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
        let (na, nb) = (norm(&a), norm(&b));
        let a: Vec<f32> = a.iter().map(|x| x / na).collect();
        let b: Vec<f32> = b.iter().map(|x| x / nb).collect();
        let exact = dot_f32(&a, &b);
        let approx = QVec::quantize(&a).dot(&QVec::quantize(&b));
        assert!((exact - approx).abs() < 0.01, "{exact} vs {approx}");
    }

    #[test]
    fn short_note_is_one_passage() {
        let body = "Saw the red pandas.\n\nThey were asleep.";
        let p = split_passages(body);
        assert_eq!(
            p,
            vec![Passage {
                start: 0,
                end: body.len()
            }]
        );
    }

    #[test]
    fn paragraphs_group_up_to_limit() {
        let para = "word ".repeat(100);
        let body = format!("{para}\n\n{para}\n\n{para}");
        let p = split_passages(&body);
        assert_eq!(p.len(), 3);
        for x in &p {
            assert!(body[x.start..x.end].starts_with("word"));
        }
    }

    #[test]
    fn long_paragraph_splits_at_sentences() {
        let sentence = "This is a sentence with exactly ten words in it. ";
        let body = sentence.repeat(60); // 600 words, one paragraph
        let p = split_passages(&body);
        assert!(p.len() >= 3 && p.len() <= 5, "{} passages", p.len());
        assert_eq!(p.last().unwrap().end, body.trim_end().len());
    }

    #[test]
    fn empty_body_has_no_passages() {
        assert!(split_passages("").is_empty());
        assert!(split_passages("\n\n  \n").is_empty());
    }
}
