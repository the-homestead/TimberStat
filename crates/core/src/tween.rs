//! Geometry tweens for live charts. A keyed rectangle (or any four numbers) moves from where it
//! was shown to its new target over a fixed time with an ease-out curve. Pure maths: no GUI
//! types, so the timing is testable without a window.

use std::{
    collections::{HashMap, HashSet},
    hash::Hash,
    time::{Duration, Instant},
};

/// Geometry tween length. Long enough to read a jump, short enough to keep up with a scan.
pub const TWEEN_DURATION: Duration = Duration::from_millis(250);

/// Four numbers that move together: `[x, y, w, h]` for a box, or `[start, end, depth, 0]`
/// for an arc. Unused slots are carried along unchanged.
pub type Geometry = [f64; 4];

/// Ease-out cubic: fast at first, settling at the target. `t` is clamped to `0..=1`.
pub fn ease_out_cubic(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// The geometry partway from `from` to `to` at eased progress `t` in `0..=1`.
pub fn lerp(from: Geometry, to: Geometry, t: f64) -> Geometry {
    let e = ease_out_cubic(t);
    let mut out = to;
    for (slot, (a, b)) in out.iter_mut().zip(from.iter().zip(to.iter())) {
        *slot = a + (b - a) * e;
    }
    out
}

#[derive(Debug, Clone, Copy)]
struct Track {
    /// Where the key was shown when its current tween started.
    from: Geometry,
    to: Geometry,
    started: Instant,
}

impl Track {
    fn at(&self, now: Instant, duration: Duration) -> Geometry {
        let elapsed = now.saturating_duration_since(self.started).as_secs_f64();
        let t = if duration.is_zero() {
            1.0
        } else {
            elapsed / duration.as_secs_f64()
        };
        lerp(self.from, self.to, t)
    }

    /// A track that has somewhere to go and time left. A key shown at rest (`from == to`) is
    /// not running, so a frame loop driven by [`Tweens::active`] stops as soon as nothing moves.
    fn running(&self, now: Instant, duration: Duration) -> bool {
        self.from != self.to && now.saturating_duration_since(self.started) < duration
    }
}

/// Tweens for one chart, keyed by whatever names an item across relayouts (a path).
///
/// Call [`begin_frame`](Self::begin_frame), then [`target`](Self::target) for every item drawn,
/// then [`end_frame`](Self::end_frame): items not drawn in a frame are forgotten, so the map
/// never grows past the items on screen.
#[derive(Debug)]
pub struct Tweens<K: Hash + Eq + Clone> {
    tracks: HashMap<K, Track>,
    seen: HashSet<K>,
    duration: Duration,
}

impl<K: Hash + Eq + Clone> Default for Tweens<K> {
    fn default() -> Self {
        Self::new(TWEEN_DURATION)
    }
}

impl<K: Hash + Eq + Clone> Tweens<K> {
    pub fn new(duration: Duration) -> Self {
        Self {
            tracks: HashMap::new(),
            seen: HashSet::new(),
            duration,
        }
    }

    pub fn begin_frame(&mut self) {
        self.seen.clear();
    }

    /// The geometry to draw `key` with at `now`, moving toward `target`.
    ///
    /// A new key appears at its target. A key whose target moved starts a tween from the
    /// geometry it is showing now, so a second relayout mid-tween does not jump.
    pub fn target(&mut self, key: &K, target: Geometry, now: Instant) -> Geometry {
        self.seen.insert(key.clone());
        let duration = self.duration;
        match self.tracks.get_mut(key) {
            None => {
                self.tracks.insert(
                    key.clone(),
                    Track {
                        from: target,
                        to: target,
                        started: now,
                    },
                );
                target
            }
            Some(track) => {
                if track.to != target {
                    track.from = track.at(now, duration);
                    track.to = target;
                    track.started = now;
                }
                track.at(now, duration)
            }
        }
    }

    /// Drops keys that were not drawn this frame.
    pub fn end_frame(&mut self) {
        let seen = &self.seen;
        self.tracks.retain(|key, _| seen.contains(key));
    }

    /// True while any tween started in the last [`Self::duration`] still runs at `now`.
    pub fn active(&self, now: Instant) -> bool {
        self.tracks
            .values()
            .any(|track| track.running(now, self.duration))
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_starts_fast_and_lands_exactly() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert!(
            ease_out_cubic(0.5) > 0.5,
            "ease-out is ahead of linear midway"
        );
        assert_eq!(ease_out_cubic(-3.0), 0.0);
        assert_eq!(ease_out_cubic(7.0), 1.0);
    }

    #[test]
    fn lerp_interpolates_every_slot() {
        let mid = lerp([0.0; 4], [10.0, 20.0, 30.0, 40.0], 0.5);
        assert!(mid[0] > 5.0 && mid[0] < 10.0);
        assert_eq!(lerp([0.0; 4], [10.0; 4], 1.0), [10.0; 4]);
    }

    #[test]
    fn new_key_appears_at_once_and_moves_over_the_duration() {
        let mut tweens: Tweens<&str> = Tweens::new(Duration::from_millis(250));
        let t0 = Instant::now();
        tweens.begin_frame();
        assert_eq!(tweens.target(&"a", [0.0; 4], t0), [0.0; 4]);
        tweens.end_frame();

        tweens.begin_frame();
        let at_start = tweens.target(&"a", [1.0; 4], t0);
        assert_eq!(
            at_start, [0.0; 4],
            "a changed target starts from where it was shown"
        );
        tweens.end_frame();

        tweens.begin_frame();
        let late = tweens.target(&"a", [1.0; 4], t0 + Duration::from_millis(250));
        assert_eq!(late, [1.0; 4], "the tween has landed on its target");
    }

    #[test]
    fn active_only_while_a_tween_runs() {
        let mut tweens: Tweens<u32> = Tweens::new(Duration::from_millis(250));
        let t0 = Instant::now();
        tweens.begin_frame();
        tweens.target(&1, [0.0; 4], t0);
        tweens.end_frame();
        assert!(!tweens.active(t0), "an unchanged key is not moving");

        tweens.begin_frame();
        tweens.target(&1, [5.0; 4], t0);
        tweens.end_frame();
        assert!(tweens.active(t0 + Duration::from_millis(100)));
        assert!(!tweens.active(t0 + Duration::from_millis(250)));
    }

    #[test]
    fn keys_not_drawn_are_forgotten() {
        let mut tweens: Tweens<u32> = Tweens::default();
        let now = Instant::now();
        tweens.begin_frame();
        tweens.target(&1, [0.0; 4], now);
        tweens.target(&2, [0.0; 4], now);
        tweens.end_frame();
        tweens.begin_frame();
        tweens.target(&2, [0.0; 4], now);
        tweens.end_frame();
        assert_eq!(tweens.len(), 1);
        assert!(!tweens.is_empty());
    }
}
