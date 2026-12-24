//! Meters the audio thread writes and the editor reads: the diode stage's
//! reduction and the output level. Atomics only: no locks, no allocation.
use std::sync::atomic::{AtomicU32, Ordering};

/// The largest value published since it was last taken. One thread publishes,
/// another takes.
#[derive(Debug, Default)]
struct PeakCell {
    /// f32 bits of a non-negative value. For non-negative floats the bit
    /// patterns order like the values, so `fetch_max` keeps the larger one.
    bits: AtomicU32,
}

impl PeakCell {
    /// Records `value` (0 or more; anything not finite counts as 0), keeping
    /// the largest since the last `take`.
    fn publish(&self, value: f32) {
        let value = if value.is_finite() {
            value.max(0.0)
        } else {
            0.0
        };
        self.bits.fetch_max(value.to_bits(), Ordering::Relaxed);
    }

    /// The largest value published since the last call, then clears it.
    fn take(&self) -> f32 {
        f32::from_bits(self.bits.swap(0, Ordering::Relaxed))
    }
}

/// The diode stage's level reduction, shared between the audio thread and
/// the editor (`add-asymmetric-diode-stage`). It holds the largest reduction,
/// in dB, published since the editor last took it.
#[derive(Debug, Default)]
pub struct DiodeMeter {
    reduction_db: PeakCell,
}

impl DiodeMeter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a block's reduction (dB, 0 or more), keeping the largest
    /// since the last `take`.
    pub fn publish(&self, reduction_db: f32) {
        self.reduction_db.publish(reduction_db);
    }

    /// The largest reduction published since the last call, then clears it.
    pub fn take(&self) -> f32 {
        self.reduction_db.take()
    }
}

/// What an [`OutputMeter`] carries.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OutputLevels {
    /// Peaks after the output limiter, as linear gain (1 is 0 dBFS).
    pub left: f32,
    pub right: f32,
    /// How far the signal entering the limiter went over its ceiling, in dB;
    /// 0 when it stayed under.
    pub over_ceiling_db: f32,
}

/// The output level, shared between the audio thread and the editor
/// (`output-meter-and-fader-taper`): each value is the largest published
/// since the editor last took them.
#[derive(Debug, Default)]
pub struct OutputMeter {
    left: PeakCell,
    right: PeakCell,
    over_ceiling_db: PeakCell,
}

impl OutputMeter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a block's levels.
    pub fn publish(&self, levels: OutputLevels) {
        self.left.publish(levels.left);
        self.right.publish(levels.right);
        self.over_ceiling_db.publish(levels.over_ceiling_db);
    }

    /// The largest levels published since the last call, then clears them.
    pub fn take(&self) -> OutputLevels {
        OutputLevels {
            left: self.left.take(),
            right: self.right.take(),
            over_ceiling_db: self.over_ceiling_db.take(),
        }
    }
}

/// Follows one block's output for an [`OutputMeter`].
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct OutputPeaks {
    left: f32,
    right: f32,
    unlimited: f32,
}

impl OutputPeaks {
    /// Counts one frame: what leaves the plugin and what entered the limiter.
    /// `f32::max` skips not-a-number.
    #[inline]
    pub(crate) fn add(&mut self, limited: (f32, f32), unlimited: (f32, f32)) {
        self.left = self.left.max(limited.0.abs());
        self.right = self.right.max(limited.1.abs());
        self.unlimited = self.unlimited.max(unlimited.0.abs()).max(unlimited.1.abs());
    }

    /// The block's levels against the limiter's `ceiling` (linear). The
    /// signal before the limiter is compared with the ceiling, not with the
    /// limiter's output, which Lookahead delays.
    pub(crate) fn levels(&self, ceiling: f32) -> OutputLevels {
        let over_ceiling_db = if self.unlimited > ceiling {
            // The cap keeps an infinite sample a finite reading.
            (20.0 * (self.unlimited / ceiling).log10()).min(120.0)
        } else {
            0.0
        };
        OutputLevels {
            left: self.left,
            right: self.right,
            over_ceiling_db,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_largest_value_is_kept_until_taken() {
        let meter = OutputMeter::new();
        for (left, right, over_ceiling_db) in [(0.1, 0.5, 0.0), (0.3, 0.2, 4.0), (0.2, 0.1, 1.0)] {
            meter.publish(OutputLevels {
                left,
                right,
                over_ceiling_db,
            });
        }
        assert_eq!(
            meter.take(),
            OutputLevels {
                left: 0.3,
                right: 0.5,
                over_ceiling_db: 4.0
            }
        );
        assert_eq!(meter.take(), OutputLevels::default());
    }

    #[test]
    fn values_that_are_not_finite_or_negative_read_as_nothing() {
        let meter = DiodeMeter::new();
        for bad in [f32::NAN, f32::INFINITY, -3.0] {
            meter.publish(bad);
        }
        assert_eq!(meter.take(), 0.0);
        meter.publish(2.0);
        meter.publish(f32::NAN);
        assert_eq!(meter.take(), 2.0);
    }

    #[test]
    fn a_block_skips_not_a_number_and_caps_infinity() {
        let mut peaks = OutputPeaks::default();
        peaks.add((0.25, -0.5), (0.25, -0.5));
        peaks.add((f32::NAN, f32::NAN), (f32::NAN, f32::NAN));
        assert_eq!(
            peaks.levels(1.0),
            OutputLevels {
                left: 0.25,
                right: 0.5,
                over_ceiling_db: 0.0
            }
        );
        peaks.add((1.0, 1.0), (f32::INFINITY, 0.0));
        assert_eq!(peaks.levels(1.0).over_ceiling_db, 120.0);
    }
}
