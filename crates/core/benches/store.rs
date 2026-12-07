//! Save and search timings against the budgets in PLAN.md §5.
//! `cargo bench -p burreau-core --bench store [-- <notes>]` (default 10 000 notes)
//!
//! With the app's model built (scripts/fetch-model.sh --app) it also times meaning search:
//! loading the model, embedding every note, hybrid search, related notes and the map.

use std::time::Instant;

use burreau_core::embed::{APP_MODEL, Embedder};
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
    meaning(&mut store, &ids);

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

fn meaning(store: &mut Store, ids: &[String]) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../models")
        .join(APP_MODEL);
    if !dir.join("model.safetensors").exists() {
        println!("(no {APP_MODEL} model: skipping meaning search; scripts/fetch-model.sh --app)");
        return;
    }
    // Memory: `cargo run --release -p burreau-core --example model_memory`.
    let t = Instant::now();
    let emb = Embedder::load(&dir).unwrap();
    println!("model load: {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);

    let t = Instant::now();
    let mut done = 0;
    loop {
        let k = store.embed_pending(&emb, 64).unwrap();
        if k == 0 {
            break;
        }
        done += k;
    }
    let secs = t.elapsed().as_secs_f64();
    println!(
        "embedded {done} notes in {secs:.1} s ({:.2} ms a note)",
        secs * 1000.0 / done.max(1) as f64
    );

    let passages = store.vector_count().unwrap();
    println!(
        "{passages} passage vectors ({:.1} MB in memory)",
        passages as f64 * 272.0 / 1e6 // 256 bytes, a scale, a note id and a passage number
    );

    for text in [
        "panda",
        "animals at the zoo",
        "money for the trip",
        "pandda",
    ] {
        let q = SearchQuery {
            text: text.into(),
            limit: Some(50),
            ..Default::default()
        };
        store.search_hybrid(&q, Some(&emb)).unwrap();
        let reps = 20;
        let t = Instant::now();
        let mut hits = 0;
        for _ in 0..reps {
            hits = store.search_hybrid(&q, Some(&emb)).unwrap().len();
        }
        println!(
            "hybrid {text:<24} {:>6.2} ms  ({hits} hits)",
            t.elapsed().as_secs_f64() * 1000.0 / reps as f64
        );
    }

    let reps = 20;
    let t = Instant::now();
    for id in ids.iter().take(reps) {
        store.related(id, 3).unwrap();
    }
    println!(
        "related notes: {:.2} ms",
        t.elapsed().as_secs_f64() * 1000.0 / reps as f64
    );

    let t = Instant::now();
    let mesh = store.mesh().unwrap();
    println!(
        "map of {} notes ({} left out): {:.0} ms",
        mesh.points.len(),
        mesh.left_out,
        t.elapsed().as_secs_f64() * 1000.0
    );
}
