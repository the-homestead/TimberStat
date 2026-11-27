//! Compression ratios: compressed size as a share of the original size.

use crate::engine::ArchiveListing;
use crate::parse::ParsedEntry;

/// Compressed size divided by original size (0.25 means 25 % of the original).
/// `None` when either size is unknown or the original is empty.
pub fn compression_ratio(packed: Option<u64>, original: Option<u64>) -> Option<f64> {
    let packed = packed?;
    let original = original.filter(|size| *size > 0)?;
    Some(packed as f64 / original as f64)
}

/// Text for a ratio column: `"42.0%"`, or `"-"` when unknown.
pub fn format_ratio(ratio: Option<f64>) -> String {
    match ratio {
        Some(value) => format!("{:.1}%", value * 100.0),
        None => "-".to_owned(),
    }
}

impl ParsedEntry {
    /// Packed size over original size for this entry.
    pub fn ratio(&self) -> Option<f64> {
        compression_ratio(self.packed, self.size)
    }
}

impl ArchiveListing {
    /// Whole-archive ratio: compressed total over original total.
    pub fn ratio(&self) -> Option<f64> {
        compression_ratio(self.total_compressed, self.total_original)
    }
}
