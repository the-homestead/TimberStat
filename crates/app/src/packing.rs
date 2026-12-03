//! Circle packing: each leaf is a circle whose radius grows with the square root of its size,
//! so area tracks size. A folder's circle encloses its children, and the whole tree fits the
//! unit circle. Pure geometry, no GPUI types.

/// A circle in the packed layout. For `pack_siblings` the center is relative to the group's
/// center; for `layout` it is absolute within the unit circle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle {
    pub x: f64,
    pub y: f64,
    pub r: f64,
}

/// Packs circles of the given radii so none overlap, with the largest first and each next
/// circle tangent to two already placed, as close to the packing's center as it can get.
/// Returns the circles in input order, centerd on the origin, and the radius of an enclosing
/// circle centerd there. Non-positive radii are placed at the origin with radius 0.
pub fn pack_siblings(radii: &[f64]) -> (Vec<Circle>, f64) {
    let mut out = vec![
        Circle {
            x: 0.0,
            y: 0.0,
            r: 0.0
        };
        radii.len()
    ];
    let mut order: Vec<usize> = (0..radii.len()).filter(|&i| radii[i] > 0.0).collect();
    if order.is_empty() {
        return (out, 0.0);
    }
    order.sort_by(|&a, &b| radii[b].total_cmp(&radii[a]));

    let mut placed: Vec<Circle> = Vec::with_capacity(order.len());
    for (slot, &index) in order.iter().enumerate() {
        let r = radii[index];
        let circle = match slot {
            0 => Circle { x: 0.0, y: 0.0, r },
            1 => Circle {
                x: placed[0].r + r,
                y: 0.0,
                r,
            },
            _ => best_tangent(&placed, r),
        };
        placed.push(circle);
    }

    // Center the enclosing circle on the origin, using the middle of the bounding box.
    let min_x = placed.iter().map(|c| c.x - c.r).fold(f64::MAX, f64::min);
    let max_x = placed.iter().map(|c| c.x + c.r).fold(f64::MIN, f64::max);
    let min_y = placed.iter().map(|c| c.y - c.r).fold(f64::MAX, f64::min);
    let max_y = placed.iter().map(|c| c.y + c.r).fold(f64::MIN, f64::max);
    let (cx, cy) = ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);
    let mut enclosing = 0.0_f64;
    for circle in placed.iter_mut() {
        circle.x -= cx;
        circle.y -= cy;
        enclosing = enclosing.max(circle.x.hypot(circle.y) + circle.r);
    }
    for (slot, &index) in order.iter().enumerate() {
        out[index] = placed[slot];
    }
    (out, enclosing)
}

/// The non-overlapping position for a circle of radius `r`, tangent to a pair of placed
/// circles and closest to the area-weighted center of the placed ones. Falls back to a spot
/// beyond the right edge, which never overlaps.
fn best_tangent(placed: &[Circle], r: f64) -> Circle {
    let total_area: f64 = placed.iter().map(|c| c.r * c.r).sum();
    let (gx, gy) = placed.iter().fold((0.0, 0.0), |(sx, sy), c| {
        (sx + c.x * c.r * c.r, sy + c.y * c.r * c.r)
    });
    let (gx, gy) = (gx / total_area, gy / total_area);

    let mut best: Option<(f64, Circle)> = None;
    for i in 0..placed.len() {
        for j in (i + 1)..placed.len() {
            let (a, b) = (placed[i], placed[j]);
            let (da, db) = (a.r + r, b.r + r);
            let d = (b.x - a.x).hypot(b.y - a.y);
            if d <= 0.0 || d > da + db || d < (da - db).abs() {
                continue;
            }
            // Intersection of the circle of radius `da` about a and `db` about b.
            let l = (da * da - db * db + d * d) / (2.0 * d);
            let h = (da * da - l * l).max(0.0).sqrt();
            let (ux, uy) = ((b.x - a.x) / d, (b.y - a.y) / d);
            let (bx, by) = (a.x + l * ux, a.y + l * uy);
            for sign in [1.0, -1.0] {
                let candidate = Circle {
                    x: bx - sign * h * uy,
                    y: by + sign * h * ux,
                    r,
                };
                if overlaps_any(&candidate, placed) {
                    continue;
                }
                let score = (candidate.x - gx).hypot(candidate.y - gy);
                if best.is_none_or(|(s, _)| score < s) {
                    best = Some((score, candidate));
                }
            }
        }
    }
    best.map(|(_, circle)| circle).unwrap_or_else(|| {
        let x = placed.iter().map(|c| c.x + c.r).fold(f64::MIN, f64::max);
        Circle {
            x: x + r,
            y: 0.0,
            r,
        }
    })
}

fn overlaps_any(candidate: &Circle, placed: &[Circle]) -> bool {
    const EPSILON: f64 = 1e-9;
    placed
        .iter()
        .any(|c| (c.x - candidate.x).hypot(c.y - candidate.y) < c.r + candidate.r - EPSILON)
}

/// One node of the packed hierarchy, with its absolute circle in the unit circle.
#[derive(Debug, Clone, PartialEq)]
pub struct Packed<T> {
    pub item: T,
    /// 1 for the top level, growing inward.
    pub depth: u32,
    pub circle: Circle,
}

/// Node tree used while packing. `at` is relative to the parent's center.
struct Node<T> {
    item: T,
    depth: u32,
    at: Circle,
    children: Vec<Node<T>>,
}

