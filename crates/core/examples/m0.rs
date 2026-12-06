//! M0 numbers (PLAN.md §9): meaning-search quality, speed and memory for every model in models/.
//! Run in release mode: `cargo run --release -p burreau-core --example m0 [model-name…] [--int8]`
//! With model names, only those are measured (one per process gives honest RAM numbers).
//! `--dims=N` keeps the first N dimensions. `--int8` quantises the model's own table to int8 after loading (a quarter of the memory).

#[path = "../tests/common/quality.rs"]
mod quality;

use std::time::Instant;

use burreau_core::embed::{Embedder, QVec, dot_i8, passage_text, split_passages};

fn rss_mb() -> f64 {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .unwrap_or(0.0)
        / 1024.0
}

fn main() {
    let set = quality::load_set();
    let mut dirs: Vec<_> = std::fs::read_dir(quality::models_dir())
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("model.safetensors").exists())
        .collect();
    dirs.sort();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let int8 = args.iter().any(|a| a == "--int8");
    let names: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    if !names.is_empty() {
        dirs.retain(|d| names.iter().any(|n| d.ends_with(n.as_str())));
    }
    let scan_only = args.iter().any(|a| a == "--scan");
    if scan_only {
        dirs.clear();
    }

    for dir in dirs {
        let before = rss_mb();
        let t = Instant::now();
        let mut embedder = Embedder::load(&dir).unwrap();
        if int8 {
            embedder = embedder.quantized();
        }
        if let Some(d) = args.iter().find_map(|a| a.strip_prefix("--dims=")) {
            embedder = embedder.truncated(d.parse().unwrap());
        }
        let load_ms = t.elapsed().as_secs_f64() * 1000.0;
        let ram = rss_mb() - before;

        let mut report = quality::evaluate(&embedder, &set);
        if int8 {
            report.model += " (int8 table)";
        }
        report.print();

        // Throughput on realistic passages (title + ~1 paragraph), single-threaded per call.
        let mut texts = Vec::new();
        for n in &set.notes {
            for p in split_passages(&n.body) {
                texts.push(passage_text(&n.title, &n.body, &p));
            }
        }
        let long: Vec<String> = (0..2000)
            .map(|i| texts[i % texts.len()].repeat(6))
            .collect(); // ~150 words
        let t = Instant::now();
        let mut k = 0;
        for chunk in long.chunks(1) {
            k += embedder.embed(chunk).len();
        }
        let per_passage_us = t.elapsed().as_secs_f64() * 1e6 / k as f64;

        let t = Instant::now();
        for _ in 0..200 {
            std::hint::black_box(embedder.embed_one("animal sanctuary trip last summer"));
        }
        let query_us = t.elapsed().as_secs_f64() * 1e6 / 200.0;

        println!(
            "  load {load_ms:.0} ms · +{ram:.0} MB RAM · {per_passage_us:.0} µs per 150-word passage · {query_us:.1} µs per query"
        );
        println!();
    }

    if !scan_only {
        return;
    }
    // Brute-force scan cost, independent of the model.
    let dim = 256;
    for n in [30_000usize, 300_000] {
        let vecs: Vec<QVec> = (0..n)
            .map(|i| {
                QVec::quantize(
                    &(0..dim)
                        .map(|j| (((i * 31 + j * 17) % 255) as f32 - 127.0) / 127.0)
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        let q = vecs[n / 2].clone();
        let t = Instant::now();
        let reps = 20;
        for _ in 0..reps {
            let mut best = (i32::MIN, 0usize);
            for (i, v) in vecs.iter().enumerate() {
                let s = dot_i8(&q.data, &v.data);
                if s > best.0 {
                    best = (s, i);
                }
            }
            std::hint::black_box(best);
        }
        println!(
            "scan of {n} int8 passage vectors: {:.2} ms (single thread)",
            t.elapsed().as_secs_f64() * 1000.0 / reps as f64
        );
    }
}
