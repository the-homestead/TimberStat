//! Uninstall support for TimberStat: list installed programs, run their own uninstaller (or
//! skip it for Force Removal), then find and remove what they left behind: install folders,
//! data folders, shortcuts and registry keys.
//!
//! Listing and scanning are read-only. Files go to the Recycle Bin, never straight to deletion,
//! and a registry key is exported to a `.reg` backup before it is removed. Locations that hold
//! the system or whole user profiles are refused outright. Nothing here depends on GPUI.
//!
//! No `unsafe`. Windows registry access goes through `winreg`.

// Off Windows the registry, process and elevation code is compiled but never reached, so the
// dead-code and unused-import lints fire there. They are expected on those targets.
#![cfg_attr(not(windows), allow(dead_code, unused_imports, clippy::drop_non_drop))]

mod app;
mod discover;
mod elevated;
mod icon;
mod leftovers;
mod registry;
mod remove;
mod safety;
#[cfg(all(test, windows))]
mod test_registry;

pub use app::{Hive, InstalledApp, Source, fold, from_registry_fields, from_store_json};
pub use discover::installed_apps;
pub use elevated::HELPER_FLAG as REGISTRY_HELPER_FLAG;
pub use elevated::helper_main as registry_helper_main;
pub use icon::app_icon_png;
pub use leftovers::{
    Confidence, Leftover, LeftoverKind, Target, dir_size, hive_name, scan_files, scan_leftovers,
};
pub use registry::scan_registry;
pub use remove::{
    RemoveReport, backup_dir, delete_leftovers, remove_store_app, run_uninstaller,
    uninstall_invocation,
};
pub use safety::{Roots, check_deletable, is_protected};
