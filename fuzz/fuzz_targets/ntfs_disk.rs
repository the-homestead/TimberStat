//! Raw volume bytes: the boot sector and one MFT record.
#![no_main]

use libfuzzer_sys::fuzz_target;
use timberstat_ntfs::{parse_boot_sector, parse_record};

fuzz_target!(|data: &[u8]| {
    let _ = parse_boot_sector(data);
    let Some((&size, record)) = data.split_first() else {
        return;
    };
    // The sector sizes a boot sector can report.
    let bytes_per_sector = 512usize << (size % 4);
    let mut record = record.to_vec();
    let _ = parse_record(&mut record, bytes_per_sector);
});
