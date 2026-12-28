//! Zero-`yield_now` persistent Condvar worker pool for all daily and monthly simulation barriers.
//!
//! Why this exists instead of Rayon on hot sub-millisecond daily and monthly barriers:
//! - Rayon's `WorkerThread::wait_until_cold` executes `32 × std::thread::yield_now()` (`swtch_pri`
//!   syscall on macOS) at the end of every parallel barrier, creating tens of seconds of kernel
//!   scheduling storm across 100,000+ daily and monthly barriers.
//! - Running a single unified P-core worker pool (caller as Worker 0 + `N - 1` persistent Condvar
//!   helpers) avoids dual-pool oversubscription, keeps one warm thread-local Lua VM per worker
//!   across all months, propagates `DailyPhaseToken` cleanly across every thread, falls back
//!   inline on nested or concurrent calls (zero deadlocks in parallel tests), and has ZERO
//!   `yield_now()` and ZERO user-space busy-spin.
//!
//! Hard invariants:
//! - Pure Rust std synchronization only; zero floats, zero hash collections.
//! - Exact input-index output ordering and lowest-index error determinism (`1T == NT` bit-exact).

use std::any::Any;
use std::cell::UnsafeCell;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, TryLockError};
use std::thread::{self, JoinHandle};

use crate::v2::policy_host::DailyPhaseToken;

/// P-core thread budget (`RAYON_NUM_THREADS` override first).
fn resolve_pool_num_threads() -> usize {
    let env_threads = std::env::var("RAYON_NUM_THREADS")
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .filter(|&n| n >= 1);
    env_threads.unwrap_or_else(|| {
        let avail = thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        // Hybrid Apple Silicon (e.g. 8P+2E) stays strictly on P-cores to avoid E-core barrier stalls.
        if avail >= 10 {
            (avail - 4).clamp(4, 8)
        } else if avail >= 6 {
            (avail - 2).clamp(2, 6)
        } else {
            avail.max(1)
        }
    })
}

/// Disjoint per-index output slot: each `idx in 0..len` is claimed by strictly one thread via
/// `AtomicUsize::fetch_add(1, Ordering::Relaxed)` and published via the `remaining == 0`
/// `AcqRel`/`Acquire` barrier before the caller reads any slot.
struct SyncSlot<R>(UnsafeCell<Option<R>>);

// SAFETY: Every slot index is written by at most one thread (enforced by unique `fetch_add(1)`
// index assignment), and the caller only reads slots after all helper workers have synchronized
// through `SharedPoolState::remaining` (`Ordering::AcqRel` -> `Ordering::Acquire`).
unsafe impl<R: Send> Sync for SyncSlot<R> {}

struct JobFrame<'a, T, R, F> {
    items: &'a [T],
    f: &'a F,
    slots: &'a [SyncSlot<R>],
    next_idx: AtomicUsize,
    panicked: AtomicBool,
    first_panic: Mutex<Option<Box<dyn Any + Send + 'static>>>,
    daily_tok: DailyPhaseToken,
}

struct MutJobFrame<'a, T, E, F> {
    base_ptr: *mut T,
    len: usize,
    f: &'a F,
    err_slots: &'a [SyncSlot<E>],
    next_idx: AtomicUsize,
    panicked: AtomicBool,
    first_panic: Mutex<Option<Box<dyn Any + Send + 'static>>>,
    daily_tok: DailyPhaseToken,
    _marker: PhantomData<&'a mut [T]>,
}

// SAFETY: Each `idx in 0..len` is claimed exclusively by one thread via `fetch_add(1)`, so
// `&mut *base_ptr.add(idx)` produces strictly disjoint `&mut T` references (`T: Send`).
unsafe impl<T: Send, E: Send, F: Sync> Sync for MutJobFrame<'_, T, E, F> {}

#[derive(Clone, Copy)]
struct RawJob {
    ctx: *const (),
    run_worker: unsafe fn(*const ()),
}

// SAFETY: `RawJob` points to a stack-pinned `JobFrame<'_, T, R, F>` whose contents are all `Sync`
// (`T: Sync`, `F: Sync`, `SyncSlot<R>: Sync`, atomics, `Mutex`, `DailyPhaseToken`). The caller's
// `CallerWaitGuard` strictly waits until `remaining == 0` (every helper that observed this `RawJob`
// has returned from `run_worker` and synchronized via `remaining`) before `JobFrame` can drop.
unsafe impl Send for RawJob {}

