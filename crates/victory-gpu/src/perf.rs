//! Opt-in, bounded telemetry. Recording threads only add relaxed atomics;
//! formatting/logging runs on a below-normal background thread. CPU intervals
//! are inclusive worker elapsed time, NOT disjoint wall-clock parts of a frame.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
#[repr(usize)]
pub enum Cpu { Translate, Bind, Submit, Upscale, FrameGeneration, PsoWait, PsoDriver }
const CPU_NAMES: [&str; 7] = ["translate_inclusive", "bind_nested", "submit_inclusive", "fsr_record", "fg_record", "pso_wait_nested", "pso_driver_call"];
static CPU: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

#[derive(Clone, Copy, Debug)]
#[repr(usize)]
pub enum Gpu { Draw, Compute, Upscale, FrameGenerationPrepare }
const GPU_NAMES: [&str; 4] = ["draw", "compute", "fsr_upscale", "fg_prepare"];
static GPU: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static SAMPLES: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static LIST_NS: AtomicU64 = AtomicU64::new(0);
static LIST_SAMPLES: AtomicU64 = AtomicU64::new(0);
pub(crate) fn gpu_list(ticks: u64, frequency: u64) {
    if let Some(ns) = timestamp_ns(ticks, frequency) {
        LIST_NS.fetch_add(ns, Relaxed);
        LIST_SAMPLES.fetch_add(1, Relaxed);
    } else { dropped(); }
}

static DESCRIPTOR_CALLS: AtomicU64 = AtomicU64::new(0);
static DESCRIPTOR_SLOTS: AtomicU64 = AtomicU64::new(0);
pub(crate) fn descriptor_copy(slots: u64) {
    if enabled() {
        DESCRIPTOR_CALLS.fetch_add(1, Relaxed);
        DESCRIPTOR_SLOTS.fetch_add(slots, Relaxed);
    }
}
static DROPPED: AtomicU64 = AtomicU64::new(0);
static PRESENTS: AtomicU64 = AtomicU64::new(0);
static PACING: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
const PACING_MS: [u64; 7] = [8, 12, 17, 25, 34, 50, 100];

pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        if std::env::var_os("VICTORY_PERF_STATS").is_none_or(|v| v != "1") { return false; }
        std::thread::Builder::new().name("victory-perf".into()).spawn(report).is_ok()
    })
}

pub struct Span { kind: Cpu, began: Option<Instant> }
impl Span {
    pub fn new(kind: Cpu) -> Self { Self { kind, began: enabled().then(Instant::now) } }
}
impl Drop for Span {
    fn drop(&mut self) {
        if let Some(began) = self.began {
            CPU[self.kind as usize].fetch_add(began.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64, Relaxed);
        }
    }
}

pub(crate) fn gpu(kind: Gpu, ticks: u64, frequency: u64) {
    let Some(ns) = timestamp_ns(ticks, frequency) else { dropped(); return; };
    GPU[kind as usize].fetch_add(ns, Relaxed);
    SAMPLES[kind as usize].fetch_add(1, Relaxed);
}
fn timestamp_ns(ticks: u64, frequency: u64) -> Option<u64> {
    (frequency != 0).then(|| (u128::from(ticks) * 1_000_000_000 / u128::from(frequency)).min(u128::from(u64::MAX)) as u64)
}
pub(crate) fn dropped() { DROPPED.fetch_add(1, Relaxed); }

/// Call after an accepted base-frame present, not the provider's generated presents.
/// The histogram is host inter-arrival pacing, not display scanout latency.
pub(crate) fn present() {
    if !enabled() { return; }
    thread_local! { static LAST: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) }; }
    let now = Instant::now();
    LAST.with(|last| {
        if let Some(before) = last.replace(Some(now)) {
            PACING[pacing_bucket(now.duration_since(before))].fetch_add(1, Relaxed);
        }
    });
    PRESENTS.fetch_add(1, Relaxed);
}
fn pacing_bucket(took: Duration) -> usize {
    PACING_MS.iter().position(|&ms| took <= Duration::from_millis(ms)).unwrap_or(PACING_MS.len())
}

