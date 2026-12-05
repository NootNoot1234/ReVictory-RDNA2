//! Conservative defaults leave CPU time for title jobs, audio and the driver.
//! Counts are logical processors, not physical cores; never infer topology here.
pub fn auto_workers(logical: usize) -> (usize, usize) {
    let n = logical.max(1);
    ((n / 3).clamp(1, 8), (n / 6).clamp(1, 4))
}

/// Separate submission-preparation pool: cap at four, scale down on small hosts.
pub fn auto_prep_workers(logical: usize) -> usize {
    auto_workers(logical).1.min(4)
}

/// Driver compiler and storage inflate jobs compete with game/render jobs.
/// These are independent caps, not reserved cores or an SMT/topology guess.
pub fn auto_pipeline_workers(logical: usize) -> usize {
    (logical / 4).clamp(1, 6)
}

pub fn auto_storage_workers(logical: usize) -> usize {
    (logical / 4).clamp(1, 4)
}

pub fn host_workers() -> (usize, usize) {
    auto_workers(std::thread::available_parallelism().map_or(4, usize::from))
}

#[cfg(test)]
mod tests {
    #[test]
    fn bounds_competing_background_pools() {
        for (n, pso, storage) in [(1, 1, 1), (8, 2, 2), (14, 3, 3), (24, 6, 4), (128, 6, 4)] {
            assert_eq!(super::auto_pipeline_workers(n), pso);
            assert_eq!(super::auto_storage_workers(n), storage);
        }
    }

    #[test]
    fn leaves_headroom_and_bounds_large_hosts() {
        for (n, expected) in [
            (1, (1, 1)), (6, (2, 1)), (8, (2, 1)), (12, (4, 2)),
            (14, (4, 2)), (16, (5, 2)), (32, (8, 4)), (128, (8, 4)),
        ] {
            assert_eq!(super::auto_workers(n), expected);
            assert_eq!(super::auto_prep_workers(n), expected.1.min(4));
        }
    }
}
