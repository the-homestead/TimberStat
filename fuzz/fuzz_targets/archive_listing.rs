//! Listings printed by external archive tools. Entry names come from the archive.
#![no_main]

use libfuzzer_sys::fuzz_target;
use timberstat_archive::parse::{parse_7z, parse_stream_listing, parse_tar_verbose, parse_unzip};

fuzz_target!(|output: &str| {
    let _ = parse_7z(output);
    let _ = parse_tar_verbose(output);
    let _ = parse_unzip(output);
    let _ = parse_stream_listing(output);
});
