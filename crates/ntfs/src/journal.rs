//! Change detection for a scan. The volume's USN change journal is read before and after
//! the MFT is read. If its position moved, files changed while the scan ran, so the
//! result may describe a state that never existed on disk and is marked incomplete.
//!
//! This module holds only the safe comparison. The Windows query lives in the
//! `diskprobe` crate, which is the one crate allowed to call Windows directly.

use std::io;

/// Where a volume's change journal stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JournalPosition {
    /// Changes when the journal is deleted and created again.
    pub journal_id: u64,
    /// The sequence number the next change record will get. It only grows while the
    /// journal lives, so a larger value means changes were recorded.
    pub next_usn: i64,
}

/// Reads the change journal of one volume.
pub trait ChangeJournal {
    /// The journal position now, taken before the scan starts.
    fn position(&mut self) -> io::Result<JournalPosition>;

    /// How many changes the journal recorded after `from`, that a scan should count.
    /// Errors when the count cannot be made, for example because the journal was recreated.
    fn count_changes(&mut self, from: JournalPosition) -> io::Result<u64>;
}

/// What the journal showed across one scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeCheck {
    /// The journal did not move: nothing was recorded during the scan.
    Unchanged,
    /// The journal moved or was recreated: files may have changed during the scan.
    Changed,
    /// The journal could not be read, so nothing was checked.
    Unknown,
}

/// Turns the start position and the change count into a verdict.
pub(crate) fn classify(
    before: io::Result<JournalPosition>,
    changes: io::Result<u64>,
) -> ChangeCheck {
    match (before, changes) {
        (Ok(_), Ok(0)) => ChangeCheck::Unchanged,
        (Ok(_), Ok(_)) => ChangeCheck::Changed,
        _ => ChangeCheck::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(journal_id: u64, next_usn: i64) -> io::Result<JournalPosition> {
        Ok(JournalPosition {
            journal_id,
            next_usn,
        })
    }

    #[test]
    fn no_recorded_changes_is_unchanged() {
        assert_eq!(classify(at(7, 100), Ok(0)), ChangeCheck::Unchanged);
    }

    #[test]
    fn recorded_changes_are_changed() {
        assert_eq!(classify(at(7, 100), Ok(3)), ChangeCheck::Changed);
    }

    #[test]
    fn journal_recreated_during_the_scan_is_unknown_not_unchanged() {
        let recreated = Err(io::Error::other("journal was recreated"));
        assert_eq!(classify(at(7, 100), recreated), ChangeCheck::Unknown);
    }

    #[test]
    fn unreadable_start_position_is_unknown() {
        let failed = Err(io::Error::other("journal not active"));
        assert_eq!(classify(failed, Ok(0)), ChangeCheck::Unknown);
    }
}