struct StartState {
    epoch: u64,
    active_helpers: usize,
    joined_helpers: usize,
    job: Option<RawJob>,
    shutdown: bool,
}

struct SharedPoolState {
    start_mu: Mutex<StartState>,
    start_cv: Condvar,
    remaining: AtomicUsize,
    done_mu: Mutex<()>,
    done_cv: Condvar,
}

struct DailyPool {
    num_threads: usize,
    num_helpers: usize,
    dispatch_lock: Mutex<()>,
    shared: Arc<SharedPoolState>,
    handles: Vec<JoinHandle<()>>,
}

impl DailyPool {
    fn new(num_threads: usize) -> Self {
        let num_threads = num_threads.max(1);
        let num_helpers = num_threads - 1;
        let shared = Arc::new(SharedPoolState {
            start_mu: Mutex::new(StartState {
                epoch: 0,
                active_helpers: 0,
                joined_helpers: 0,
                job: None,
                shutdown: false,
            }),
            start_cv: Condvar::new(),
            remaining: AtomicUsize::new(0),
            done_mu: Mutex::new(()),
            done_cv: Condvar::new(),
        });

        let mut handles = Vec::with_capacity(num_helpers);
        for idx in 1..=num_helpers {
            let worker_shared = Arc::clone(&shared);
            let handle = thread::Builder::new()
                .name(format!("sc-sim-worker-{idx}"))
                .spawn(move || helper_worker_loop(worker_shared))
                .expect("failed to spawn StarCompany sim worker thread");
            handles.push(handle);
        }

        Self {
            num_threads,
            num_helpers,
            dispatch_lock: Mutex::new(()),
            shared,
            handles,
        }
    }

