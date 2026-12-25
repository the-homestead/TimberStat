//! Public API for the `archive` crate.
//
//! This crate provides a thin wrapper around the `timberstat-fileops` `Control` trait
//! and concrete handler implementations for various archive formats. The
//! top‑level `archive` module re‑exports the public types and functions.
#![allow(dead_code)]

pub mod browse;
mod detect;

pub mod engine;
pub mod error;
pub mod format;
pub mod handler;
mod links;
pub mod ops;
pub mod parse;
pub mod ratio;
pub mod runner;

pub use detect::SearchPaths;
pub use engine::{ArchiveListing, ArchiveManager, ExtractOptions, OverwritePolicy};
pub use error::ArchiveError;
pub use format::ArchiveFormat;
pub use handler::{HandlerCatalog, HandlerFamily};
pub use ops::CommandSpec;
pub use ratio::{compression_ratio, format_ratio};
pub use runner::{ProcessOutcome, RunOptions};