/// Packs `items` (value, largest first) and each folder's children inside it, down to `rings`
/// levels. Leaves are sized by the square root of their value. A folder's circle is the larger
/// of its own square-root size and the enclosing circle of its children, so children always
/// fit inside it. The result is scaled so the top level fits the unit circle centerd at the
/// origin, and comes back parents first.
pub fn layout<T: Clone, F: Fn(&T) -> Vec<(T, f64)>>(
    items: &[(T, f64)],
    rings: u32,
    children_of: &F,
) -> Vec<Packed<T>> {
    let (nodes, enclosing) = pack_level(items, 1, rings, children_of);
    if nodes.is_empty() || enclosing <= 0.0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    flatten(&nodes, 0.0, 0.0, 1.0 / enclosing, &mut out);
    out
}

fn pack_level<T: Clone, F: Fn(&T) -> Vec<(T, f64)>>(
    items: &[(T, f64)],
    depth: u32,
    rings: u32,
    children_of: &F,
) -> (Vec<Node<T>>, f64) {
    let mut nodes: Vec<Node<T>> = Vec::new();
    for (item, value) in items.iter().filter(|(_, value)| *value > 0.0) {
        let own = value.sqrt();
        let (children, reach) = if depth < rings {
            let kids = children_of(item);
            if kids.is_empty() {
                (Vec::new(), 0.0)
            } else {
                pack_level(&kids, depth + 1, rings, children_of)
            }
        } else {
            (Vec::new(), 0.0)
        };
        nodes.push(Node {
            item: item.clone(),
            depth,
            at: Circle {
                x: 0.0,
                y: 0.0,
                r: own.max(reach),
            },
            children,
        });
    }
    let radii: Vec<f64> = nodes.iter().map(|node| node.at.r).collect();
    let (centers, enclosing) = pack_siblings(&radii);
    for (node, center) in nodes.iter_mut().zip(centers) {
        node.at.x = center.x;
        node.at.y = center.y;
    }
    (nodes, enclosing)
}

/// Writes absolute circles, scaled by `scale`, for `nodes` centerd at (`ox`, `oy`) in
/// pre-scale units.
fn flatten<T: Clone>(nodes: &[Node<T>], ox: f64, oy: f64, scale: f64, out: &mut Vec<Packed<T>>) {
    for node in nodes {
        let (x, y) = (ox + node.at.x, oy + node.at.y);
        out.push(Packed {
            item: node.item.clone(),
            depth: node.depth,
            circle: Circle {
                x: x * scale,
                y: y * scale,
                r: node.at.r * scale,
            },
        });
        flatten(&node.children, x, y, scale, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gap_ok(a: &Circle, b: &Circle) -> bool {
        (a.x - b.x).hypot(a.y - b.y) >= a.r + b.r - 1e-7
    }

    #[test]
    fn siblings_do_not_overlap_and_fit_their_enclosing_circle() {
        let radii = [5.0, 4.0, 3.0, 3.0, 2.0, 2.0, 1.0, 1.0, 0.5];
        let (circles, enclosing) = pack_siblings(&radii);
        for (i, a) in circles.iter().enumerate() {
            assert!(a.x.hypot(a.y) + a.r <= enclosing + 1e-7);
            for b in &circles[i + 1..] {
                assert!(gap_ok(a, b), "{a:?} overlaps {b:?}");
            }
        }
        for (circle, r) in circles.iter().zip(radii) {
            assert!((circle.r - r).abs() < 1e-12);
        }
    }

    #[test]
    fn two_circles_sit_side_by_side() {
        let (circles, enclosing) = pack_siblings(&[2.0, 1.0]);
        assert!(((circles[0].x - circles[1].x).abs() - 3.0).abs() < 1e-9);
        assert!((2.0..=3.0).contains(&enclosing));
    }

    #[test]
    fn zero_radii_are_left_out_of_the_packing() {
        let (circles, enclosing) = pack_siblings(&[0.0, 1.0]);
        assert_eq!(circles[0].r, 0.0);
        assert!((enclosing - 1.0).abs() < 1e-9);
        assert_eq!(pack_siblings(&[]).1, 0.0);
    }

    #[test]
    fn layout_fits_the_unit_circle_and_nests_children() {
        let tree = |name: &&str| -> Vec<(&str, f64)> {
            match *name {
                "a" => vec![("a1", 9.0), ("a2", 4.0)],
                _ => Vec::new(),
            }
        };
        let items = vec![("a", 16.0), ("b", 4.0)];
        let out = layout(&items, 2, &tree);
        let find = |name: &str| out.iter().find(|p| p.item == name).unwrap().circle;
        for p in &out {
            assert!(p.circle.x.hypot(p.circle.y) + p.circle.r <= 1.0 + 1e-7);
        }
        let (a, a1, a2) = (find("a"), find("a1"), find("a2"));
        let inside = |child: Circle, parent: Circle| {
            (child.x - parent.x).hypot(child.y - parent.y) + child.r <= parent.r + 1e-7
        };
        assert!(inside(a1, a));
        assert!(inside(a2, a));
        assert!(gap_ok(&a1, &a2));
        assert!(gap_ok(&a, &find("b")));
    }

    #[test]
    fn leaf_radius_is_square_root_of_size() {
        let none = |_: &&str| Vec::new();
        let out = layout(&[("big", 100.0), ("small", 25.0)], 1, &none);
        let big = out.iter().find(|p| p.item == "big").unwrap().circle;
        let small = out.iter().find(|p| p.item == "small").unwrap().circle;
        assert!((big.r / small.r - 2.0).abs() < 1e-9);
    }

    #[test]
    fn layout_of_nothing_is_empty() {
        let none = |_: &&str| Vec::new();
        assert!(layout::<&str, _>(&[], 2, &none).is_empty());
        assert!(layout(&[("zero", 0.0)], 2, &none).is_empty());
    }
}