    /// Dispatch a synchronous `RawJob` across `active_helpers` helper threads + caller as Worker 0,
    /// guaranteeing via RAII wait guard that all helpers finish before returning.
    unsafe fn dispatch_raw_job(
        &self,
        daily_tok: &DailyPhaseToken,
        active_helpers: usize,
        raw_job: RawJob,
    ) {
        daily_tok.suspend_during(|| {
            let shared = &self.shared;
            {
                let mut st = shared.start_mu.lock().unwrap_or_else(|e| e.into_inner());
                // Stored while holding `start_mu`; unlock Release -> helper lock Acquire guarantees
                // every woken helper observes `remaining == active_helpers` before `fetch_sub`.
                shared.remaining.store(active_helpers, Ordering::Relaxed);
                st.job = Some(raw_job);
                st.active_helpers = active_helpers;
                st.joined_helpers = 0;
                st.epoch = st.epoch.wrapping_add(1);
                if active_helpers >= self.num_helpers {
                    shared.start_cv.notify_all();
                } else {
                    for _ in 0..active_helpers {
                        shared.start_cv.notify_one();
                    }
                }
            }

            // RAII wait guard guarantees all helpers complete and synchronize BEFORE the caller's
            // stack-pinned frame can ever be dropped, even on unexpected unwind.
            struct CallerWaitGuard<'a> {
                shared: &'a SharedPoolState,
            }
            impl Drop for CallerWaitGuard<'_> {
                fn drop(&mut self) {
                    if self.shared.remaining.load(Ordering::Acquire) != 0 {
                        let mut g = self
                            .shared
                            .done_mu
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        while self.shared.remaining.load(Ordering::Acquire) != 0 {
                            g = self
                                .shared
                                .done_cv
                                .wait(g)
                                .unwrap_or_else(|e| e.into_inner());
                        }
                    }
                }
            }
            let _wait_guard = CallerWaitGuard { shared };

            // Caller participates immediately as Worker 0 (with `daily_tok.run` inside `run_worker`).
            // SAFETY: Caller keeps `raw_job.ctx` alive until `_wait_guard` finishes.
            unsafe {
                (raw_job.run_worker)(raw_job.ctx);
            }
            // `_wait_guard` drops here, blocking directly on `done_cv` if `remaining > 0`.
        });
    }

    fn par_map<T: Sync, R: Send, F: Fn(&T) -> R + Sync>(&self, items: &[T], f: F) -> Vec<R> {
        let len = items.len();
        if len == 0 {
            return Vec::new();
        }
        if len < 2 || self.num_threads <= 1 {
            return items.iter().map(f).collect();
        }
        let dispatch_guard = match self.dispatch_lock.try_lock() {
            Ok(g) => g,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => {
                // Nested re-entrant call or concurrent caller already owns the pool:
                // run directly inline with zero deadlock and zero blocking.
                return items.iter().map(f).collect();
            }
        };

        let daily_tok = DailyPhaseToken::capture();
        let slots: Vec<SyncSlot<R>> = (0..len).map(|_| SyncSlot(UnsafeCell::new(None))).collect();
        let frame = JobFrame {
            items,
            f: &f,
            slots: &slots,
            next_idx: AtomicUsize::new(0),
            panicked: AtomicBool::new(false),
            first_panic: Mutex::new(None),
            daily_tok: daily_tok.clone(),
        };

        let active_helpers = (len - 1).min(self.num_helpers);
        let raw_job = RawJob {
            ctx: (&frame as *const JobFrame<'_, T, R, F>).cast::<()>(),
            run_worker: run_job_on_thread::<T, R, F>,
        };

        // SAFETY: `frame` and `slots` live on this stack strictly beyond `dispatch_raw_job`.
        unsafe {
            self.dispatch_raw_job(&daily_tok, active_helpers, raw_job);
        }

        // All helpers have finished and synchronized; release dispatch lock cleanly before checking panic.
        drop(dispatch_guard);

        if let Some(payload) = frame
            .first_panic
            .into_inner()
            .unwrap_or_else(|e| e.into_inner())
        {
            std::panic::resume_unwind(payload);
        }

        slots
            .into_iter()
            .map(|s| s.0.into_inner().expect("daily_pool output slot populated"))
            .collect()
    }

    fn par_try_for_each_mut<T: Send, E: Send, F: Fn(&mut T) -> Result<(), E> + Sync>(
        &self,
        items: &mut [T],
        f: F,
    ) -> Result<(), E> {
        let len = items.len();
        if len == 0 {
            return Ok(());
        }
        if len < 2 || self.num_threads <= 1 {
            for item in items.iter_mut() {
                f(item)?;
            }
            return Ok(());
        }
        let dispatch_guard = match self.dispatch_lock.try_lock() {
            Ok(g) => g,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => {
                for item in items.iter_mut() {
                    f(item)?;
                }
                return Ok(());
            }
        };

        let daily_tok = DailyPhaseToken::capture();
        let err_slots: Vec<SyncSlot<E>> = (0..len).map(|_| SyncSlot(UnsafeCell::new(None))).collect();
        let frame = MutJobFrame {
            base_ptr: items.as_mut_ptr(),
            len,
            f: &f,
            err_slots: &err_slots,
            next_idx: AtomicUsize::new(0),
            panicked: AtomicBool::new(false),
            first_panic: Mutex::new(None),
            daily_tok: daily_tok.clone(),
            _marker: PhantomData,
        };

        let active_helpers = (len - 1).min(self.num_helpers);
        let raw_job = RawJob {
            ctx: (&frame as *const MutJobFrame<'_, T, E, F>).cast::<()>(),
            run_worker: run_mut_job_on_thread::<T, E, F>,
        };

        // SAFETY: `frame`, `err_slots`, and `items` remain exclusively borrowed until
        // `dispatch_raw_job` completes and all helpers have exited `run_mut_job_on_thread`.
        unsafe {
            self.dispatch_raw_job(&daily_tok, active_helpers, raw_job);
        }

        drop(dispatch_guard);

        if let Some(payload) = frame
            .first_panic
            .into_inner()
            .unwrap_or_else(|e| e.into_inner())
        {
            std::panic::resume_unwind(payload);
        }

        for slot in err_slots {
            if let Some(err) = slot.0.into_inner() {
                return Err(err);
            }
        }
        Ok(())
    }
}

impl Drop for DailyPool {
    fn drop(&mut self) {
        if self.handles.is_empty() {
            return;
        }
        {
            let mut st = self
                .shared
                .start_mu
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            st.shutdown = true;
            self.shared.start_cv.notify_all();
        }
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

unsafe fn run_job_on_thread<T: Sync, R: Send, F: Fn(&T) -> R + Sync>(ctx: *const ()) {
    // SAFETY: Caller keeps `JobFrame` alive until every worker returns from this function.
    let frame = unsafe { &*(ctx as *const JobFrame<'_, T, R, F>) };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        frame.daily_tok.run(|| {
            let len = frame.items.len();
            loop {
                if frame.panicked.load(Ordering::Relaxed) {
                    break;
                }
                let idx = frame.next_idx.fetch_add(1, Ordering::Relaxed);
                if idx >= len {
                    break;
                }
                let out = (frame.f)(&frame.items[idx]);
                // SAFETY: `fetch_add(1)` grants exclusive ownership of slot `idx` to this thread.
                unsafe {
                    *frame.slots[idx].0.get() = Some(out);
                }
            }
        });
    }));
    if let Err(payload) = res {
        frame.panicked.store(true, Ordering::Relaxed);
        let mut slot = frame.first_panic.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            *slot = Some(payload);
        }
    }
}

