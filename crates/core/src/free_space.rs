//! Free space and the unscanned rest of a drive, for the live charts.
//!
//! A drive's capacity is fixed. Its free bytes at the start of a scan are fixed too, so the
//! free slice never moves. The used bytes are split into what the walk has counted so far and
//! what it has not reached yet. The chart's total is the capacity, so the free slice keeps one
//! size and the unscanned part shrinks as the walk fills in.

/// A drive at the start of a scan: how much is free and how much is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DriveSplit {
    /// Free bytes when the scan started. Never more than the capacity.
    pub free: u64,
    /// Capacity minus free. What the walk is trying to account for.
    pub used: u64,
}

impl DriveSplit {
    /// Splits a drive from its capacity and free bytes. Free above the capacity is clamped.
    pub fn new(capacity: u64, free: u64) -> Self {
        let free = free.min(capacity);
        Self {
            free,
            used: capacity - free,
        }
    }

    /// Used bytes the walk has not accounted for yet, given what it has counted so far.
    pub fn unscanned(&self, scanned: u64) -> u64 {
        self.used.saturating_sub(scanned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn used_is_capacity_minus_free() {
        let split = DriveSplit::new(1_000, 400);
        assert_eq!(split.free, 400);
        assert_eq!(split.used, 600);
    }

    #[test]
    fn free_above_capacity_is_clamped() {
        let split = DriveSplit::new(100, 500);
        assert_eq!(split.free, 100);
        assert_eq!(split.used, 0);
    }

    #[test]
    fn unscanned_shrinks_to_zero_and_never_goes_negative() {
        let split = DriveSplit::new(1_000, 400);
        assert_eq!(split.unscanned(0), 600);
        assert_eq!(split.unscanned(250), 350);
        assert_eq!(split.unscanned(900), 0);
    }

    #[test]
    fn free_plus_used_plus_nothing_equals_capacity() {
        let split = DriveSplit::new(12_345, 678);
        assert_eq!(split.free + split.used, 12_345);
    }
}
