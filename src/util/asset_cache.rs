//! Process-wide sharing of loaded linguistic assets.
//!
//! Every pipeline handle owns its own `Context` over the same bundle, so a
//! `Context`-level cache would miss the point: without a process-wide one,
//! each handle pays a full load of the same model. Each module keeps its own
//! `static` map keyed by [`Context::file_identity`](crate::modules::Context::file_identity);
//! entries are `Weak`, so an asset lives exactly as long as some pipeline
//! uses it.
//!
//! Loads are single-flight per key. A host growing a pool builds its handles
//! concurrently, and a lookup-then-insert cache turns that into a thundering
//! herd: every handle misses before any has interned, and each pays the full
//! load — the copies converge afterwards, but the transient peak is N times
//! the asset and can be gigabytes. Here the first caller loads under the
//! key's own lock and everyone else waits for the result instead.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

// [spec:drt:def:module.asset-cache]
// [spec:drt:req:module.asset-cache.weak]
// [spec:drt:req:module.asset-cache.single-flight]
/// One cache: each key owns a slot whose lock serialises loading, so waiting
/// on one asset never blocks loading another.
pub(crate) type AssetCache<T> = Mutex<HashMap<String, Arc<Mutex<Weak<T>>>>>;

// [spec:drt:req:module.asset-cache.weak]
fn slot<T>(map: &AssetCache<T>, key: String) -> Arc<Mutex<Weak<T>>> {
    let mut map = map.lock().expect("asset cache map lock poisoned");
    // Prune slots whose asset is gone and nobody is loading: a dead Weak with
    // no other Arc to the slot means no caller is inside it.
    map.retain(|_, s| Arc::strong_count(s) > 1 || s.lock().is_ok_and(|w| w.strong_count() > 0));
    Arc::clone(map.entry(key).or_default())
}

// [spec:drt:def:module.asset-cache]
/// The live asset under `key`, if some pipeline holds it — never loads and
/// never waits out a load in flight. The fast path for callers whose load
/// needs async preparation (an mmap) before [`cache_get_or_load`] can run:
/// peek first, prepare only on miss. The race between the peek and the load
/// call is harmless — the load is single-flight either way.
pub(crate) fn cache_peek<T>(map: &AssetCache<T>, key: &str) -> Option<Arc<T>> {
    let map = map.lock().expect("asset cache map lock poisoned");
    let slot = map.get(key)?;
    let weak = slot.try_lock().ok()?;
    weak.upgrade()
}

// [spec:drt:def:module.asset-cache]
// [spec:drt:req:module.asset-cache.weak]
// [spec:drt:req:module.asset-cache.single-flight]
// [spec:drt:req:module.asset-cache.retry]
/// The live asset under `key`, loading it if no caller has yet — or if every
/// pipeline that used it has since dropped it. Concurrent callers for one key
/// wait for the first's load rather than repeating it; a failed load releases
/// the key, so the next caller retries. The wait blocks the thread, so call
/// this where the load itself would be acceptable — a `spawn_blocking`
/// closure, or a constructor already loading synchronously.
#[cfg(feature = "mod-hfst")]
pub(crate) fn cache_get_or_load<T, E>(
    map: &AssetCache<T>,
    key: String,
    load: impl FnOnce() -> Result<Arc<T>, E>,
) -> Result<Arc<T>, E> {
    cache_get_current_or_load(map, key, |_| true, load)
}

// [spec:drt:def:module.asset-cache]
// [spec:drt:req:module.asset-cache.single-flight]
// [spec:drt:req:cg3.vislcg3.cache]
/// As [`cache_get_or_load`], but a live asset that `current` finds out of date
/// is loaded again, and the key gives the new one from then on. Whoever holds
/// the old one keeps it.
pub(crate) fn cache_get_current_or_load<T, E>(
    map: &AssetCache<T>,
    key: String,
    current: impl FnOnce(&T) -> bool,
    load: impl FnOnce() -> Result<Arc<T>, E>,
) -> Result<Arc<T>, E> {
    let slot = slot(map, key);
    let mut weak = slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(live) = weak.upgrade().filter(|live| current(live)) {
        return Ok(live);
    }
    let fresh = load()?;
    *weak = Arc::downgrade(&fresh);
    Ok(fresh)
}

