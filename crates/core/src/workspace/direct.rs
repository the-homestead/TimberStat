//! Direct layout actions behind the command palette: cycle the visualization, switch to the next
//! workspace preset, and toggle the information panels. Pure layout logic, no GPUI.

use super::saved::{WORKSPACE_PRESETS, WorkspacePreset};
use super::{WidgetKind, WorkspaceLayout};

/// The chart widgets that the visualization command cycles through, in order.
pub const VISUALIZATIONS: [WidgetKind; 3] =
    [WidgetKind::Treemap, WidgetKind::Sunburst, WidgetKind::Pie];

/// The information panels that the panels command shows and hides together.
pub const INFO_PANELS: [WidgetKind; 2] = [WidgetKind::Summary, WidgetKind::Extensions];

impl WorkspaceLayout {
    /// Replaces the shown chart with the next one in `VISUALIZATIONS`, wrapping around.
    ///
    /// The current chart is the topmost shown one. If the next chart is already shown it is only
    /// raised; otherwise the current chart is hidden and the next one is shown in its place. With
    /// no chart shown, the first one is shown. Returns the chart that is now on top.
    pub fn cycle_visualization(&mut self) -> WidgetKind {
        let current = self
            .widgets
            .iter()
            .rev()
            .map(|placed| placed.kind)
            .find(|kind| VISUALIZATIONS.contains(kind));
        let next = match current {
            Some(current) => {
                let index = VISUALIZATIONS
                    .iter()
                    .position(|kind| *kind == current)
                    .unwrap_or(0);
                VISUALIZATIONS[(index + 1) % VISUALIZATIONS.len()]
            }
            None => VISUALIZATIONS[0],
        };
        if self.is_shown(next) {
            self.raise(next);
        } else {
            if let Some(current) = current {
                self.hide(current);
            }
            self.show(next);
        }
        next
    }

    /// Hides both information panels when both are shown; otherwise shows both, so a partly
    /// shown pair always ends in a consistent state. Returns true when the panels are now shown.
    pub fn toggle_info_panels(&mut self) -> bool {
        let all_shown = INFO_PANELS.iter().all(|kind| self.is_shown(*kind));
        for kind in INFO_PANELS {
            if all_shown {
                self.hide(kind);
            } else {
                self.show(kind);
            }
        }
        !all_shown
    }
}

/// The preset after `active` in `WORKSPACE_PRESETS`, wrapping around. A name that is not a
/// preset (a custom workspace, or none) starts at the first preset.
pub fn next_preset_after(active: &str) -> WorkspacePreset {
    match WORKSPACE_PRESETS
        .iter()
        .position(|preset| preset.name() == active)
    {
        Some(index) => WORKSPACE_PRESETS[(index + 1) % WORKSPACE_PRESETS.len()],
        None => WORKSPACE_PRESETS[0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown_charts(layout: &WorkspaceLayout) -> Vec<WidgetKind> {
        VISUALIZATIONS
            .into_iter()
            .filter(|kind| layout.is_shown(*kind))
            .collect()
    }

    #[test]
    fn cycle_moves_one_chart_through_the_order_and_wraps() {
        let mut layout = WorkspaceLayout::six_panels();
        for kind in VISUALIZATIONS {
            layout.hide(kind);
        }
        layout.show(WidgetKind::Treemap);

        assert_eq!(layout.cycle_visualization(), WidgetKind::Sunburst);
        assert_eq!(shown_charts(&layout), vec![WidgetKind::Sunburst]);
        assert_eq!(layout.cycle_visualization(), WidgetKind::Pie);
        assert_eq!(shown_charts(&layout), vec![WidgetKind::Pie]);
        assert_eq!(layout.cycle_visualization(), WidgetKind::Treemap);
        assert_eq!(shown_charts(&layout), vec![WidgetKind::Treemap]);
    }

    #[test]
    fn cycle_with_no_chart_shows_the_first() {
        let mut layout = WorkspaceLayout::six_panels();
        for kind in VISUALIZATIONS {
            layout.hide(kind);
        }
        assert_eq!(layout.cycle_visualization(), WidgetKind::Treemap);
        assert_eq!(shown_charts(&layout), vec![WidgetKind::Treemap]);
    }

    #[test]
    fn cycle_with_every_chart_shown_raises_the_next_without_hiding() {
        let mut layout = WorkspaceLayout::six_panels();
        assert_eq!(shown_charts(&layout).len(), 3);
        let before = layout.widgets.len();
        let top = layout.cycle_visualization();
        assert!(layout.is_shown(top));
        assert_eq!(layout.widgets.len(), before);
        assert_eq!(layout.widgets.last().map(|p| p.kind), Some(top));
    }

    #[test]
    fn toggle_info_panels_hides_then_shows_both() {
        let mut layout = WorkspaceLayout::six_panels();
        assert!(!layout.toggle_info_panels());
        for kind in INFO_PANELS {
            assert!(!layout.is_shown(kind));
        }
        assert!(layout.toggle_info_panels());
        for kind in INFO_PANELS {
            assert!(layout.is_shown(kind));
        }
    }

    #[test]
    fn toggle_info_panels_shows_both_when_only_one_is_shown() {
        let mut layout = WorkspaceLayout::six_panels();
        layout.hide(WidgetKind::Summary);
        assert!(layout.toggle_info_panels());
        for kind in INFO_PANELS {
            assert!(layout.is_shown(kind));
        }
    }

    #[test]
    fn next_preset_follows_the_list_and_wraps() {
        assert_eq!(
            next_preset_after("Disk overview"),
            WorkspacePreset::DeepDirectoryAnalysis
        );
        assert_eq!(
            next_preset_after("File type analysis"),
            WorkspacePreset::DeveloperStorageAnalysis
        );
        assert_eq!(
            next_preset_after("Developer storage analysis"),
            WorkspacePreset::DiskOverview
        );
    }

    #[test]
    fn next_preset_from_a_custom_name_starts_at_the_first() {
        assert_eq!(next_preset_after("My layout"), WORKSPACE_PRESETS[0]);
        assert_eq!(next_preset_after(""), WORKSPACE_PRESETS[0]);
    }
}
