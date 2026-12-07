//! Builds the model the app ships from the full one:
//! `cargo run --release -p burreau-core --example shrink_model [src] [dst]`
//! (defaults: models/potion-base-32M → models/potion-base-32M-256d-int8).

use std::path::PathBuf;

use burreau_core::embed::{APP_DIMS, APP_MODEL, shrink_model};

fn main() -> anyhow::Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models");
    let mut args = std::env::args().skip(1);
    let src = args
        .next()
        .map_or_else(|| root.join("potion-base-32M"), PathBuf::from);
    let dst = args
        .next()
        .map_or_else(|| root.join(APP_MODEL), PathBuf::from);
    shrink_model(&src, &dst, APP_DIMS)?;
    let size = std::fs::metadata(dst.join("model.safetensors"))?.len();
    println!("wrote {} ({:.1} MB)", dst.display(), size as f64 / 1e6);
    Ok(())
}