unsafe fn run_mut_job_on_thread<T: Send, E: Send, F: Fn(&mut T) -> Result<(), E> + Sync>(
    ctx: *const (),
) {
    // SAFETY: Caller keeps `MutJobFrame` and underlying slice alive until every worker exits.
    let frame = unsafe { &*(ctx as *const MutJobFrame<'_, T, E, F>) };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        frame.daily_tok.run(|| {
            let len = frame.len;
            loop {
                if frame.panicked.load(Ordering::Relaxed) {
                    break;
                }
                let idx = frame.next_idx.fetch_add(1, Ordering::Relaxed);
                if idx >= len {
                    break;
                }
                // SAFETY: `fetch_add(1)` grants exclusive access to element `idx` and `err_slots[idx]`.
                let item = unsafe { &mut *frame.base_ptr.add(idx) };
                if let Err(err) = (frame.f)(item) {
                    unsafe {
                        *frame.err_slots[idx].0.get() = Some(err);
                    }
                }
            }
        });
    }));
    if let Err(payload) = res {
        frame.panicked.store(true, Ordering::Relaxed);
        let mut slot = frame.first_panic.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            *slot = Some(payload);
        }
    }
}

fn execute_helper_job(shared: &SharedPoolState, job: RawJob) {
    struct HelperDoneGuard<'a> {
        shared: &'a SharedPoolState,
    }
    impl Drop for HelperDoneGuard<'_> {
        fn drop(&mut self) {
            if self.shared.remaining.fetch_sub(1, Ordering::AcqRel) == 1 {
                let _g = self
                    .shared
                    .done_mu
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                self.shared.done_cv.notify_one();
            }
        }
    }
    let _done_guard = HelperDoneGuard { shared };
    // SAFETY: Caller's `CallerWaitGuard` blocks until `_done_guard` drops and `remaining == 0`.
    unsafe {
        (job.run_worker)(job.ctx);
    }
}

fn helper_worker_loop(shared: Arc<SharedPoolState>) {
    let mut seen_epoch = 0u64;
    loop {
        let raw_job = {
            let mut st = shared.start_mu.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if st.shutdown {
                    return;
                }
                if st.epoch != seen_epoch {
                    seen_epoch = st.epoch;
                    if st.joined_helpers < st.active_helpers {
                        if let Some(job) = st.job {
                            st.joined_helpers += 1;
                            break job;
                        }
                    }
                }
                st = shared.start_cv.wait(st).unwrap_or_else(|e| e.into_inner());
            }
        };
        execute_helper_job(&shared, raw_job);
    }
}

static DAILY_POOL: OnceLock<DailyPool> = OnceLock::new();

#[inline]
fn daily_pool() -> &'static DailyPool {
    DAILY_POOL.get_or_init(|| DailyPool::new(resolve_pool_num_threads()))
}

#[inline]
pub(crate) fn current_num_threads() -> usize {
    daily_pool().num_threads
}

pub(crate) fn daily_par_map<T: Sync, R: Send, F: Fn(&T) -> R + Sync>(items: &[T], f: F) -> Vec<R> {
    daily_pool().par_map(items, f)
}