/// Histogram upper bound, not an exact percentile. None: no samples or
/// percentile in the >100 ms tail (the full histogram disambiguates).
fn pacing_percentile(buckets: &[u64], percent: u64) -> Option<u64> {
    let total: u128 = buckets.iter().map(|&n| u128::from(n)).sum();
    if total == 0 { return None; }
    let rank = (total * u128::from(percent)).div_ceil(100);
    let mut seen = 0;
    for (i, &n) in buckets.iter().enumerate() {
        seen += u128::from(n);
        if seen >= rank { return PACING_MS.get(i).copied(); }
    }
    None
}

fn report() {
    // SAFETY: only this background thread; no affinity or process priority change.
    unsafe {
        use windows::Win32::System::Threading::*;
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    let seconds = std::env::var("VICTORY_PERF_INTERVAL").ok().and_then(|s| s.parse::<u64>().ok()).unwrap_or(5).clamp(1, 60);
    let mut last = Instant::now();
    let mut made = 0;
    let mut loaded = 0;
    loop {
        std::thread::sleep(Duration::from_secs(seconds));
        let now = Instant::now();
        let frames = PRESENTS.swap(0, Relaxed);
        // No invented ms/frame in a loading screen with no presents.
        let denom = frames.max(1) as f64;
        let cpu: Vec<_> = CPU.iter().enumerate().map(|(i, a)| (CPU_NAMES[i], a.swap(0, Relaxed) as f64 / 1e6 / denom)).collect();
        let gpu: Vec<_> = GPU.iter().enumerate().map(|(i, a)| (GPU_NAMES[i], a.swap(0, Relaxed) as f64 / 1e6 / denom, SAMPLES[i].swap(0, Relaxed))).collect();
        let pacing: Vec<_> = PACING.iter().map(|a| a.swap(0, Relaxed)).collect();
        let pso = crate::pipeline::perf_snapshot();
        let delta_made = pso.0.saturating_sub(made);
        let delta_loaded = pso.1.saturating_sub(loaded);
        (made, loaded) = (pso.0, pso.1);
        tracing::info!(target: "victory::perf",
            seconds = now.duration_since(last).as_secs_f64(), base_presents = frames,
            base_fps = frames as f64 / now.duration_since(last).as_secs_f64().max(1e-9),
            pacing_p95_upper_ms = ?pacing_percentile(&pacing, 95),
            pacing_p99_upper_ms = ?pacing_percentile(&pacing, 99),
            cpu_ms_per_base_frame_inclusive = ?cpu, gpu_sampled_ms_per_base_frame = ?gpu,
            gpu_host_list_envelope_ms_per_base_frame = LIST_NS.swap(0, Relaxed) as f64 / 1e6 / denom,
            gpu_host_lists = LIST_SAMPLES.swap(0, Relaxed),
            pacing_le_ms_8_12_17_25_34_50_100_over = ?pacing,
            pso_driver_create_attempts = delta_made, pso_library_hits = delta_loaded,
            pso_queued_and_active = pso.2, pso_build_active = ?pso.3,
            pso_queued = ?pso.3.map(|n| pso.2.saturating_sub(n as u64)),
            gpu_dropped = DROPPED.swap(0, Relaxed),
            descriptor_batch_calls = DESCRIPTOR_CALLS.swap(0, Relaxed),
            descriptor_batch_slots = DESCRIPTOR_SLOTS.swap(0, Relaxed),
            "PERF: CPU intervals overlap; pass samples capped; host-list envelopes include helpers/copies, exclude provider FG/other queues/preludes; GPU results delayed; zero presents means interval totals");
        last = now;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pacing_bounds_and_timestamp_units() {
        use super::*;
        assert_eq!(pacing_bucket(Duration::from_millis(17)), 2);
        assert_eq!(pacing_bucket(Duration::from_millis(18)), 3);
        assert_eq!(pacing_bucket(Duration::from_secs(1)), 7);
        assert_eq!(timestamp_ns(1_000, 1_000_000), Some(1_000_000));
        assert_eq!(timestamp_ns(1, 0), None);
        assert_eq!(timestamp_ns(u64::MAX, 1), Some(u64::MAX));
        assert_eq!(pacing_percentile(&[0; 8], 95), None);
        assert_eq!(pacing_percentile(&[0, 0, 95, 4, 0, 0, 0, 1], 95), Some(17));
        assert_eq!(pacing_percentile(&[0, 0, 95, 4, 0, 0, 0, 1], 99), Some(25));
        assert_eq!(pacing_percentile(&[0, 0, 95, 3, 0, 0, 0, 2], 99), None);
    }
}
