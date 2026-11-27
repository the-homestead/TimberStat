use std::path::Path;

use serde::Serialize;

use crate::{
    args::Filters,
    cancel::Cancellation,
    engine::{self, Scanned},
    error::CliResult,
    output,
};

#[derive(Debug, Serialize)]
struct LargeDocument {
    schema_version: u32,
    root: String,
    complete: bool,
    issues: u64,
    top: usize,
    files: Vec<LargeFile>,
}

#[derive(Debug, Serialize)]
struct LargeFile {
    path: String,
    logical_size: u64,
    allocated_size: Option<u64>,
}

pub fn run(root: &Path, filters: &Filters, top: usize, cancel: &Cancellation) -> CliResult<u8> {
    let scanned = engine::scan(&[root.to_path_buf()], filters, cancel)?;
    let contents = render(&scanned, top, cancel)?;
    let status = scanned.exit_code();
    cancel.check()?;
    output::stdout(&contents)?;
    Ok(status)
}

pub fn render(scanned: &Scanned, top: usize, cancel: &Cancellation) -> CliResult<String> {
    cancel.check()?;
    let started = std::time::Instant::now();
    let largest = timberstat_engine::large::largest_files(&scanned.tree, top);
    eprintln!(
        "{}",
        timberstat_core::timing::line("largest files", started.elapsed())
    );
    let mut files = Vec::with_capacity(largest.len());
    for file in largest {
        files.push(LargeFile {
            path: output::unicode_path(&file.path)?,
            logical_size: file.logical_size,
            allocated_size: scanned
                .tree
                .node(file.node)
                .and_then(|node| node.physical_size()),
        });
    }
    cancel.check()?;
    output::json(&LargeDocument {
        schema_version: 1,
        root: output::unicode_path(&scanned.provenance().root)?,
        complete: !scanned.is_partial(),
        issues: scanned.report.issue_count(),
        top,
        files,
    })
}
