//! The tag mesh (PLAN.md §2): notes as points on a 2D map placed by meaning, grouped into
//! clusters labelled by their most typical words. It reuses the stored passage vectors, so it
//! costs nothing until it is opened.
//!
//! - A note's vector is the average of its passage vectors.
//! - Positions: the first two principal components of the notes' vectors (power iteration).
//! - Clusters: spherical k-means, k ≈ √(n/3), at most 10.
//! - Labels: words found in many of a cluster's notes but few others.
//! - Links: each note's nearest neighbours, for the interface's force layout.

use std::collections::{HashMap, HashSet};

use anyhow::Result;

use crate::notes::Store;
use crate::tags::TagColour;

/// The mesh shows at most this many notes (the most recently edited); links are O(n²).
pub const MESH_MAX: usize = 1500;
/// Nearest neighbours linked per note.
const LINKS_PER_NOTE: usize = 4;
/// Links weaker than this are left out.
const LINK_MIN: f32 = 0.45;
const MAX_CLUSTERS: usize = 10;
const KMEANS_ROUNDS: usize = 20;
const LABEL_WORDS: usize = 3;

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshPoint {
    pub id: String,
    pub title: String,
    /// Roughly -1…1.
    pub x: f32,
    pub y: f32,
    pub cluster: usize,
    /// The note's first coloured tag (else its first tag), for the dot.
    pub tag: Option<String>,
    pub colour: Option<TagColour>,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshCluster {
    pub label: Vec<String>,
    pub size: usize,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mesh {
    pub points: Vec<MeshPoint>,
    pub clusters: Vec<MeshCluster>,
    /// (point, point, similarity)
    pub links: Vec<(usize, usize, f32)>,
    /// Notes not shown: not embedded yet, or beyond [`MESH_MAX`].
    pub left_out: usize,
}

impl Store {
    pub fn mesh(&mut self) -> Result<Mesh> {
        struct Row {
            rid: i64,
            id: String,
            title: String,
            body: String,
        }
        let rows: Vec<Row> = {
            let mut stmt = self.conn.prepare(
                "SELECT rid, id, title, body_md FROM notes WHERE deleted_at IS NULL
                 ORDER BY updated_at DESC",
            )?;
            stmt.query_map([], |r| {
                Ok(Row {
                    rid: r.get(0)?,
                    id: r.get(1)?,
                    title: r.get(2)?,
                    body: r.get(3)?,
                })
            })?
            .collect::<Result<_, _>>()?
        };
        let total = rows.len();
        let vectors = self.note_vectors()?;
        let rows: Vec<(Row, Vec<f32>)> = rows
            .into_iter()
            .filter_map(|r| {
                let v = vectors.get(&r.rid)?.clone();
                Some((r, v))
            })
            .take(MESH_MAX)
            .collect();
        let n = rows.len();
        let vecs: Vec<&[f32]> = rows.iter().map(|(_, v)| v.as_slice()).collect();

        let coords = pca_2d(&vecs);
        let (assign, k) = kmeans(&vecs);
        let links = nearest_links(&vecs);

        // Labels: document frequency in the cluster against document frequency overall.
        let words: Vec<HashSet<String>> = rows
            .iter()
            .map(|(r, _)| content_words(&format!("{}\n{}", r.title, r.body)))
            .collect();
        let mut df_all: HashMap<&str, usize> = HashMap::new();
        for ws in &words {
            for w in ws {
                *df_all.entry(w).or_default() += 1;
            }
        }
        let mut clusters = Vec::with_capacity(k);
        for c in 0..k {
            let members: Vec<usize> = (0..n).filter(|&i| assign[i] == c).collect();
            let mut df: HashMap<&str, usize> = HashMap::new();
            for &i in &members {
                for w in &words[i] {
                    *df.entry(w).or_default() += 1;
                }
            }
            let size = members.len().max(1) as f64;
            let min_df = if members.len() >= 4 { 2 } else { 1 };
            // Words shared by several notes first; single-note words only fill up the label.
            let mut scored: Vec<(bool, f64, &str)> = df
                .into_iter()
                .map(|(w, d)| {
                    let inside = d as f64 / size;
                    let outside = (df_all[w] - d) as f64 / (n as f64 - size).max(1.0);
                    (d >= min_df, inside - outside, w)
                })
                .collect();
            scored.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(b.2)));
            clusters.push(MeshCluster {
                label: scored
                    .iter()
                    .take(LABEL_WORDS)
                    .map(|(_, _, w)| (*w).to_owned())
                    .collect(),
                size: members.len(),
            });
        }

        let mut points = Vec::with_capacity(n);
        for (i, (r, _)) in rows.into_iter().enumerate() {
            let tags = crate::tags::of_note(&self.conn, r.rid)?;
            let tag = tags.iter().find(|t| t.colour.is_some()).or(tags.first());
            points.push(MeshPoint {
                id: r.id,
                title: r.title,
                x: coords[i].0,
                y: coords[i].1,
                cluster: assign[i],
                tag: tag.map(|t| t.name.clone()),
                colour: tag.and_then(|t| t.colour),
            });
        }
        Ok(Mesh {
            points,
            clusters,
            links,
            left_out: total - n,
        })
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn normalize(v: &mut [f32]) {
    let n = dot(v, v).sqrt();
    if n > 0.0 {
        v.iter_mut().for_each(|x| *x /= n);
    }
}

/// Deterministic pseudo-random start vector for power iteration.
fn start_vector(dim: usize, seed: u32) -> Vec<f32> {
    let mut v: Vec<f32> = (0..dim)
        .map(|i| {
            (((i as u32).wrapping_mul(2_654_435_761).wrapping_add(seed)) % 1000) as f32 / 1000.0
                - 0.5
        })
        .collect();
    normalize(&mut v);
    v
}

/// Projects onto the first two principal components, scaled to about -1…1.
fn pca_2d(vecs: &[&[f32]]) -> Vec<(f32, f32)> {
    let n = vecs.len();
    if n == 0 {
        return Vec::new();
    }
    let dim = vecs[0].len();
    let mut mean = vec![0.0f32; dim];
    for v in vecs {
        mean.iter_mut()
            .zip(v.iter())
            .for_each(|(m, x)| *m += x / n as f32);
    }
    let centered: Vec<Vec<f32>> = vecs
        .iter()
        .map(|v| v.iter().zip(&mean).map(|(x, m)| x - m).collect())
        .collect();
    // Covariance times a vector, without forming the covariance: Σ x (x·v).
    let cov_times = |v: &[f32]| -> Vec<f32> {
        let mut out = vec![0.0f32; dim];
        for x in &centered {
            let p = dot(x, v);
            out.iter_mut().zip(x).for_each(|(o, xi)| *o += xi * p);
        }
        out
    };
    let mut axes: Vec<Vec<f32>> = Vec::new();
    for seed in 0..2u32 {
        let mut v = start_vector(dim, seed * 7919 + 1);
        for _ in 0..50 {
            let mut w = cov_times(&v);
            for a in &axes {
                let p = dot(&w, a);
                w.iter_mut().zip(a).for_each(|(wi, ai)| *wi -= p * ai);
            }
            normalize(&mut w);
            v = w;
        }
        axes.push(v);
    }
    let mut pts: Vec<(f32, f32)> = centered
        .iter()
        .map(|x| (dot(x, &axes[0]), dot(x, &axes[1])))
        .collect();
    let scale = pts
        .iter()
        .fold(1e-6f32, |m, (x, y)| m.max(x.abs()).max(y.abs()));
    pts.iter_mut().for_each(|(x, y)| {
        *x /= scale;
        *y /= scale;
    });
    pts
}

/// Spherical k-means with farthest-first starting centres (deterministic).
fn kmeans(vecs: &[&[f32]]) -> (Vec<usize>, usize) {
    let n = vecs.len();
    if n == 0 {
        return (Vec::new(), 0);
    }
    let k = ((n as f64 / 3.0).sqrt().round() as usize)
        .clamp(1, MAX_CLUSTERS)
        .min(n);
    let mut centres: Vec<Vec<f32>> = vec![vecs[0].to_vec()];
    while centres.len() < k {
        let far = (0..n)
            .max_by(|&a, &b| {
                let ca = centres
                    .iter()
                    .map(|c| dot(vecs[a], c))
                    .fold(f32::MIN, f32::max);
                let cb = centres
                    .iter()
                    .map(|c| dot(vecs[b], c))
                    .fold(f32::MIN, f32::max);
                cb.total_cmp(&ca) // least similar to any centre
            })
            .expect("n > 0");
        centres.push(vecs[far].to_vec());
    }
    let mut assign = vec![0; n];
    for _ in 0..KMEANS_ROUNDS {
        let mut changed = false;
        for i in 0..n {
            let best = (0..k)
                .max_by(|&a, &b| dot(vecs[i], &centres[a]).total_cmp(&dot(vecs[i], &centres[b])))
                .expect("k > 0");
            if assign[i] != best {
                assign[i] = best;
                changed = true;
            }
        }
        for (c, centre) in centres.iter_mut().enumerate() {
            let mut sum = vec![0.0f32; centre.len()];
            for i in (0..n).filter(|&i| assign[i] == c) {
                sum.iter_mut().zip(vecs[i]).for_each(|(s, x)| *s += x);
            }
            if sum.iter().any(|&x| x != 0.0) {
                normalize(&mut sum);
                *centre = sum;
            }
        }
        if !changed {
            break;
        }
    }
    // Number clusters by size, largest first, and drop empty ones.
    let mut sizes: Vec<(usize, usize)> = (0..k)
        .map(|c| (assign.iter().filter(|&&a| a == c).count(), c))
        .collect();
    sizes.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let order: HashMap<usize, usize> = sizes
        .iter()
        .filter(|s| s.0 > 0)
        .enumerate()
        .map(|(new, &(_, old))| (old, new))
        .collect();
    let k = order.len();
    (assign.iter().map(|a| order[a]).collect(), k)
}

/// Each note's nearest neighbours above [`LINK_MIN`], without duplicates.
fn nearest_links(vecs: &[&[f32]]) -> Vec<(usize, usize, f32)> {
    let n = vecs.len();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for i in 0..n {
        let mut near: Vec<(f32, usize)> = (0..n)
            .filter(|&j| j != i)
            .map(|j| (dot(vecs[i], vecs[j]), j))
            .collect();
        near.sort_by(|a, b| b.0.total_cmp(&a.0));
        for &(s, j) in near.iter().take(LINKS_PER_NOTE) {
            if s >= LINK_MIN && seen.insert((i.min(j), i.max(j))) {
                out.push((i.min(j), i.max(j), s));
            }
        }
    }
    out
}

/// Lowercase words worth labelling a cluster with: letters only, 3+ characters, not stopwords.
fn content_words(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphabetic())
        .filter(|w| w.chars().count() >= 3)
        .map(str::to_lowercase)
        .filter(|w| !STOPWORDS.contains(&w.as_str()))
        .collect()
}

const STOPWORDS: &[&str] = &[
    "about", "above", "after", "again", "all", "also", "and", "any", "are", "around", "back",
    "because", "been", "before", "being", "below", "between", "both", "but", "can", "could", "did",
    "does", "doing", "done", "down", "during", "each", "even", "every", "few", "for", "from",
    "further", "get", "got", "had", "has", "have", "having", "her", "here", "hers", "him", "his",
    "how", "http", "https", "into", "its", "just", "know", "last", "like", "made", "make", "many",
    "may", "maybe", "more", "most", "much", "must", "need", "new", "next", "not", "now", "off",
    "once", "one", "only", "other", "our", "ours", "out", "over", "own", "really", "said", "same",
    "see", "she", "should", "some", "still", "such", "than", "that", "the", "their", "theirs",
    "them", "then", "there", "these", "they", "thing", "things", "think", "this", "those",
    "through", "time", "too", "two", "under", "until", "very", "want", "was", "way", "well",
    "went", "were", "what", "when", "where", "which", "while", "who", "whom", "why", "will",
    "with", "would", "www", "yes", "yet", "you", "your", "yours",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pca_separates_two_groups() {
        let a = [1.0, 0.0, 0.0, 0.0];
        let a2 = [0.95, 0.1, 0.0, 0.0];
        let b = [0.0, 0.0, 1.0, 0.0];
        let b2 = [0.0, 0.1, 0.95, 0.0];
        let vecs: Vec<&[f32]> = vec![&a, &a2, &b, &b2];
        let p = pca_2d(&vecs);
        let dist =
            |i: usize, j: usize| ((p[i].0 - p[j].0).powi(2) + (p[i].1 - p[j].1).powi(2)).sqrt();
        assert!(dist(0, 1) < dist(0, 2));
        assert!(dist(2, 3) < dist(1, 3));
        assert!(
            p.iter()
                .all(|(x, y)| x.abs() <= 1.0 + 1e-5 && y.abs() <= 1.0 + 1e-5)
        );
    }

    #[test]
    fn kmeans_groups_and_numbers_by_size() {
        let mut vs: Vec<Vec<f32>> = Vec::new();
        for i in 0..20 {
            let e = i as f32 * 0.01;
            vs.push(vec![1.0, e, 0.0]);
        }
        for i in 0..7 {
            vs.push(vec![0.0, i as f32 * 0.01, 1.0]);
        }
        for v in &mut vs {
            normalize(v);
        }
        let refs: Vec<&[f32]> = vs.iter().map(Vec::as_slice).collect();
        let (assign, k) = kmeans(&refs);
        assert_eq!(k, 3); // √(27/3)
        for i in 0..20 {
            for j in 20..27 {
                assert_ne!(assign[i], assign[j], "no cluster mixes the two groups");
            }
        }
        let sizes: Vec<usize> = (0..k)
            .map(|c| assign.iter().filter(|&&a| a == c).count())
            .collect();
        assert!(
            sizes.windows(2).all(|w| w[0] >= w[1]),
            "numbered by size: {sizes:?}"
        );
    }

    #[test]
    fn words_skip_stopwords_and_numbers() {
        let w = content_words("The Zoo trip: 12 pandas, and the PANDAS slept. #family");
        assert!(w.contains("pandas") && w.contains("zoo") && w.contains("family"));
        assert!(!w.contains("the") && !w.contains("and") && !w.contains("12"));
    }
}
