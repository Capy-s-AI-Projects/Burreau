//! Shared by tests/search_quality.rs and examples/m0.rs: runs the meaning-search quality set.

use std::path::{Path, PathBuf};

use burreau_core::embed::{Embedder, QVec, dot_f32, passage_text, split_passages};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Set {
    pub notes: Vec<Note>,
    pub queries: Vec<Query>,
}

#[derive(Deserialize)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub body: String,
}

#[derive(Deserialize)]
pub struct Query {
    pub q: String,
    pub expect: String,
}

pub fn load_set() -> Set {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/search_quality.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

pub fn models_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models")
}

pub struct Report {
    pub model: String,
    pub queries: usize,
    pub top1_f32: usize,
    pub top5_f32: usize,
    pub top1_i8: usize,
    pub top5_i8: usize,
    /// (query, expected note, rank 1-based, top hit id) for int8 misses outside the top 5.
    pub misses: Vec<(String, String, usize, String)>,
    /// Similarity of the expected note, per query (int8).
    pub hit_scores: Vec<f32>,
    /// Best similarity among wrong notes, per query (int8).
    pub best_wrong_scores: Vec<f32>,
}

impl Report {
    pub fn pct(n: usize, of: usize) -> f64 {
        100.0 * n as f64 / of as f64
    }

    pub fn print(&self) {
        let n = self.queries;
        println!("model {}: {} queries", self.model, n);
        println!(
            "  float32 vectors: top-1 {:.1}%  top-5 {:.1}%",
            Self::pct(self.top1_f32, n),
            Self::pct(self.top5_f32, n)
        );
        println!(
            "  int8 vectors:    top-1 {:.1}%  top-5 {:.1}%",
            Self::pct(self.top1_i8, n),
            Self::pct(self.top5_i8, n)
        );
        let med = |v: &[f32]| {
            let mut v = v.to_vec();
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            (v[0], v[v.len() / 2], v[v.len() - 1])
        };
        let (lo, mid, hi) = med(&self.hit_scores);
        println!("  similarity of the right note:      min {lo:.3}  median {mid:.3}  max {hi:.3}");
        let (lo, mid, hi) = med(&self.best_wrong_scores);
        println!("  best similarity of a wrong note:   min {lo:.3}  median {mid:.3}  max {hi:.3}");
        for (q, want, rank, got) in &self.misses {
            println!("  miss: {q:?} → {want} at rank {rank} (top hit: {got})");
        }
    }
}

pub fn evaluate(embedder: &Embedder, set: &Set) -> Report {
    // One entry per passage: (note index, f32 vector, int8 vector).
    let mut texts = Vec::new();
    let mut owners = Vec::new();
    for (i, n) in set.notes.iter().enumerate() {
        for p in split_passages(&n.body) {
            texts.push(passage_text(&n.title, &n.body, &p));
            owners.push(i);
        }
    }
    let vecs = embedder.embed(&texts);
    let qvecs: Vec<QVec> = vecs.iter().map(|v| QVec::quantize(v)).collect();

    let rank_of = |scores: &[f32], want: usize| -> (usize, usize) {
        let mut order: Vec<usize> = (0..scores.len()).collect();
        order.sort_by(|&a, &b| scores[b].partial_cmp(&scores[a]).unwrap());
        (order.iter().position(|&i| i == want).unwrap() + 1, order[0])
    };

    let mut r = Report {
        model: embedder.model_id().to_owned(),
        queries: set.queries.len(),
        top1_f32: 0,
        top5_f32: 0,
        top1_i8: 0,
        top5_i8: 0,
        misses: Vec::new(),
        hit_scores: Vec::new(),
        best_wrong_scores: Vec::new(),
    };
    for q in &set.queries {
        let want = set
            .notes
            .iter()
            .position(|n| n.id == q.expect)
            .expect("query expects a known note");
        let qv = embedder.embed_one(&q.q);
        let qq = QVec::quantize(&qv);

        // A note's score is its best passage.
        let mut s_f32 = vec![f32::MIN; set.notes.len()];
        let mut s_i8 = vec![f32::MIN; set.notes.len()];
        for (k, &owner) in owners.iter().enumerate() {
            s_f32[owner] = s_f32[owner].max(dot_f32(&qv, &vecs[k]));
            s_i8[owner] = s_i8[owner].max(qq.dot(&qvecs[k]));
        }
        let (rank, _) = rank_of(&s_f32, want);
        r.top1_f32 += (rank == 1) as usize;
        r.top5_f32 += (rank <= 5) as usize;
        let (rank, top) = rank_of(&s_i8, want);
        r.top1_i8 += (rank == 1) as usize;
        r.top5_i8 += (rank <= 5) as usize;
        if rank > 5 {
            r.misses.push((
                q.q.clone(),
                q.expect.clone(),
                rank,
                set.notes[top].id.clone(),
            ));
        }
        r.hit_scores.push(s_i8[want]);
        let best_wrong = s_i8
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != want)
            .map(|(_, &s)| s)
            .fold(f32::MIN, f32::max);
        r.best_wrong_scores.push(best_wrong);
    }
    r
}
