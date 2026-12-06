//! Save and word-search timings against the budgets in PLAN.md §5.
//! `cargo bench -p burreau-core --bench store [-- <notes>]` (default 10 000 notes)

use std::time::Instant;

use burreau_core::keys::DbKey;
use burreau_core::{SearchQuery, Store};

const WORDS: &[&str] = &[
    "zoo", "panda", "garden", "meeting", "budget", "dentist", "holiday", "recipe", "train",
    "music", "school", "paint", "bicycle", "coffee", "letter", "doctor", "market", "river",
    "cinema", "laptop", "kitchen", "project", "invoice", "birthday", "weekend", "island",
    "library", "museum", "forest", "harbour",
];

fn note(i: usize) -> String {
    let w = |k: usize| WORDS[(i * 7 + k * 13 + k * k) % WORDS.len()];
    let mut body = format!("{} {} notes {i}\n\n", w(0), w(1));
    for p in 0..3 {
        for s in 0..4 {
            body.push_str(&format!(
                "The {} near the {} was {} and {} today. ",
                w(p * 4 + s),
                w(p + s + 2),
                w(s + 5),
                w(p + 9)
            ));
        }
        body.push_str("\n\n");
    }
    body
}

fn main() {
    let n: usize = std::env::args()
        .skip(1)
        .find_map(|a| a.parse().ok())
        .unwrap_or(10_000);
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("bench.db"), &DbKey::generate()).unwrap();

    let t = Instant::now();
    let mut ids = Vec::with_capacity(n);
    for i in 0..n {
        ids.push(store.create_note(&note(i)).unwrap().id);
    }
    println!("created {n} notes in {:.1} s", t.elapsed().as_secs_f64());

    let t = Instant::now();
    for (k, id) in ids.iter().take(200).enumerate() {
        store
            .update_body(id, &format!("{}\nedited {k}", note(k)))
            .unwrap();
    }
    println!(
        "save (update one note): {:.2} ms",
        t.elapsed().as_secs_f64() * 1000.0 / 200.0
    );

    for text in [
        "panda",
        "pan",
        "garden budget",
        "harbour library museum",
        "pandda",
        "zzzz",
    ] {
        let q = SearchQuery {
            text: text.into(),
            limit: Some(50),
            ..Default::default()
        };
        store.search(&q).unwrap(); // warm
        let reps = 20;
        let t = Instant::now();
        let mut hits = 0;
        for _ in 0..reps {
            hits = store.search(&q).unwrap().len();
        }
        println!(
            "search {text:<24} {:>6.2} ms  ({hits} hits)",
            t.elapsed().as_secs_f64() * 1000.0 / reps as f64
        );
    }
    let size = std::fs::metadata(dir.path().join("bench.db"))
        .unwrap()
        .len()
        + std::fs::metadata(dir.path().join("bench.db-wal"))
            .map(|m| m.len())
            .unwrap_or(0);
    let raw: usize = (0..n).map(|i| note(i).len()).sum();
    println!(
        "database {:.1} MB for {:.1} MB of text ({:.1}×)",
        size as f64 / 1e6,
        raw as f64 / 1e6,
        size as f64 / raw as f64
    );
}