pub(crate) fn daily_par_try_map<T: Sync, R: Send, E: Send, F: Fn(&T) -> Result<R, E> + Sync>(
    items: &[T],
    f: F,
) -> Result<Vec<R>, E> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let pool = daily_pool();
    if items.len() < 2 || pool.num_threads <= 1 {
        return items.iter().map(f).collect();
    }
    // Evaluate in parallel then fold in strict ascending index order so the lowest-index error
    // always wins deterministically (`1T == NT` identical!).
    let raw: Vec<Result<R, E>> = pool.par_map(items, f);
    raw.into_iter().collect()
}

#[allow(dead_code)]
pub(crate) fn daily_par_filter_map<T: Sync, R: Send, F: Fn(&T) -> Option<R> + Sync>(
    items: &[T],
    f: F,
) -> Vec<R> {
    if items.is_empty() {
        return Vec::new();
    }
    let pool = daily_pool();
    if items.len() < 2 || pool.num_threads <= 1 {
        return items.iter().filter_map(f).collect();
    }
    pool.par_map(items, f).into_iter().flatten().collect()
}

#[allow(dead_code)]
pub(crate) fn daily_par_for_each<T: Sync, F: Fn(&T) + Sync>(items: &[T], f: F) {
    let _ = daily_par_map(items, f);
}

#[allow(dead_code)]
pub(crate) fn daily_par_for_each_mut<T: Send, F: Fn(&mut T) + Sync>(items: &mut [T], f: F) {
    let _ = daily_pool().par_try_for_each_mut(items, |item| -> Result<(), ()> {
        f(item);
        Ok(())
    });
}

