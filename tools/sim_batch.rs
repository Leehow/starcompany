//! rustc --edition 2021 -O tools/sim_batch.rs -o sim_batch
//! ./sim_batch target/release/examples/policy_lab 120 output-dir seed1 seed2 ...
//! SC_THREADS sets a total CPU budget. SC_PER_MAP overrides automatic allocation.
//! SC_TUNE_MONTHS enables a paired one-map calibration (default off).
use std::{env, fs, path::PathBuf, process::Command, thread, time::Instant};
fn setting(key: &str, fallback: usize) -> usize {
    env::var(key).map_or(fallback, |v| v.parse().expect("integer setting required"))
}
fn measure(bin: &PathBuf, seed: &str, months: usize, threads: usize) -> (u128, Vec<u8>) {
    let start = Instant::now();
    let out = Command::new(bin)
        .env("RAYON_NUM_THREADS", threads.to_string())
        .args([seed, &months.to_string()])
        .output()
        .expect("launch policy_lab");
    assert!(
        out.status.success(),
        "seed {seed}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout.iter().filter(|b| **b == b'\n').count(), months);
    (start.elapsed().as_micros(), out.stdout)
}
fn main() {
    let a: Vec<_> = env::args().collect();
    assert!(
        a.len() >= 5,
        "supply binary, months, new output directory, seeds"
    );
    let bin = PathBuf::from(&a[1]);
    let months: usize = a[2].parse().unwrap();
    assert!(months > 0);
    let dir = PathBuf::from(&a[3]);
    fs::create_dir(&dir).expect("choose an unused output directory");
    let seeds = &a[4..];
    let budget = setting(
        "SC_THREADS",
        thread::available_parallelism().map_or(1, usize::from),
    )
    .max(1);
    let mut per = setting("SC_PER_MAP", budget / seeds.len()).clamp(1, budget);
    let sample = setting("SC_TUNE_MONTHS", 0).min(months);
    if sample > 0 {
        let mut sizes = vec![1, 2, 4, 8, per];
        sizes.retain(|n| *n <= per);
        sizes.sort();
        sizes.dedup();
        let mut totals = vec![0u128; sizes.len()];
        let mut reference = None;
        for idx in (0..sizes.len()).chain((0..sizes.len()).rev()) {
            let (us, out) = measure(&bin, &seeds[0], sample, sizes[idx]);
            assert_eq!(
                &out,
                reference.get_or_insert_with(|| out.clone()),
                "monthly outputs differ across thread counts"
            );
            totals[idx] += us;
        }
        let best = *totals.iter().min().unwrap();
        per = sizes[totals.iter().position(|t| *t * 100 <= best * 105).unwrap()];
        for (n, t) in sizes.iter().zip(totals) {
            eprintln!("threads={n} paired_mean_ms={:.2}", t as f64 / 2000.);
        }
    }
    let jobs = (budget / per).min(seeds.len());
    let start = Instant::now();
    eprintln!("budget={budget} maps_in_parallel={jobs} threads_per_map={per}");
    let next = std::sync::atomic::AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(seed) = seeds.get(i) else { break };
                let (us, out) = measure(&bin, seed, months, per);
                fs::write(dir.join(format!("map-{i}.jsonl")), out).unwrap();
                eprintln!("map={i} seed={seed:?} elapsed_ms={:.2}", us as f64 / 1000.);
            });
        }
    });
    eprintln!(
        "maps={} wall_s={:.3}",
        seeds.len(),
        start.elapsed().as_secs_f64()
    );
}
