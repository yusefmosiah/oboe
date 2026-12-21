//! Hold and swipe classification shared by device input and simulator replay.
use crate::TouchEvent;

/// Existing runtime hold thresholds. Physical calibration is separate from
/// exercising the same policy in a simulator.
pub const HOLD_MILLIS: u64 = 500;
pub const HOLD_SLIP_PIXELS: u32 = 40;

/// A horizontal gesture has to cross this many display pixels before it is a
/// swipe rather than a tap with a little finger drift.
pub const SWIPE_MIN_PIXELS: u32 = 70;
/// A swipe is a quick gesture; a drag held for much longer is not interpreted
/// as one. Long presses are separately classified and never fire a swipe.
pub const SWIPE_MAX_MILLIS: u64 = 700;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Swipe {
    /// Finger moved right-to-left: the natural next-page gesture.
    Left,
    /// Finger moved left-to-right: the natural previous-page/back gesture.
    Right,
}

#[derive(Clone, Debug, Default)]
pub struct SwipeTracker {
    started: Option<(u64, u32, u32)>,
}

impl SwipeTracker {
    /// Classifies one release as a horizontal swipe, if it is one.
    ///
    /// `monotonic_millis` is the same clock handed to [`HoldTracker`]. A
    /// vertical or diagonal gesture, a tap, a cancelled contact or a swipe
    /// slower than [`SWIPE_MAX_MILLIS`] is not classified.
    pub fn observe(&mut self, event: TouchEvent, monotonic_millis: u64) -> Option<Swipe> {
        match event {
            TouchEvent::Down { x, y } => {
                self.started = Some((monotonic_millis, x, y));
                None
            }
            TouchEvent::Move { .. } => None,
            TouchEvent::Cancel => {
                self.started = None;
                None
            }
            TouchEvent::Up { x, y } => {
                let (at, from_x, from_y) = self.started.take()?;
                let elapsed = monotonic_millis.checked_sub(at)?;
                if elapsed > SWIPE_MAX_MILLIS {
                    return None;
                }
                let dx = x.abs_diff(from_x);
                let dy = y.abs_diff(from_y);
                if dx < SWIPE_MIN_PIXELS || dx <= dy.saturating_mul(2) {
                    return None;
                }
                Some(if x < from_x {
                    Swipe::Left
                } else {
                    Swipe::Right
                })
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct HoldTracker {
    landed: Option<(u64, u32, u32)>,
}
impl HoldTracker {
    /// Returns true only on a release after an uninterrupted, stationary hold.
    /// Time is supplied by the caller's monotonic clock. A regressing clock
    /// cannot manufacture a hold; cancel and excessive movement clear it.
    pub fn observe(&mut self, event: TouchEvent, monotonic_millis: u64) -> bool {
        match event {
            TouchEvent::Down { x, y } => self.landed = Some((monotonic_millis, x, y)),
            TouchEvent::Move { x, y } => {
                if self.landed.is_some_and(|(_, from_x, from_y)| {
                    x.abs_diff(from_x) > HOLD_SLIP_PIXELS || y.abs_diff(from_y) > HOLD_SLIP_PIXELS
                }) {
                    self.landed = None;
                }
            }
            TouchEvent::Cancel => self.landed = None,
            TouchEvent::Up { .. } => {
                return self.landed.take().is_some_and(|(at, _, _)| {
                    monotonic_millis
                        .checked_sub(at)
                        .is_some_and(|elapsed| elapsed >= HOLD_MILLIS)
                })
            }
        }
        false
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn holds_require_time_and_stationary_uninterrupted_contact() {
        let mut tracker = HoldTracker::default();
        let down = TouchEvent::Down { x: 100, y: 100 };
        let up = TouchEvent::Up { x: 100, y: 100 };
        assert!(!tracker.observe(up, 500));
        tracker.observe(down, 0);
        assert!(!tracker.observe(up, 499));
        tracker.observe(down, 1000);
        assert!(tracker.observe(up, 1500));
        assert!(!tracker.observe(up, 2000));
        tracker.observe(down, 2000);
        tracker.observe(TouchEvent::Move { x: 141, y: 100 }, 2100);
        tracker.observe(TouchEvent::Move { x: 100, y: 100 }, 2300);
        assert!(!tracker.observe(up, 2600));
        tracker.observe(down, 3000);
        tracker.observe(TouchEvent::Cancel, 3100);
        assert!(!tracker.observe(up, 4000));
        tracker.observe(down, 5000);
        assert!(!tracker.observe(up, 4000));
    }

    #[test]
    fn horizontal_swipes_are_classified_by_final_delta_and_quick_duration() {
        let mut tracker = SwipeTracker::default();
        let down = |x, y| TouchEvent::Down { x, y };
        let up = |x, y| TouchEvent::Up { x, y };
        tracker.observe(down(500, 700), 1000);
        assert_eq!(
            tracker.observe(up(380, 712), 1300),
            Some(Swipe::Left),
            "right-to-left is the next-page swipe"
        );
        tracker.observe(down(300, 700), 2000);
        assert_eq!(
            tracker.observe(up(420, 690), 2300),
            Some(Swipe::Right),
            "left-to-right is the previous-page/back swipe"
        );
        tracker.observe(down(500, 700), 3000);
        assert_eq!(tracker.observe(up(500, 820), 3300), None, "vertical drag");
        tracker.observe(down(500, 700), 4000);
        assert_eq!(
            tracker.observe(up(600, 760), 4300),
            None,
            "diagonal is not a horizontal swipe"
        );
        tracker.observe(down(500, 700), 5000);
        assert_eq!(tracker.observe(up(530, 704), 5200), None, "tap jitter");
        tracker.observe(down(500, 700), 6000);
        assert_eq!(tracker.observe(TouchEvent::Cancel, 6100), None);
        assert_eq!(tracker.observe(up(300, 700), 6200), None, "cancelled");
        tracker.observe(down(500, 700), 7000);
        assert_eq!(
            tracker.observe(up(300, 700), 7000 + SWIPE_MAX_MILLIS + 1),
            None,
            "too slow"
        );
        assert_eq!(tracker.observe(up(300, 700), 8000), None, "no down");
        tracker.observe(down(500, 700), 9000);
        assert_eq!(tracker.observe(up(300, 700), 8999), None, "clock regressed");
        tracker.observe(down(500, 700), 10000);
        assert_eq!(
            tracker.observe(up(430, 700), 10300),
            Some(Swipe::Left),
            "the threshold itself is a swipe"
        );
        tracker.observe(down(500, 700), 11000);
        assert_eq!(
            tracker.observe(up(431, 700), 11300),
            None,
            "below threshold"
        );
    }
}
