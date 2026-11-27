//! Partition layouts that tile a box by value: slice-and-dice and binary treemaps, and the
//! icicle, which stacks the sunburst's arcs as depth rows. Pure geometry, no GPUI types, so
//! the layouts test without a window. Squarify stays in `layout`.

use crate::layout::{self, Arc, Rect};

/// Which box layout tiles a list of values inside a folder's box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Algorithm {
    /// Bruls, Huizing and van Wijk: rows chosen to keep tiles close to square.
    Squarify,
    /// Shneiderman's slice-and-dice: full-length strips that alternate direction by depth.
    SliceDice,
    /// Shneiderman's binary treemap: each split halves the value sum, along the longer side.
    Binary,
}

/// Lays `values` out inside `bounds` with `algorithm`. `level` is the nesting depth of the box
/// (0 for the top level); slice-and-dice alternates its strip direction with it.
pub fn lay_out(algorithm: Algorithm, values: &[f64], bounds: Rect, level: u32) -> Vec<Rect> {
    match algorithm {
        Algorithm::Squarify => layout::squarify(values, bounds),
        Algorithm::SliceDice => slice_dice(values, bounds, level.is_multiple_of(2)),
        Algorithm::Binary => binary(values, bounds),
    }
}

/// Total of the positive values; non-positive values take no room.
fn positive_total(values: &[f64]) -> f64 {
    values.iter().filter(|value| **value > 0.0).sum()
}

fn empty_at(bounds: Rect) -> Rect {
    Rect {
        x: bounds.x,
        y: bounds.y,
        w: 0.0,
        h: 0.0,
    }
}

/// Slice-and-dice: one strip per value, in input order. With `vertical` the strips are
/// columns, each full height; otherwise they are rows, each full width. The strips tile
/// `bounds` by area, like squarify, and non-positive values get an empty rectangle.
pub fn slice_dice(values: &[f64], bounds: Rect, vertical: bool) -> Vec<Rect> {
    let mut out = vec![empty_at(bounds); values.len()];
    let total = positive_total(values);
    if total <= 0.0 || bounds.area() <= 0.0 {
        return out;
    }
    let mut cursor = if vertical { bounds.x } else { bounds.y };
    for (index, value) in values.iter().enumerate() {
        if *value <= 0.0 {
            continue;
        }
        let share = value / total;
        out[index] = if vertical {
            let w = bounds.w * share;
            let rect = Rect {
                x: cursor,
                y: bounds.y,
                w,
                h: bounds.h,
            };
            cursor += w;
            rect
        } else {
            let h = bounds.h * share;
            let rect = Rect {
                x: bounds.x,
                y: cursor,
                w: bounds.w,
                h,
            };
            cursor += h;
            rect
        };
    }
    out
}

/// Binary treemap: the values, in input order, are split into two runs whose sums are as
/// close to half the total as order allows. Each run gets one side of `bounds`, cut along the
/// longer side, and the split repeats inside each side. Non-positive values get an empty rect.
pub fn binary(values: &[f64], bounds: Rect) -> Vec<Rect> {
    let mut out = vec![empty_at(bounds); values.len()];
    let items: Vec<(usize, f64)> = values
        .iter()
        .enumerate()
        .filter(|(_, value)| **value > 0.0)
        .map(|(index, value)| (index, *value))
        .collect();
    if items.is_empty() || bounds.area() <= 0.0 {
        return out;
    }
    binary_place(&items, bounds, &mut out);
    out
}

fn binary_place(items: &[(usize, f64)], bounds: Rect, out: &mut [Rect]) {
    if let [(index, _)] = items {
        out[*index] = bounds;
        return;
    }
    let total: f64 = items.iter().map(|(_, value)| value).sum();
    // The split point that leaves the two runs closest to equal, keeping both non-empty.
    let mut best = 1;
    let mut best_gap = f64::MAX;
    let mut running = 0.0;
    for k in 1..items.len() {
        running += items[k - 1].1;
        let gap = (running - (total - running)).abs();
        if gap < best_gap {
            best_gap = gap;
            best = k;
        }
    }
    let left_total: f64 = items[..best].iter().map(|(_, value)| value).sum();
    let ratio = left_total / total;
    let (left, right) = if bounds.w >= bounds.h {
        let w = bounds.w * ratio;
        (
            Rect { w, ..bounds },
            Rect {
                x: bounds.x + w,
                w: bounds.w - w,
                ..bounds
            },
        )
    } else {
        let h = bounds.h * ratio;
        (
            Rect { h, ..bounds },
            Rect {
                y: bounds.y + h,
                h: bounds.h - h,
                ..bounds
            },
        )
    };
    binary_place(&items[..best], left, out);
    binary_place(&items[best..], right, out);
}

