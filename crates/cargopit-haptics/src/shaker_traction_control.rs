//! Offline traction-control intervention reference voice.
//!
//! The 44 Hz carrier and 80 ms hold follow the inspected reference settings.
//! Mapper flags and the response remain unverified against matched captures;
//! callers must explicitly supply an intervention flag, not a TC setting.

use std::time::Duration;

use crate::shaker_effects::{abs_flag_level, EffectLevels, LevelShape, PeakHold, ToneCommand};

const CARRIER_HZ: f64 = 44.0;
const HOLD: Duration = Duration::from_millis(80);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TractionControlOutput {
    pub command: ToneCommand,
    pub levels: EffectLevels,
}

#[derive(Debug, Default)]
pub struct TractionControl {
    hold: PeakHold,
    last_time: Option<Duration>,
    raw: Option<f64>,
    shaped: Option<f64>,
}

impl TractionControl {
    /// Consume one fresh telemetry sample. Missing, invalid or stale input
    /// clears the envelope and reports unavailable levels.
    pub fn update(
        &mut self,
        now: Duration,
        speed_kmh: Option<f64>,
        tc_active: Option<f64>,
        fresh: bool,
        shape: LevelShape,
    ) -> TractionControlOutput {
        let (Some(speed), Some(flag)) = (speed_kmh, tc_active) else {
            return self.clear();
        };
        if !fresh
            || !shape.valid()
            || !speed.is_finite()
            || speed < 0.0
            || !flag.is_finite()
            || flag < 0.0
            || self.last_time.is_some_and(|last| now < last)
        {
            return self.clear();
        }
        if speed == 0.0 {
            self.hold.reset();
        }
        let raw = abs_flag_level(flag > 0.0, speed);
        self.raw = Some(raw);
        self.shaped = Some(shape.apply(raw));
        self.last_time = Some(now);
        self.output(now)
    }

    /// Advance the hold without creating a new telemetry sample.
    pub fn advance(&mut self, now: Duration, fresh: bool) -> TractionControlOutput {
        if !fresh || self.last_time.is_none_or(|last| now < last) {
            return self.clear();
        }
        self.last_time = Some(now);
        self.output(now)
    }

    fn output(&mut self, now: Duration) -> TractionControlOutput {
        let Some(shaped) = self.shaped else {
            return TractionControlOutput::default();
        };
        let held = self.hold.update(now, shaped, HOLD);
        let command = if held > 0.0 {
            ToneCommand {
                frequency_hz: CARRIER_HZ,
                level: held,
            }
        } else {
            ToneCommand::default()
        };
        TractionControlOutput {
            command,
            levels: EffectLevels {
                raw: self.raw,
                shaped: self.shaped,
                envelope: Some(held),
            },
        }
    }

    fn clear(&mut self) -> TractionControlOutput {
        *self = Self::default();
        TractionControlOutput::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_flag_scales_holds_and_expires() {
        let mut effect = TractionControl::default();
        let shape = LevelShape::default();
        let hit = effect.update(Duration::ZERO, Some(5.0), Some(1.0), true, shape);
        assert_eq!(hit.levels.raw, Some(0.75));
        assert_eq!(hit.command.frequency_hz, CARRIER_HZ);
        assert_eq!(hit.command.level, 0.75);
        let off = effect.update(Duration::from_millis(10), Some(5.0), Some(0.0), true, shape);
        assert_eq!(off.levels.raw, Some(0.0));
        assert_eq!(off.levels.envelope, Some(0.75));
        assert_eq!(
            effect
                .advance(Duration::from_millis(79), true)
                .command
                .level,
            0.75
        );
        assert_eq!(
            effect
                .advance(Duration::from_millis(80), true)
                .command
                .level,
            0.0
        );
    }

    #[test]
    fn inactive_stale_invalid_and_stationary_are_distinct() {
        let shape = LevelShape::default();
        let mut effect = TractionControl::default();
        let zero = effect.update(Duration::ZERO, Some(10.0), Some(0.0), true, shape);
        assert_eq!(zero.levels.raw, Some(0.0));
        let missing = effect.update(Duration::from_millis(1), Some(10.0), None, true, shape);
        assert_eq!(missing.levels.raw, None);
        effect.update(Duration::from_millis(2), Some(10.0), Some(1.0), true, shape);
        let stopped = effect.update(Duration::from_millis(3), Some(0.0), Some(1.0), true, shape);
        assert_eq!(stopped.levels.envelope, Some(0.0));
        let bad = effect.update(
            Duration::from_millis(4),
            Some(10.0),
            Some(-1.0),
            true,
            shape,
        );
        assert_eq!(bad.levels.raw, None);
        effect.update(Duration::from_millis(5), Some(10.0), Some(1.0), true, shape);
        assert_eq!(
            effect.advance(Duration::from_millis(6), false).levels.raw,
            None
        );
        effect.update(Duration::from_millis(7), Some(10.0), Some(1.0), true, shape);
        assert_eq!(
            effect.advance(Duration::from_millis(6), true).levels.raw,
            None
        );
    }

    #[test]
    fn shaping_precedes_hold_and_active_samples_refresh_it() {
        let shape = LevelShape {
            gamma: 2.0,
            ..LevelShape::default()
        };
        let mut effect = TractionControl::default();
        let hit = effect.update(Duration::ZERO, Some(5.0), Some(1.0), true, shape);
        assert_eq!(hit.levels.shaped, Some(0.5625));
        assert_eq!(
            effect
                .advance(Duration::from_millis(70), true)
                .command
                .level,
            0.5625
        );
        effect.update(Duration::from_millis(80), Some(5.0), Some(0.0), true, shape);
        assert_eq!(
            effect
                .advance(Duration::from_millis(149), true)
                .command
                .level,
            0.5625
        );
        assert_eq!(
            effect
                .advance(Duration::from_millis(150), true)
                .command
                .level,
            0.0
        );
    }
}
