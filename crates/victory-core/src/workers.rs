//! Conservative defaults leave CPU time for title jobs, audio and the driver.
//! Counts are logical processors, not physical cores; never infer topology here.
pub fn auto_workers(logical: usize) -> (usize, usize) {
    let n = logical.max(1);
    ((n / 2).clamp(1, 12), (n / 4).clamp(1, 6))
}

/// Separate submission-preparation pool: cap at four, scale down on small hosts.
pub fn auto_prep_workers(logical: usize) -> usize {
    auto_workers(logical).1.min(4)
}

pub fn host_workers() -> (usize, usize) {
    auto_workers(std::thread::available_parallelism().map_or(4, usize::from))
}

#[cfg(test)]
mod tests {
    #[test]
    fn leaves_headroom_and_bounds_large_hosts() {
        for (n, expected) in [
            (1, (1, 1)), (6, (3, 1)), (8, (4, 2)), (12, (6, 3)),
            (14, (7, 3)), (16, (8, 4)), (32, (12, 6)), (128, (12, 6)),
        ] {
            assert_eq!(super::auto_workers(n), expected);
            assert_eq!(super::auto_prep_workers(n), expected.1.min(4));
        }
    }
}