#[allow(dead_code)]
pub(crate) fn daily_par_try_for_each_mut<T: Send, E: Send, F: Fn(&mut T) -> Result<(), E> + Sync>(
    items: &mut [T],
    f: F,
) -> Result<(), E> {
    daily_pool().par_try_for_each_mut(items, f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    #[test]
    fn daily_par_map_preserves_exact_order_across_sizes() {
        let local_pool = DailyPool::new(4);
        for &n in &[0usize, 1, 2, 3, 7, 16, 100] {
            let input: Vec<i64> = (0..n as i64).collect();
            let expected: Vec<i64> = input.iter().map(|&x| x * x + 3 * x + 1).collect();

            let out_global = daily_par_map(&input, |&x| x * x + 3 * x + 1);
            assert_eq!(out_global, expected, "global daily_par_map mismatch for n={n}");

            let out_local = local_pool.par_map(&input, |&x| x * x + 3 * x + 1);
            assert_eq!(out_local, expected, "local 4T pool mismatch for n={n}");
        }
    }

    #[test]
    fn daily_par_try_map_propagates_ok_and_deterministic_lowest_index_err() {
        let input: Vec<usize> = (0..32).collect();
        let ok_res: Result<Vec<usize>, usize> = daily_par_try_map(&input, |&x| Ok(x * 10));
        assert_eq!(
            ok_res.unwrap(),
            (0..32).map(|x| x * 10).collect::<Vec<_>>()
        );

        let err_res: Result<Vec<usize>, usize> = daily_par_try_map(&input, |&x| {
            if x == 5 || x == 19 || x == 29 {
                Err(x)
            } else {
                Ok(x)
            }
        });
        assert_eq!(err_res, Err(5));

        // Dedicated 4T pool error determinism check even if `RAYON_NUM_THREADS=1`.
        let local_pool = DailyPool::new(4);
        let raw: Vec<Result<usize, usize>> = local_pool.par_map(&input, |&x| {
            if x == 3 || x == 27 {
                Err(x)
            } else {
                Ok(x)
            }
        });
        assert_eq!(raw.into_iter().collect::<Result<Vec<_>, _>>(), Err(3));
    }

    #[test]
    fn daily_par_map_handles_nested_reentrancy_without_deadlock() {
        let outer: Vec<usize> = (0..12).collect();
        let out = daily_par_map(&outer, |&i| {
            let inner: Vec<usize> = (0..8).map(|j| i * 100 + j).collect();
            let sub = daily_par_map(&inner, |&v| v * 2);
            sub.into_iter().sum::<usize>()
        });
        let expected: Vec<usize> = (0..12)
            .map(|i| (0..8).map(|j| (i * 100 + j) * 2).sum())
            .collect();
        assert_eq!(out, expected);
    }

    #[test]
    fn daily_par_map_is_safe_under_eight_concurrent_callers() {
        const THREADS: usize = 8;
        const ITERS: usize = 40;
        let barrier = Arc::new(Barrier::new(THREADS));
        let mut joins = Vec::with_capacity(THREADS);
        for tid in 0..THREADS {
            let b = Arc::clone(&barrier);
            joins.push(thread::spawn(move || {
                b.wait();
                for iter in 0..ITERS {
                    let items: Vec<usize> = (0..19).map(|k| tid * 1_000 + iter * 20 + k).collect();
                    let res = daily_par_map(&items, |&v| v * 3 + 7);
                    let exp: Vec<usize> = items.iter().map(|&v| v * 3 + 7).collect();
                    assert_eq!(res, exp);

                    let try_res: Result<Vec<usize>, usize> =
                        daily_par_try_map(&items, |&v| Ok(v + 1));
                    assert_eq!(try_res.unwrap(), items.iter().map(|&v| v + 1).collect::<Vec<_>>());
                }
            }));
        }
        for j in joins {
            j.join().expect("concurrent caller thread panicked");
        }
    }

    #[test]
    fn daily_pool_propagates_worker_panic_and_recovers_cleanly() {
        let local_pool = DailyPool::new(4);
        let items: Vec<usize> = (0..24).collect();
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            local_pool.par_map(&items, |&x| {
                if x == 13 {
                    panic!("synthetic worker panic at 13");
                }
                x + 1
            })
        }));
        assert!(caught.is_err(), "worker panic must propagate to caller");

        // Pool must remain completely healthy and parallel after recovering from a caught panic!
        let after = local_pool.par_map(&items, |&x| x * 2);
        assert_eq!(after, (0..24).map(|x| x * 2).collect::<Vec<_>>());
    }

    #[test]
    fn daily_pool_propagates_daily_phase_token_across_all_workers() {
        let local_pool = DailyPool::new(4);
        let items: Vec<usize> = (0..32).collect();
        let (flags, lua_calls) = crate::v2::policy_host::run_in_daily_sim_phase(|| {
            local_pool.par_map(&items, |_| crate::v2::policy_host::is_in_daily_sim_phase())
        });
        assert!(
            flags.iter().all(|&f| f),
            "every worker must observe active DailyPhaseToken"
        );
        assert_eq!(lua_calls, 0);
        assert!(!crate::v2::policy_host::is_in_daily_sim_phase());
    }

    #[test]
    fn daily_par_for_each_mut_and_try_mut_are_deterministic_and_panic_safe() {
        let local_pool = DailyPool::new(4);
        let mut data: Vec<i64> = (0..37).collect();
        let res: Result<(), usize> = local_pool.par_try_for_each_mut(&mut data, |v| {
            *v = *v * 5 + 3;
            Ok(())
        });
        assert!(res.is_ok());
        assert_eq!(data, (0..37).map(|x| x * 5 + 3).collect::<Vec<_>>());

        let mut err_data: Vec<usize> = (0..32).collect();
        let err: Result<(), usize> = local_pool.par_try_for_each_mut(&mut err_data, |v| {
            if *v == 4 || *v == 17 || *v == 29 {
                Err(*v)
            } else {
                *v += 100;
                Ok(())
            }
        });
        assert_eq!(err, Err(4), "lowest-index error must win deterministically");

        let mut panic_data: Vec<usize> = (0..20).collect();
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = local_pool.par_try_for_each_mut(&mut panic_data, |v| -> Result<(), ()> {
                if *v == 11 {
                    panic!("synthetic mut worker panic");
                }
                *v *= 2;
                Ok(())
            });
        }));
        assert!(caught.is_err());

        // Pool recovers cleanly for subsequent mutable work.
        let mut after: Vec<usize> = (0..16).collect();
        let _ = local_pool.par_try_for_each_mut(&mut after, |v| -> Result<(), ()> {
            *v += 1;
            Ok(())
        });
        assert_eq!(after, (1..17).collect::<Vec<_>>());

        // Filter-map preserves ascending order.
        let src: Vec<usize> = (0..25).collect();
        let evens = daily_par_filter_map(&src, |&x| (x % 2 == 0).then_some(x * 10));
        assert_eq!(
            evens,
            (0..25)
                .filter(|x| x % 2 == 0)
                .map(|x| x * 10)
                .collect::<Vec<_>>()
        );
    }
}
