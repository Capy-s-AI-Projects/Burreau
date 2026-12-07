//! The embedding model and the background indexer (PLAN.md §3b).
//!
//! - The model loads on first use and is dropped after [`IDLE_UNLOAD`] without use, so the app's
//!   resting memory doesn't include it.
//! - Notes are embedded on a background thread [`DEBOUNCE`] after the last change, in small
//!   batches that hold the store only briefly, so typing and searching are never blocked for long.
//! - Without a model (not bundled, not found) meaning search is simply off; word search works.

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use burreau_core::embed::Embedder;
use tauri::{AppHandle, Emitter, Manager};

use crate::AppState;

/// Wait this long after the last change before embedding.
const DEBOUNCE: Duration = Duration::from_secs(2);
/// Drop the model after this long unused.
const IDLE_UNLOAD: Duration = Duration::from_secs(5 * 60);

/// [`IDLE_UNLOAD`], or `BURREAU_MODEL_IDLE_SECS` (for measuring memory after an unload).
fn idle_unload() -> Duration {
    std::env::var("BURREAU_MODEL_IDLE_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .map_or(IDLE_UNLOAD, Duration::from_secs)
}
/// Notes embedded per turn of the store lock.
const BATCH: usize = 8;

/// Gives memory freed since the last call back to the OS (see the allocator in lib.rs).
pub fn release_memory() {
    // SAFETY: mi_collect only takes the allocator's own locks; it is safe from any thread.
    #[cfg(target_os = "macos")]
    unsafe {
        libmimalloc_sys::mi_collect(true)
    };
}

pub struct Meaning {
    dir: Option<PathBuf>,
    model: Mutex<Option<Arc<Embedder>>>,
    last_used: Mutex<Instant>,
    /// When the notes last changed, while that change is waiting to be embedded.
    changed: Mutex<Option<Instant>>,
    wake: Condvar,
}

impl Meaning {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            model: Mutex::new(None),
            last_used: Mutex::new(Instant::now()),
            changed: Mutex::new(None),
            wake: Condvar::new(),
        }
    }

    pub fn available(&self) -> bool {
        self.dir.is_some()
    }

    /// The model, loaded if needed. `None` without a model or if it fails to load.
    pub fn get(&self) -> Option<Arc<Embedder>> {
        let dir = self.dir.as_ref()?;
        *self.last_used.lock().unwrap_or_else(|p| p.into_inner()) = Instant::now();
        let mut model = self.model.lock().unwrap_or_else(|p| p.into_inner());
        if model.is_none() {
            let t = Instant::now();
            match Embedder::load(dir) {
                Ok(m) => {
                    log::info!("embedding model loaded in {} ms", t.elapsed().as_millis());
                    *model = Some(Arc::new(m));
                    release_memory(); // what reading the tokenizer used
                }
                Err(e) => {
                    log::error!("embedding model failed to load: {e:#}");
                    return None;
                }
            }
        }
        model.clone()
    }

    /// The notes changed: embed them once the user pauses.
    pub fn changed(&self) {
        *self.changed.lock().unwrap_or_else(|p| p.into_inner()) = Some(Instant::now());
        self.wake.notify_one();
    }

    /// Embed what is pending straight away (after unlocking).
    pub fn changed_now(&self) {
        *self.changed.lock().unwrap_or_else(|p| p.into_inner()) =
            Instant::now().checked_sub(DEBOUNCE);
        self.wake.notify_one();
    }

    fn unload_if_idle(&self) {
        let idle = self
            .last_used
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .elapsed();
        if idle >= idle_unload() {
            let mut model = self.model.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(m) = model.take() {
                drop(m); // a search may still hold it; then it goes when that search ends
                release_memory();
                log::info!("embedding model unloaded after {} s idle", idle.as_secs());
            }
        }
    }

    /// Starts the background indexer.
    pub fn spawn(app: AppHandle, me: Arc<Meaning>) {
        if !me.available() {
            return;
        }
        std::thread::Builder::new()
            .name("burreau-indexer".into())
            .spawn(move || me.run(&app))
            .expect("starting the indexer thread");
    }

    fn run(&self, app: &AppHandle) {
        let mut changed = self.changed.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            let timeout = match *changed {
                Some(t) => DEBOUNCE.saturating_sub(t.elapsed()),
                // Wake now and then to unload the model.
                None => idle_unload().min(Duration::from_secs(60)),
            };
            if timeout.is_zero() {
                *changed = None;
                drop(changed);
                self.index_pending(app);
                changed = self.changed.lock().unwrap_or_else(|p| p.into_inner());
                continue;
            }
            changed = self
                .wake
                .wait_timeout(changed, timeout)
                .unwrap_or_else(|p| p.into_inner())
                .0;
            if changed.is_none() {
                self.unload_if_idle();
            }
        }
    }

    fn index_pending(&self, app: &AppHandle) {
        let state = app.state::<AppState>();
        let mut done = 0;
        loop {
            let Some(emb) = self.get() else { return };
            let n = {
                let mut guard = state.store.lock().unwrap_or_else(|p| p.into_inner());
                let Some(store) = guard.as_mut() else { return }; // locked meanwhile
                match store.embed_pending(&emb, BATCH) {
                    Ok(n) => n,
                    Err(e) => {
                        log::error!("embedding failed: {e:#}");
                        return;
                    }
                }
            };
            if n == 0 {
                break;
            }
            done += n;
            // Let a waiting search or save take the store between batches.
            std::thread::sleep(Duration::from_millis(1));
        }
        if done > 0 {
            log::info!("embedded {done} notes");
            // The interface refreshes its results and related notes.
            let _ = app.emit("notes-embedded", done);
        }
    }
}
