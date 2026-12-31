//! Provisional landing-gear touchdown pulse from ground-contact count.
//!
//! Reference behavior: a pulse at gain 1.0 when the ground-contact count
//! increases; the first sample arms silently and invalid data resets.
//! The reference pulse filter holds for 80 ms. Mapper units require
//! independent verification.

use std::time::Duration;

use crate::shaker_common::MAX_FREQUENCY_HZ;
use crate::shaker_effects::{EffectLevels, LevelShape, PeakHold, ToneCommand};

pub const DEFAULT_FREQUENCY_HZ: f64 = 50.0;
const HOLD: Duration = Duration::from_millis(80);

#[derive(Clone, Copy, Debug)]
pub struct TouchdownSettings {
    pub frequency_hz: f64,
}

impl Default for TouchdownSettings {
    fn default() -> Self {
        Self {
            frequency_hz: DEFAULT_FREQUENCY_HZ,
        }
    }
}

impl TouchdownSettings {
    pub fn valid(self) -> bool {
        self.frequency_hz.is_finite()
            && self.frequency_hz > 0.0
            && self.frequency_hz <= MAX_FREQUENCY_HZ
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TouchdownOutput {
    pub command: ToneCommand,
    pub levels: EffectLevels,
}

#[derive(Debug, Default)]
pub struct Touchdown {
    previous: Option<u32>,
    last_time: Option<Duration>,
    hold: PeakHold,
    raw: Option<f64>,
    shaped: Option<f64>,
}

impl Touchdown {
    /// Consume one fresh sample. The first sample arms silently; a missing,
    /// stale, invalid or backwards sample clears the detector.
    pub fn update(
        &mut self,
        now: Duration,
        ground_contacts: Option<u32>,
        fresh: bool,
        settings: TouchdownSettings,
        shape: LevelShape,
    ) -> TouchdownOutput {
        let Some(ground_contacts) = ground_contacts else {
            return self.clear();
        };
        if !fresh
            || !settings.valid()
            || !shape.valid()
            || self.last_time.is_some_and(|last| now < last)
        {
            return self.clear();
        }
        let Some(previous) = self.previous.replace(ground_contacts) else {
            self.last_time = Some(now);
            self.raw = Some(0.0);
            self.shaped = Some(0.0);
            return self.output(now, 0.0, settings.frequency_hz);
        };
        // An increase means wheels touched down; a decrease or hold is quiet.
        let trigger = if ground_contacts > previous { 1.0 } else { 0.0 };
        let shaped = shape.apply(trigger);
        self.raw = Some(trigger);
        self.shaped = Some(shaped);
        self.last_time = Some(now);
        self.output(now, shaped, settings.frequency_hz)
    }

    /// Advance the hold without re-triggering the last sampled event.
    pub fn advance(&mut self, now: Duration, fresh: bool, frequency_hz: f64) -> TouchdownOutput {
        if !fresh || self.last_time.is_none_or(|last| now < last) {
            return self.clear();
        }
        self.last_time = Some(now);
        self.output(now, 0.0, frequency_hz)
    }

    fn output(&mut self, now: Duration, trigger: f64, frequency_hz: f64) -> TouchdownOutput {
        let held = self.hold.update(now, trigger, HOLD);
        TouchdownOutput {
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

    fn clear(&mut self) -> TouchdownOutput {
        *self = Self::default();
        TouchdownOutput::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> TouchdownSettings {
        TouchdownSettings::default()
    }

    #[test]
    fn first_sample_arms_silently_then_pulses_on_increase() {
        let mut touchdown = Touchdown::default();
        let shape = LevelShape::default();
        let armed = touchdown.update(Duration::ZERO, Some(2), true, settings(), shape);
        assert_eq!(armed.levels.raw, Some(0.0));
        assert_eq!(armed.command.level, 0.0);
        let pulse = touchdown.update(Duration::from_millis(10), Some(4), true, settings(), shape);
        assert_eq!(pulse.levels.raw, Some(1.0));
        assert_eq!(pulse.command.level, 1.0);
        // Holding the count is quiet but the hold keeps the pulse alive.
        let held = touchdown.update(Duration::from_millis(20), Some(4), true, settings(), shape);
        assert_eq!(held.levels.raw, Some(0.0));
        assert_eq!(held.command.level, 1.0);
        // After the 80 ms hold expires the output goes silent.
        let expired =
            touchdown.update(Duration::from_millis(110), Some(4), true, settings(), shape);
        assert_eq!(expired.command.level, 0.0);
    }

    #[test]
    fn decrease_and_equal_counts_stay_quiet() {
        let mut touchdown = Touchdown::default();
        let shape = LevelShape::default();
        touchdown.update(Duration::ZERO, Some(4), true, settings(), shape);
        let quiet = touchdown.update(Duration::from_millis(10), Some(2), true, settings(), shape);
        assert_eq!(quiet.levels.raw, Some(0.0));
        assert_eq!(quiet.command.level, 0.0);
    }

    #[test]
    fn missing_stale_and_invalid_clear_to_unavailable() {
        let mut touchdown = Touchdown::default();
        let shape = LevelShape::default();
        touchdown.update(Duration::ZERO, Some(2), true, settings(), shape);
        assert_eq!(
            touchdown
                .update(Duration::from_millis(10), None, true, settings(), shape)
                .levels
                .raw,
            None
        );
        // Stale advance clears.
        touchdown.update(Duration::from_millis(20), Some(2), true, settings(), shape);
        assert_eq!(
            touchdown
                .advance(Duration::from_millis(30), false, 50.0)
                .levels
                .raw,
            None
        );
        // Backwards time clears.
        touchdown.update(Duration::from_millis(40), Some(2), true, settings(), shape);
        assert_eq!(
            touchdown
                .update(Duration::from_millis(35), Some(4), true, settings(), shape)
                .levels
                .raw,
            None
        );
        assert!(!TouchdownSettings {
            frequency_hz: f64::NAN
        }
        .valid());
    }

    #[test]
    fn advance_keeps_hold_alive_between_frames() {
        let mut touchdown = Touchdown::default();
        let shape = LevelShape::default();
        touchdown.update(Duration::ZERO, Some(2), true, settings(), shape);
        touchdown.update(Duration::from_millis(10), Some(4), true, settings(), shape);
        let advanced = touchdown.advance(Duration::from_millis(50), true, 50.0);
        assert_eq!(advanced.command.level, 1.0);
        let expired = touchdown.advance(Duration::from_millis(100), true, 50.0);
        assert_eq!(expired.command.level, 0.0);
    }
}
