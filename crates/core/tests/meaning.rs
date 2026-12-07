//! Meaning search inside a real store, with the model the app ships (scripts/fetch-model.sh).
//! Skipped without the model, unless BURREAU_REQUIRE_MODEL=1 (CI).

use burreau_core::embed::{APP_MODEL, Embedder};
use burreau_core::keys::DbKey;
use burreau_core::{MatchKind, SearchQuery, Store};

fn model() -> Option<Embedder> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../models")
        .join(APP_MODEL);
    if !dir.join("model.safetensors").exists() {
        assert!(
            std::env::var_os("BURREAU_REQUIRE_MODEL").is_none(),
            "app model missing: run scripts/fetch-model.sh"
        );
        eprintln!("skipped: app model missing");
        return None;
    }
    Some(Embedder::load(&dir).unwrap())
}

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(&dir.path().join("m.db"), &DbKey::generate()).unwrap();
    (dir, s)
}

fn embed_all(s: &mut Store, emb: &Embedder) {
    while s.embed_pending(emb, 8).unwrap() > 0 {}
    assert_eq!(s.pending_embeddings().unwrap(), 0);
}

fn find(s: &mut Store, emb: &Embedder, text: &str) -> Vec<(String, MatchKind)> {
    s.search_hybrid(
        &SearchQuery {
            text: text.into(),
            ..Default::default()
        },
        Some(emb),
    )
    .unwrap()
    .into_iter()
    .map(|h| (h.note.title, h.kind))
    .collect()
}

#[test]
fn meaning_search_follows_edits_and_the_trash() {
    let Some(emb) = model() else { return };
    let (_d, mut s) = store();
    let zoo = s
        .create_note("Today I went to the zoo\nSaw the red pandas, they were asleep.")
        .unwrap();
    s.create_note("Groceries\neggs, oat milk, spinach").unwrap();
    let car = s
        .create_note("Car\nThe brakes squeal when stopping.")
        .unwrap();
    assert_eq!(s.pending_embeddings().unwrap(), 3);
    embed_all(&mut s, &emb);

    // Found by meaning only, and labelled so.
    let hits = find(&mut s, &emb, "animal sanctuary trip");
    assert_eq!(
        hits[0],
        ("Today I went to the zoo".into(), MatchKind::Related)
    );

    // An edit makes the note pending; after embedding, the new text is found.
    s.update_body(
        &car.id,
        "Car\nThe brakes squeal when stopping.\n\nBooked the garage for a repair.",
    )
    .unwrap();
    assert_eq!(s.pending_embeddings().unwrap(), 1);
    embed_all(&mut s, &emb);
    assert!(
        find(&mut s, &emb, "mechanic appointment")
            .iter()
            .any(|(t, _)| t == "Car")
    );

    // Notes in the Trash are not found, by words or by meaning.
    s.trash(&zoo.id).unwrap();
    assert!(
        find(&mut s, &emb, "animal sanctuary trip")
            .iter()
            .all(|(t, _)| t != "Today I went to the zoo")
    );
    assert!(find(&mut s, &emb, "pandas").is_empty());
    // Deleted for good: its vectors go too.
    let before = s.vector_count().unwrap();
    s.delete_forever(&zoo.id).unwrap();
    assert!(s.vector_count().unwrap() < before);
}

#[test]
fn word_matches_come_before_related() {
    let Some(emb) = model() else { return };
    let (_d, mut s) = store();
    s.create_note("Safari park ideas\nLongleat or Woburn, both have lions.")
        .unwrap();
    s.create_note("Zoo membership\nRenew the zoo pass in March.")
        .unwrap();
    s.create_note("Tax return\nDeadline 31 January.").unwrap();
    embed_all(&mut s, &emb);
    let hits = find(&mut s, &emb, "zoo");
    assert_eq!(hits[0], ("Zoo membership".into(), MatchKind::Words));
    // Below a word match, a note close in meaning; not the unrelated one.
    assert!(
        hits.iter()
            .any(|h| h == &("Safari park ideas".into(), MatchKind::Related)),
        "{hits:?}"
    );
    assert!(hits.iter().all(|(t, _)| t != "Tax return"), "{hits:?}");
}

#[test]
fn related_notes_and_the_mesh() {
    let Some(emb) = model() else { return };
    let (_d, mut s) = store();
    // A pair from the quality set (similarity 0.46, docs/M3.md).
    let bread = s
        .create_note("Sourdough attempt #3\nStarter was more active this time. Proofed overnight in the fridge, much better crust and open crumb.")
        .unwrap();
    s.create_note(
        "Bread maker\nManual is in the drawer under the oven. Program 3 is wholemeal. #kitchen",
    )
    .unwrap();
    s.create_note("Electricity bill\nUp 12% on last quarter. Compare tariffs.")
        .unwrap();
    s.create_note("Holiday budget\nFlights 300, hotel 600, spending money 400.")
        .unwrap();
    s.create_note("Car finance\nMonthly payment 210, 36 months left.")
        .unwrap();
    s.create_note("Lentil soup\nOnion, carrot, red lentils, cumin, stock.")
        .unwrap();
    embed_all(&mut s, &emb);

    let related: Vec<String> = s
        .related(&bread.id, 3)
        .unwrap()
        .into_iter()
        .map(|h| h.note.title)
        .collect();
    assert_eq!(
        related.first().map(String::as_str),
        Some("Bread maker"),
        "{related:?}"
    );
    assert!(!related.contains(&"Car finance".to_owned()), "{related:?}");

    let mesh = s.mesh().unwrap();
    assert_eq!(mesh.points.len(), 6);
    assert_eq!(mesh.left_out, 0);
    assert!(!mesh.clusters.is_empty());
    assert!(
        mesh.points
            .iter()
            .all(|p| p.x.abs() <= 1.001 && p.y.abs() <= 1.001)
    );
    assert!(mesh.clusters.iter().all(|c| !c.label.is_empty()));
    let maker = mesh
        .points
        .iter()
        .find(|p| p.title == "Bread maker")
        .unwrap();
    assert_eq!(maker.tag.as_deref(), Some("kitchen"));
}
