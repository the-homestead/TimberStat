//! What the elevated Fast-scan helper writes and the app reads back.
#![no_main]

use libfuzzer_sys::fuzz_target;
use timberstat_ntfs::{VolumeSummary, read_tree};

fuzz_target!(|data: &[u8]| {
    let _ = read_tree(data);
    if let Ok(text) = std::str::from_utf8(data) {
        let _ = VolumeSummary::from_text(text);
    }
});
