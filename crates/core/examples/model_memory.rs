//! How much memory the embedding model costs, loaded and after unloading (macOS only: uses
//! `footprint`, the number Activity Monitor shows). Runs with mimalloc and collects after loading
//! and unloading, as the app does (src-tauri/src/meaning.rs):
//! `cargo run --release -p burreau-core --example model_memory`

use std::path::Path;
use std::time::Instant;

use burreau_core::embed::{APP_MODEL, Embedder};

#[cfg(target_os = "macos")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn collect() {
    // SAFETY: mi_collect only takes the allocator's own locks.
    #[cfg(target_os = "macos")]
    unsafe {
        libmimalloc_sys::mi_collect(true)
    };
}

/// The process's physical footprint as `footprint` prints it ("12 MB").
fn footprint() -> String {
    let out = std::process::Command::new("footprint")
        .args(["-p", &std::process::id().to_string()])
        .output();
    let Ok(out) = out else {
        return "? (needs macOS)".into();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|l| l.split("Footprint:").nth(1))
        .map(|v| v.split_whitespace().take(2).collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|| "?".into())
}

fn main() -> anyhow::Result<()> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../models")
        .join(APP_MODEL);
    println!("before loading:   {}", footprint());
    let t = Instant::now();
    let emb = Embedder::load(&dir)?;
    collect();
    println!("loaded in {} ms", t.elapsed().as_millis());
    let texts: Vec<String> = (0..1000)
        .map(|i| format!("Note {i}: went to the zoo with the kids and saw the red pandas"))
        .collect();
    emb.embed(&texts);
    collect();
    println!("loaded, after use: {}", footprint());
    drop(emb);
    collect();
    println!("after unloading:  {}", footprint());
    Ok(())
}