#[cfg(test)]
#[cfg(feature = "mod-hfst")]
mod tests {
    use super::{AssetCache, cache_get_current_or_load, cache_get_or_load, cache_peek};
    use std::convert::Infallible;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier, Mutex};

    fn map() -> AssetCache<String> {
        Mutex::new(std::collections::HashMap::new())
    }

    fn ok(value: &str) -> Result<Arc<String>, Infallible> {
        Ok(Arc::new(value.to_string()))
    }

    // [spec:drt:def:module.asset-cache/test]
    #[test]
    fn loaded_value_is_shared() -> Result<(), String> {
        fn step() -> Vec<Arc<String>> {
            let m = map();
            let a = cache_get_or_load(&m, "k".into(), || ok("v")).unwrap();
            let b = cache_get_or_load(&m, "k".into(), || ok("other")).unwrap();
            vec![a, b]
        }
        the_first_load_is_shared(step())
    }

    fn the_first_load_is_shared(got: Vec<Arc<String>>) -> Result<(), String> {
        match got.as_slice() {
            [a, b] if Arc::ptr_eq(a, b) && **b == "v" => Ok(()),
            other => Err(format!("got {other:?}, not one shared `v`")),
        }
    }

    // [spec:drt:req:module.asset-cache.weak/test]
    #[test]
    fn dropped_entries_expire_and_are_pruned() -> Result<(), String> {
        fn step() -> Vec<String> {
            let m = map();
            drop(cache_get_or_load(&m, "dead".into(), || ok("v")).unwrap());
            let reloaded = cache_get_or_load(&m, "dead".into(), || ok("w")).unwrap();
            let value = reloaded.to_string();
            let _live = cache_get_or_load(&m, "live".into(), || ok("x")).unwrap();
            let held = m.lock().expect("test map lock").len();
            drop(reloaded);
            let _pruned = cache_get_or_load(&m, "live".into(), || ok("y")).unwrap();
            let pruned = m.lock().expect("test map lock").len();
            vec![value, held.to_string(), pruned.to_string()]
        }
        reloaded_then_pruned(step())
    }

    fn reloaded_then_pruned(seen: Vec<String>) -> Result<(), String> {
        if seen == ["w", "2", "1"] {
            Ok(())
        } else {
            Err(format!("got {seen:?}, not a reload of `w`, 2 keys, then 1"))
        }
    }

    // [spec:drt:req:cg3.vislcg3.cache/test]
    #[test]
    fn an_out_of_date_asset_is_loaded_again() -> Result<(), String> {
        fn step() -> Vec<Arc<String>> {
            let m = map();
            let old = cache_get_or_load(&m, "k".into(), || ok("old")).unwrap();
            let new =
                cache_get_current_or_load(&m, "k".into(), |v| v != "old", || ok("new")).unwrap();
            let shared = cache_get_or_load(&m, "k".into(), || ok("other")).unwrap();
            vec![old, new, shared]
        }
        the_new_asset_replaces_the_old(step())
    }

    fn the_new_asset_replaces_the_old(got: Vec<Arc<String>>) -> Result<(), String> {
        match got.as_slice() {
            [old, new, shared] if **old == "old" && **new == "new" && Arc::ptr_eq(shared, new) => {
                Ok(())
            }
            other => Err(format!(
                "got {other:?}, not `old` kept by its holder and `new` shared"
            )),
        }
    }

    // [spec:drt:req:cg3.vislcg3.cache/test]
    #[test]
    fn a_current_asset_is_shared_without_loading() -> Result<(), String> {
        fn step() -> Vec<Result<Arc<String>, &'static str>> {
            let m = map();
            let first = cache_get_or_load(&m, "k".into(), || ok("v")).unwrap();
            let again =
                cache_get_current_or_load(&m, "k".into(), |v| v == "v", || ok("w")).unwrap();
            let failed = cache_get_current_or_load(&m, "k".into(), |_| false, || Err("no"));
            let held = cache_peek(&m, "k").ok_or("nothing live");
            vec![Ok(first), Ok(again), failed, held]
        }
        a_failed_reload_keeps_the_asset(step())
    }

    fn a_failed_reload_keeps_the_asset(
        got: Vec<Result<Arc<String>, &'static str>>,
    ) -> Result<(), String> {
        match got.as_slice() {
            [Ok(first), Ok(again), Err("no"), Ok(held)]
                if Arc::ptr_eq(first, again) && Arc::ptr_eq(first, held) =>
            {
                Ok(())
            }
            other => Err(format!("got {other:?}, not one asset kept throughout")),
        }
    }

    // [spec:drt:req:module.asset-cache.retry/test]
    #[test]
    fn a_failed_load_releases_the_key_for_a_retry() -> Result<(), String> {
        fn step() -> Vec<Result<Arc<String>, &'static str>> {
            let m = map();
            let failed: Result<Arc<String>, &'static str> =
                cache_get_or_load(&m, "k".into(), || Err("no"));
            let retried = cache_get_or_load(&m, "k".into(), || Ok(Arc::new("v".into())));
            vec![failed, retried]
        }
        the_retry_loads(step())
    }

    fn the_retry_loads(got: Vec<Result<Arc<String>, &'static str>>) -> Result<(), String> {
        match got.as_slice() {
            [Err("no"), Ok(v)] if **v == "v" => Ok(()),
            other => Err(format!("got {other:?}, not `no` and then `v`")),
        }
    }

    const CALLERS: usize = 8;

    // [spec:drt:req:module.asset-cache.single-flight/test]
    /// The single-flight property this module exists for: N racing callers of
    /// one key produce ONE load, not N loads that converge afterwards.
    #[test]
    fn racing_callers_share_one_load() -> Result<(), String> {
        /// What each caller got. Each load gives `load N`, N counting the
        /// loads, so a caller that loaded again gets a value of its own.
        fn step() -> Vec<Arc<String>> {
            static MAP: std::sync::LazyLock<AssetCache<String>> =
                std::sync::LazyLock::new(Default::default);
            let loads = Arc::new(AtomicUsize::new(0));
            let barrier = Arc::new(Barrier::new(CALLERS));
            let (results_tx, results_rx) = std::sync::mpsc::channel();

            for _ in 0..CALLERS {
                let loads = Arc::clone(&loads);
                let barrier = Arc::clone(&barrier);
                let results = results_tx.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    let value = cache_get_or_load(&MAP, "k".into(), || {
                        let n = loads.fetch_add(1, Ordering::SeqCst) + 1;
                        std::thread::sleep(std::time::Duration::from_millis(50));
                        Ok::<_, Infallible>(Arc::new(format!("load {n}")))
                    })
                    .unwrap();
                    let _ = results.send(value);
                });
            }
            drop(results_tx);

            // Joining a thread stuck in the load would hang the test; a wait
            // with a timeout fails it.
            let wait = std::time::Duration::from_secs(10);
            (0..CALLERS)
                .map(|_| {
                    results_rx
                        .recv_timeout(wait)
                        .expect("every caller gets the value")
                })
                .collect()
        }
        every_caller_shares_one_load(step())
    }

    fn every_caller_shares_one_load(got: Vec<Arc<String>>) -> Result<(), String> {
        let shared = got.first().ok_or("no caller got a value")?;
        if got.len() == CALLERS
            && **shared == "load 1"
            && got.iter().all(|v| Arc::ptr_eq(v, shared))
        {
            Ok(())
        } else {
            Err(format!("got {got:?}, not one load every caller shares"))
        }
    }
}
