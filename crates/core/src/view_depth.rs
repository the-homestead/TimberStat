//! Depth limits for the sunburst and treemap: the default, the largest value a config file may
//! ask for, and the clamp that keeps a value inside that range.

/// Depth the sunburst and treemap draw when the config sets none. Each is a count of levels.
pub const DEFAULT_VIEW_DEPTH: u32 = 3;
/// Deepest level count a config file may ask for. Values outside 1..=this are clamped.
pub const MAX_VIEW_DEPTH: u32 = 6;

/// Clamps a sunburst ring count or treemap depth to 1..=[`MAX_VIEW_DEPTH`].
pub fn clamp_view_depth(value: u32) -> u32 {
    value.clamp(1, MAX_VIEW_DEPTH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_depth_is_clamped_to_one_through_max() {
        assert_eq!(clamp_view_depth(0), 1);
        assert_eq!(clamp_view_depth(3), 3);
        assert_eq!(clamp_view_depth(99), MAX_VIEW_DEPTH);
    }
}
