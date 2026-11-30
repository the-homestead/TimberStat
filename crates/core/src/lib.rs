//! GPUI-independent domain primitives for TimberStat.
//!
//! Nothing in this crate may depend on GPUI or on any platform UI API
//! (ARCHITECTURE §1: scanner and visualization independence).

pub mod command;
pub mod config;
pub mod error;
pub mod free_space;
pub mod layout_place;
pub mod layout_resize;
pub mod logging;
pub mod paths;
pub mod relayout;
pub mod scan_mode;
pub mod scan_snapshots;
pub mod split_plane;
pub mod theme_palette;
pub mod theme_selection;
pub mod timing;
pub mod tween;
pub mod view_depth;
pub mod workspace;

pub use config::{AppConfig, ThemePreference};
pub use error::ConfigError;
