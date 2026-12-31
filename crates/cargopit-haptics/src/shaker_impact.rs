//! Provisional chassis impact based on changes in local velocity.
//! Mapper units and trigger behavior must be validated against captures.

use std::time::Duration;

use crate::shaker_common::MAX_FREQUENCY_HZ;
use crate::shaker_effects::{EffectLevels, LevelShape, PeakHold, ToneCommand};

pub const DEFAULT_THRESHOLD_MPS: f64 = 1.0;
pub const DEFAULT_FULL_SCALE_MPS: f64 = 5.0;
pub const DEFAULT_FREQUENCY_HZ: f64 = 50.0;
const HOLD: Duration = Duration::from_millis(80);

#[derive(Clone, Copy, Debug)]
pub struct ImpactSettings {
    pub threshold_mps: f64,
    pub full_scale_mps: f64,
    pub frequency_hz: f64,
}

impl Default for ImpactSettings {
    fn default() -> Self {
        Self {
            threshold_mps: DEFAULT_THRESHOLD_MPS,
            full_scale_mps: DEFAULT_FULL_SCALE_MPS,
            frequency_hz: DEFAULT_FREQUENCY_HZ,
        }
    }
}

impl ImpactSettings {
    pub fn valid(self) -> bool {
        self.threshold_mps.is_finite()
            && self.full_scale_mps.is_finite()
            && self.threshold_mps >= 0.0
            && self.full_scale_mps > self.threshold_mps
            && self.frequency_hz.is_finite()
            && self.frequency_hz > 0.0
            && self.frequency_hz <= MAX_FREQUENCY_HZ
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ImpactOutput {
    pub command: ToneCommand,
    pub levels: EffectLevels,
}

#[derive(Debug, Default)]
pub struct Impact {
    previous: Option<[f64; 3]>,
    last_time: Option<Duration>,
    hold: PeakHold,
    raw: Option<f64>,
    shaped: Option<f64>,
}

impl Impact {
    /// A valid first sample arms the detector without inventing an impact.
    /// Missing, stale, invalid or backwards samples clear its history.
    pub fn update(
        &mut self,
        now: Duration,
        velocity: [Option<f64>; 3],
        fresh: bool,
        settings: ImpactSettings,
        shape: LevelShape,
    ) -> ImpactOutput {
        let [Some(x), Some(y), Some(z)] = velocity else {
            return self.clear();
        };
        let velocity = [x, y, z];
        if !fresh
            || !settings.valid()
            || !shape.valid()
            || velocity.iter().any(|value| !value.is_finite())
            || self.last_time.is_some_and(|last| now < last)
        {
            return self.clear();
        }
        let Some(previous) = self.previous.replace(velocity) else {
            self.last_time = Some(now);
            self.raw = Some(0.0);
            self.shaped = Some(0.0);
            return self.output(now, 0.0, settings.frequency_hz);
        };
        let delta = (x - previous[0])
            .hypot(y - previous[1])
            .hypot(z - previous[2]);
        let raw = ((delta - settings.threshold_mps)
            / (settings.full_scale_mps - settings.threshold_mps))
            .clamp(0.0, 1.0);
        let shaped = shape.apply(raw);
        self.raw = Some(raw);
        self.shaped = Some(shaped);
        self.last_time = Some(now);
        self.output(now, shaped, settings.frequency_hz)
    }

    /// Advance the hold without re-triggering the last sampled event.
    pub fn advance(&mut self, now: Duration, fresh: bool, frequency_hz: f64) -> ImpactOutput {
        if !fresh || self.last_time.is_none_or(|last| now < last) {
            return self.clear();
        }
        self.last_time = Some(now);
        self.output(now, 0.0, frequency_hz)
    }

    fn output(&mut self, now: Duration, trigger: f64, frequency_hz: f64) -> ImpactOutput {
        let held = self.hold.update(now, trigger, HOLD);
        ImpactOutput {
            command: if held > 0.0 {
                ToneCommand {
                    frequency_hz,
                    level: held,
                }
            } else {
                ToneCommand::default()
            },
            levels: EffectLevels {
                raw: self.raw,
                shaped: self.shaped,
                envelope: Some(held),
            },
        }
    }

    fn clear(&mut self) -> ImpactOutput {
        *self = Self::default();
        ImpactOutput::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn velocity(x: f64) -> [Option<f64>; 3] {
        [Some(x), Some(0.0), Some(0.0)]
    }

    #[test]
    fn only_new_samples_trigger_and_hold_expires() {
        let mut impact = Impact::default();
        let settings = ImpactSettings::default();
        let shape = LevelShape::default();
        assert_eq!(
            impact
                .update(Duration::ZERO, velocity(10.0), true, settings, shape)
                .command
                .level,
            0.0
        );
        let hit = impact.update(
            Duration::from_millis(10),
            velocity(13.0),
            true,
            settings,
            shape,
        );
        assert_eq!(hit.levels.raw, Some(0.5));
        assert_eq!(hit.command.frequency_hz, DEFAULT_FREQUENCY_HZ);
        assert_eq!(
            impact
                .advance(Duration::from_millis(89), true, settings.frequency_hz)
                .command
                .level,
            0.5
        );
        assert_eq!(
            impact
                .advance(Duration::from_millis(90), true, settings.frequency_hz)
                .command
                .level,
            0.0
        );
    }

    #[test]
    fn missing_invalid_and_stale_clear_history_without_false_hits() {
        let mut impact = Impact::default();
        let settings = ImpactSettings::default();
        let shape = LevelShape::default();
        impact.update(Duration::ZERO, velocity(0.0), true, settings, shape);
        assert_eq!(
            impact
                .update(
                    Duration::from_millis(1),
                    [None, Some(0.0), Some(0.0)],
                    true,
                    settings,
                    shape
                )
                .levels
                .raw,
            None
        );
        assert_eq!(
            impact
                .update(
                    Duration::from_millis(2),
                    velocity(100.0),
                    true,
                    settings,
                    shape
                )
                .command
                .level,
            0.0
        );
        assert_eq!(
            impact
                .update(
                    Duration::from_millis(3),
                    velocity(f64::NAN),
                    true,
                    settings,
                    shape
                )
                .levels
                .raw,
            None
        );
        impact.update(
            Duration::from_millis(4),
            velocity(0.0),
            true,
            settings,
            shape,
        );
        assert_eq!(
            impact
                .advance(Duration::from_millis(5), false, settings.frequency_hz)
                .levels
                .raw,
            None
        );
        assert_eq!(
            impact
                .update(
                    Duration::from_millis(6),
                    velocity(100.0),
                    true,
                    settings,
                    shape
                )
                .command
                .level,
            0.0
        );
    }
}
