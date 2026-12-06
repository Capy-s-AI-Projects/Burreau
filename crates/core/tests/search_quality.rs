//! Automated meaning-search quality check (PLAN.md §3d): a later change must not silently make
//! search worse. Needs the model: `scripts/fetch-model.sh`. Without it the test is skipped,
//! unless BURREAU_REQUIRE_MODEL=1 (set in CI).
//!
//! The model under test is potion-base-32M truncated to 256 dimensions, the M0 candidate
//! (docs/M0.md). Override with BURREAU_TEST_MODEL and BURREAU_TEST_DIMS (0 = all dimensions).

mod common;
use common::quality::{Report, evaluate, load_set, models_dir};

use burreau_core::embed::Embedder;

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
