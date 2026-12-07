//! Automated meaning-search quality check (PLAN.md §3d): a later change must not silently make
//! search worse. Needs the model: `scripts/fetch-model.sh`. Without it the test is skipped,
//! unless BURREAU_REQUIRE_MODEL=1 (set in CI).
//!
//! The model under test is potion-base-32M truncated to 256 dimensions, the M0 candidate
//! (docs/M0.md). Override with BURREAU_TEST_MODEL and BURREAU_TEST_DIMS (0 = all dimensions).

mod common;
use common::quality::{Report, evaluate, load_set, models_dir};

use burreau_core::embed::{APP_MODEL, Embedder};
use burreau_core::keys::DbKey;
use burreau_core::{MatchKind, SearchQuery, Store};

/// Share of queries whose note must be in the top 5 (int8 vectors, meaning search alone).
const MIN_TOP5: f64 = 85.0;

#[test]
fn meaning_search_finds_paraphrases() {
    let model = std::env::var("BURREAU_TEST_MODEL").unwrap_or_else(|_| "potion-base-32M".into());
    let dims: usize = std::env::var("BURREAU_TEST_DIMS")
        .ok()
        .and_then(|d| d.parse().ok())
        .unwrap_or(256);
    let dir = models_dir().join(&model);
    if !dir.join("model.safetensors").exists() {
        assert!(
            std::env::var_os("BURREAU_REQUIRE_MODEL").is_none(),
            "model missing at {}: run scripts/fetch-model.sh {model}",
            dir.display()
        );
        eprintln!("skipped: model missing, run scripts/fetch-model.sh {model}");
        return;
    }
    let mut embedder = Embedder::load(&dir).unwrap();
    if dims > 0 {
        embedder = embedder.truncated(dims);
    }
    let report = evaluate(&embedder, &load_set());
    report.print();
    let top5 = Report::pct(report.top5_i8, report.queries);
    assert!(top5 >= MIN_TOP5, "top-5 is {top5:.1}%, needs {MIN_TOP5}%");
}

/// The same set end to end, the way the app searches: an encrypted store, notes embedded in the
/// background, word and meaning search merged. Uses the model the app ships
/// (scripts/fetch-model.sh builds it).
#[test]
fn hybrid_search_finds_paraphrases() {
    let dir = models_dir().join(APP_MODEL);
    if !dir.join("model.safetensors").exists() {
        assert!(
            std::env::var_os("BURREAU_REQUIRE_MODEL").is_none(),
            "app model missing at {}: run scripts/fetch-model.sh",
            dir.display()
        );
        eprintln!("skipped: app model missing, run scripts/fetch-model.sh");
        return;
    }
    let emb = Embedder::load(&dir).unwrap();
    let set = load_set();
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::open(&tmp.path().join("q.db"), &DbKey::generate()).unwrap();
    let mut ids = std::collections::HashMap::new();
    for n in &set.notes {
        let note = store
            .create_note(&format!("{}\n{}", n.title, n.body))
            .unwrap();
        ids.insert(note.id, n.id.clone());
    }
    let t = std::time::Instant::now();
    while store.embed_pending(&emb, 16).unwrap() > 0 {}
    let embed_ms = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(store.pending_embeddings().unwrap(), 0);

    let (mut top5, mut related, mut wrong_related) = (0, 0, 0);
    let mut misses = Vec::new();
    let t = std::time::Instant::now();
    for query in &set.queries {
        let hits = store
            .search_hybrid(
                &SearchQuery {
                    text: query.q.clone(),
                    ..Default::default()
                },
                Some(&emb),
            )
            .unwrap();
        let found: Vec<&String> = hits.iter().map(|h| &ids[&h.note.id]).collect();
        match found.iter().position(|id| **id == query.expect) {
            Some(r) if r < 5 => top5 += 1,
            r => misses.push(format!(
                "{:?} → {} at {:?}",
                query.q,
                query.expect,
                r.map(|r| r + 1)
            )),
        }
        for h in hits.iter().filter(|h| h.kind == MatchKind::Related) {
            related += 1;
            if ids[&h.note.id] != query.expect {
                wrong_related += 1;
            }
        }
    }
    let search_ms = t.elapsed().as_secs_f64() * 1000.0 / set.queries.len() as f64;
    let pct = Report::pct(top5, set.queries.len());
    println!("hybrid: top-5 {pct:.1}% of {} queries", set.queries.len());
    println!(
        "  Related results: {:.1} per query, {:.1} of them not the note asked for",
        related as f64 / set.queries.len() as f64,
        wrong_related as f64 / set.queries.len() as f64
    );
    println!(
        "  embedding {} notes: {embed_ms:.0} ms; search: {search_ms:.2} ms per query",
        set.notes.len()
    );
    for m in &misses {
        println!("  miss: {m}");
    }
    assert!(
        pct >= MIN_TOP5,
        "hybrid top-5 is {pct:.1}%, needs {MIN_TOP5}%"
    );
}
