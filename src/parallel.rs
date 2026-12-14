//! Deterministic data parallelism for the simulation tick.
//!
//! Work is split into chunks over a shared worker pool, but every item is
//! computed from read-only inputs into its own output, and results are
//! applied in a fixed order afterwards. So a tick gives the same state with
//! 1 thread or N: the thread count is a speed setting, never a behavior one.
use rayon::prelude::*;
use std::sync::{Arc, RwLock};

/// `0` means one thread per available core.
static POOL: RwLock<Option<(usize, Arc<rayon::ThreadPool>)>> = RwLock::new(None);

fn build(threads: usize) -> Arc<rayon::ThreadPool> {
    Arc::new(
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|i| format!("ignis-sim-{i}"))
            .build()
            .expect("simulation thread pool"),
    )
}

fn available() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// The pool, built on first use with one thread per core.
fn pool() -> Arc<rayon::ThreadPool> {
    if let Some((_, p)) = &*POOL.read().unwrap_or_else(|e| e.into_inner()) {
        return p.clone();
    }
    let mut g = POOL.write().unwrap_or_else(|e| e.into_inner());
    // IGNIS_SIM_THREADS sets the starting count (0 or unset: one per core).
    let setting = std::env::var("IGNIS_SIM_THREADS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let n = if setting == 0 { available() } else { setting };
    g.get_or_insert_with(|| (setting, build(n))).1.clone()
}

/// Sets the simulation thread count: `0` for one per core, `1` for none.
pub fn set_threads(threads: usize) {
    let n = if threads == 0 { available() } else { threads };
    *POOL.write().unwrap_or_else(|e| e.into_inner()) = Some((threads, build(n)));
}

/// The requested setting (`0` is automatic) and the threads actually used.
pub fn threads() -> (usize, usize) {
    let p = pool();
    let setting = POOL
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map_or(0, |(s, _)| *s);
    (setting, p.current_num_threads())
}

/// The setting, the threads in use and the machine's cores.
pub fn inspect() -> serde_json::Value {
    let (setting, threads) = threads();
    serde_json::json!({"setting": setting, "threads": threads, "cores": available()})
}

/// Runs `f` on every item, each with its own mutable item. Items must not
/// depend on one another through anything but the read-only data `f` captures.
pub fn for_each_mut<T: Send>(items: &mut [T], f: impl Fn(&mut T) + Sync + Send) {
    let p = pool();
    if p.current_num_threads() <= 1 || items.len() < 2 {
        items.iter_mut().for_each(f);
        return;
    }
    p.install(|| items.par_iter_mut().with_min_len(1).for_each(f));
}

/// Maps every item to a result, in item order.
pub fn map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync + Send) -> Vec<R> {
    let p = pool();
    if p.current_num_threads() <= 1 || items.len() < 2 {
        return items.iter().map(f).collect();
    }
    p.install(|| items.par_iter().with_min_len(1).map(f).collect())
}