/// Icicle: each arc becomes a box whose x span is the arc's span and whose row is its depth,
/// with depth 1 in the top row. `rings` is the deepest depth drawn, so each row is `1 / rings`
/// high. Given the sunburst's arcs, the icicle keeps the same sizes and nesting.
pub fn icicle<T>(arcs: &[Arc<T>], rings: u32) -> Vec<Rect> {
    let rows = rings.max(1) as f64;
    arcs.iter()
        .map(|arc| Rect {
            x: arc.start,
            y: (arc.depth.saturating_sub(1)) as f64 / rows,
            w: arc.end - arc.start,
            h: 1.0 / rows,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit() -> Rect {
        Rect {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    fn assert_tiles(values: &[f64], rects: &[Rect], bounds: Rect) {
        let total: f64 = values.iter().filter(|v| **v > 0.0).sum();
        let mut covered = 0.0;
        for (value, rect) in values.iter().zip(rects) {
            assert!(rect.x >= bounds.x - 1e-9 && rect.y >= bounds.y - 1e-9);
            assert!(rect.x + rect.w <= bounds.x + bounds.w + 1e-9);
            assert!(rect.y + rect.h <= bounds.y + bounds.h + 1e-9);
            let expect = if *value > 0.0 {
                bounds.area() * value / total
            } else {
                0.0
            };
            assert!(
                close(rect.area(), expect),
                "area {} want {expect}",
                rect.area()
            );
            covered += rect.area();
        }
        assert!(close(covered, bounds.area()));
    }

    fn overlaps(a: &Rect, b: &Rect) -> bool {
        a.area() > 1e-12
            && b.area() > 1e-12
            && a.x < b.x + b.w - 1e-9
            && b.x < a.x + a.w - 1e-9
            && a.y < b.y + b.h - 1e-9
            && b.y < a.y + a.h - 1e-9
    }

    #[test]
    fn slice_dice_columns_then_rows() {
        let values = [6.0, 3.0, 1.0];
        let cols = slice_dice(&values, unit(), true);
        assert!(close(cols[0].w, 0.6) && close(cols[0].h, 1.0));
        assert!(close(cols[1].x, 0.6) && close(cols[1].w, 0.3));
        assert_tiles(&values, &cols, unit());
        let rows = slice_dice(&values, unit(), false);
        assert!(close(rows[0].h, 0.6) && close(rows[0].w, 1.0));
        assert!(close(rows[2].y, 0.9) && close(rows[2].h, 0.1));
        assert_tiles(&values, &rows, unit());
    }

    #[test]
    fn slice_dice_alternates_by_level() {
        let values = [1.0, 1.0];
        let top = lay_out(Algorithm::SliceDice, &values, unit(), 0);
        let next = lay_out(Algorithm::SliceDice, &values, unit(), 1);
        assert!(close(top[1].x, 0.5) && close(top[1].h, 1.0));
        assert!(close(next[1].y, 0.5) && close(next[1].w, 1.0));
    }

    #[test]
    fn slice_dice_gives_zero_values_an_empty_rect() {
        let rects = slice_dice(&[5.0, 0.0, 5.0], unit(), true);
        assert_eq!(rects[1].area(), 0.0);
        assert!(close(rects[2].x, 0.5));
        assert!(slice_dice(&[], unit(), true).is_empty());
        assert_eq!(slice_dice(&[0.0], unit(), true)[0].area(), 0.0);
    }

    #[test]
    fn binary_tiles_the_bounds_by_area() {
        let values = [6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0];
        let rects = binary(&values, unit());
        assert_tiles(&values, &rects, unit());
        for (i, a) in rects.iter().enumerate() {
            for b in &rects[i + 1..] {
                assert!(!overlaps(a, b), "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn binary_splits_two_equal_values_in_half() {
        let rects = binary(
            &[1.0, 1.0],
            Rect {
                x: 0.0,
                y: 0.0,
                w: 2.0,
                h: 1.0,
            },
        );
        assert!(close(rects[0].w, 1.0) && close(rects[1].x, 1.0));
    }

    #[test]
    fn binary_handles_zero_and_empty_input() {
        let rects = binary(&[0.0, 3.0, 0.0], unit());
        assert_eq!(rects[0].area(), 0.0);
        assert!(close(rects[1].area(), 1.0));
        assert!(binary(&[], unit()).is_empty());
        assert!(binary(&[0.0], unit())[0].area() == 0.0);
    }

    #[test]
    fn icicle_rows_follow_depth_and_spans_follow_arcs() {
        let arcs = vec![
            Arc {
                item: "a",
                depth: 1,
                start: 0.0,
                end: 0.75,
                slot: 0,
            },
            Arc {
                item: "a1",
                depth: 2,
                start: 0.0,
                end: 0.5,
                slot: 0,
            },
        ];
        let rects = icicle(&arcs, 2);
        assert!(close(rects[0].y, 0.0) && close(rects[0].h, 0.5) && close(rects[0].w, 0.75));
        assert!(close(rects[1].y, 0.5) && close(rects[1].w, 0.5));
    }
}
