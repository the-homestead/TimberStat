//! Whether, and how often, the live charts (treemap, sunburst, pie) relayout while a walk runs.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Gap between snapshots in [`RelayoutMode::PerSnapshot`]: about 10 Hz.
pub const SNAPSHOT_INTERVAL: Duration = Duration::from_millis(100);
/// Shortest gap between snapshots in [`RelayoutMode::PerFolder`], so a burst of tiny folders
/// cannot relayout on every listing.
pub const FOLDER_MIN_GAP: Duration = Duration::from_millis(250);

/// When the live charts relayout during a scan, or `Off` for no live charts at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayoutMode {
    /// On a clock, about ten times a second, whether or not a folder finished.
    PerSnapshot,
    /// Each time a folder completes (at most every [`FOLDER_MIN_GAP`]). The default.
    #[default]
    PerFolder,
    /// No live charts: the walk takes no snapshots, and the charts draw once the scan ends.
    /// The fastest walk.
    Off,
}

impl RelayoutMode {
    /// Every mode, in the order the Settings menu lists them.
    pub const ALL: [Self; 3] = [Self::PerFolder, Self::PerSnapshot, Self::Off];

    /// The config and environment spelling of the mode.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PerSnapshot => "per_snapshot",
            Self::PerFolder => "per_folder",
            Self::Off => "off",
        }
    }

    /// The name the Settings menu shows.
    pub const fn label(self) -> &'static str {
        match self {
            Self::PerSnapshot => "Every snapshot (about 10 a second)",
            Self::PerFolder => "When a folder finishes",
            Self::Off => "Off (fastest scan)",
        }
    }

    /// Reads a mode from its spelling. Unknown text is `None`, so the caller keeps its default.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "per_snapshot" | "snapshot" => Some(Self::PerSnapshot),
            "per_folder" | "folder" => Some(Self::PerFolder),
            "off" | "none" => Some(Self::Off),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_per_folder() {
        assert_eq!(RelayoutMode::default(), RelayoutMode::PerFolder);
    }

    #[test]
    fn spellings_round_trip_and_unknown_text_is_rejected() {
        for mode in RelayoutMode::ALL {
            assert_eq!(RelayoutMode::parse(mode.as_str()), Some(mode));
        }
        assert_eq!(
            RelayoutMode::parse(" Folder "),
            Some(RelayoutMode::PerFolder)
        );
        assert_eq!(RelayoutMode::parse("sometimes"), None);
    }
}
