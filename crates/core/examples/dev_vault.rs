//! Makes a passphrase-protected notes folder filled with the 90 notes of the search-quality set,
//! written over the past months and with a few coloured tags, for trying the app:
//! `cargo run -p burreau-core --example dev_vault -- <folder> <passphrase>`
//! then start a debug build with `BURREAU_DATA_DIR=<folder> BURREAU_DEV_PASSPHRASE=<passphrase>`.

use burreau_core::keys::MemorySecrets;
use burreau_core::{Protection, TagColour, Vault};

const SET: &str = include_str!("../tests/data/search_quality.json");

/// A tag for notes mentioning any of these words.
const TAGS: &[(&str, TagColour, &[&str])] = &[
    (
        "family",
        TagColour::Green,
        &[
            "kids", "mum", "dad", "birthday", "zoo", "grandma", "wedding",
        ],
    ),
    (
        "work",
        TagColour::Blue,
        &[
            "meeting",
            "client",
            "project",
            "deadline",
            "manager",
            "team",
            "interview",
        ],
    ),
    (
        "health",
        TagColour::Red,
        &[
            "dentist", "doctor", "gp", "jog", "gym", "run", "pharmacy", "sleep",
        ],
    ),
    (
        "money",
        TagColour::Amber,
        &[
            "budget", "bank", "tax", "invoice", "mortgage", "savings", "rent",
        ],
    ),
    (
        "food",
        TagColour::Orange,
        &[
            "recipe",
            "bread",
            "sourdough",
            "dinner",
            "soup",
            "cake",
            "flour",
        ],
    ),
];

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(dir), Some(pass)) = (args.next(), args.next()) else {
        anyhow::bail!("usage: dev_vault <folder> <passphrase>");
    };
    let vault = Vault::new(&dir, MemorySecrets::default());
    let (mut store, _key) = vault.create(Protection::passphrase(&pass))?;

    let set: serde_json::Value = serde_json::from_str(SET)?;
    let notes = set["notes"].as_array().expect("notes");
    let now = burreau_core::now_ms();
    for (i, n) in notes.iter().enumerate() {
        let title = n["title"].as_str().unwrap_or("");
        let body = n["body"].as_str().unwrap_or("");
        let words: Vec<String> = format!("{title} {body}")
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .map(str::to_owned)
            .collect();
        let tags: Vec<&str> = TAGS
            .iter()
            .filter(|(_, _, ws)| ws.iter().any(|w| words.iter().any(|x| x == w)))
            .map(|(t, _, _)| *t)
            .collect();
        let front = if tags.is_empty() {
            String::new()
        } else {
            format!("---\ntags: [{}]\n---\n", tags.join(", "))
        };
        // One note every two and a bit days, going back about seven months.
        let when = now - (i as i64) * 55 * 3_600_000;
        store.import_markdown(&format!("{front}{title}\n\n{body}\n"), when)?;
    }
    for (tag, colour, _) in TAGS {
        store.set_tag_colour(tag, Some(*colour))?;
    }
    println!("{} notes in {dir}", notes.len());
    Ok(())
}
