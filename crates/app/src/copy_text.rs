//! Text the context menu copies: the name, the path below the scan root, and a
//! metadata block. Pure functions over values read from the tree, so they test
//! without a window.

use std::path::{Path, PathBuf};

use timberstat_filesystem::EntryKind;

/// Everything the metadata block shows about one entry.
#[derive(Debug, Clone)]
pub struct EntryFacts {
    pub name: String,
    /// Absolute path on disk.
    pub full_path: String,
    pub kind: EntryKind,
    pub logical_size: u64,
    /// `None` when the scan did not record it.
    pub physical_size: Option<u64>,
    /// Seconds since the Unix epoch. `None` when the scan did not record it.
    pub modified_unix_secs: Option<i64>,
    pub readonly: bool,
}

/// The path below the scan root. Tree paths start with the root's own name, which
/// is dropped. `None` for the root itself, which has nothing below it.
pub fn relative_below_root(tree_path: &Path) -> Option<PathBuf> {
    let mut parts = tree_path.components();
    parts.next()?;
    let rest: PathBuf = parts.collect();
    if rest.as_os_str().is_empty() {
        None
    } else {
        Some(rest)
    }
}

/// The metadata block: one `Label: value` line per field, in a fixed order.
pub fn metadata_text(facts: &EntryFacts) -> String {
    let mut lines = vec![
        format!("Name: {}", facts.name),
        format!("Full path: {}", facts.full_path),
        format!("Type: {}", kind_label(facts.kind)),
        format!(
            "Size: {} ({} bytes)",
            crate::scan::format_bytes(facts.logical_size),
            group_thousands(facts.logical_size)
        ),
    ];
    lines.push(match facts.physical_size {
        Some(bytes) => format!("Allocated: {}", crate::scan::format_bytes(bytes)),
        None => "Allocated: not recorded by this scan".to_owned(),
    });
    lines.push(match facts.modified_unix_secs {
        Some(secs) => format!("Modified: {}", format_utc(secs)),
        None => "Modified: not recorded by this scan".to_owned(),
    });
    lines.push(format!(
        "Read-only: {}",
        if facts.readonly { "yes" } else { "no" }
    ));
    lines.join("\n")
}

pub fn kind_label(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::File => "File",
        EntryKind::Directory => "Folder",
        EntryKind::Symlink => "Link (not followed)",
        EntryKind::Other => "Other (device, pipe or socket)",
    }
}

/// `YYYY-MM-DD HH:MM:SS UTC` for a Unix timestamp.
pub fn format_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Days since 1970-01-01 to a proleptic Gregorian (year, month, day).
/// Howard Hinnant's `civil_from_days`, exact for the whole i64 day range used here.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn group_thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_path_drops_the_root_name() {
        let tree = Path::new("scan").join("docs").join("a.txt");
        assert_eq!(
            relative_below_root(&tree),
            Some(Path::new("docs").join("a.txt"))
        );
        assert_eq!(relative_below_root(Path::new("scan")), None);
    }

    #[test]
    fn utc_dates_are_exact_at_known_points() {
        assert_eq!(format_utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(format_utc(1_500_000_000), "2017-07-14 02:40:00 UTC");
        // 2000-02-29 is a leap day; 2100-03-01 follows a non-leap 2100.
        assert_eq!(format_utc(951_782_400), "2000-02-29 00:00:00 UTC");
        assert_eq!(format_utc(4_107_542_400), "2100-03-01 00:00:00 UTC");
        // Before the epoch.
        assert_eq!(format_utc(-1), "1969-12-31 23:59:59 UTC");
    }

    #[test]
    fn thousands_are_grouped() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn metadata_block_names_every_field_and_marks_unrecorded_ones() {
        let facts = EntryFacts {
            name: "a.txt".into(),
            full_path: "C:/scan/docs/a.txt".into(),
            kind: EntryKind::File,
            logical_size: 1_500,
            physical_size: None,
            modified_unix_secs: Some(0),
            readonly: true,
        };
        let text = metadata_text(&facts);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Name: a.txt");
        assert_eq!(lines[1], "Full path: C:/scan/docs/a.txt");
        assert_eq!(lines[2], "Type: File");
        assert_eq!(lines[3], "Size: 1.5 KiB (1,500 bytes)");
        assert_eq!(lines[4], "Allocated: not recorded by this scan");
        assert_eq!(lines[5], "Modified: 1970-01-01 00:00:00 UTC");
        assert_eq!(lines[6], "Read-only: yes");
        assert_eq!(lines.len(), 7);
    }
}
