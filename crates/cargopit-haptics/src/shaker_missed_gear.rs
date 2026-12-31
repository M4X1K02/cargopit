//! Provisional missed-gear effect for manual-shift vehicles.
//!
//! Reference behavior: while the reported gear is neutral, the clutch is
//! below 20 percent and the runtime gear-engaged state is set, output
//! `RPM / (MaxRpm + 1)` at a default 44 Hz carrier. The engaged state is
//! controller UI state rather than telemetry, so captures must supply it
//! explicitly. The reference leaves the level unclamped; this detector
//! clamps it to 0..1. Mapper units require independent verification.

use crate::shaker_common::MAX_FREQUENCY_HZ;
use crate::shaker_effects::{EffectLevels, LevelShape, ToneCommand};

pub const DEFAULT_FREQUENCY_HZ: f64 = 44.0;
/// Reference clutch percentage below which a shift attempt counts as missed.
const CLUTCH_THRESHOLD: f64 = 20.0;
/// Simapi gear encoding: 1 is neutral.
const GEAR_NEUTRAL: u32 = 1;

#[derive(Clone, Copy, Debug)]
pub struct MissedGearSettings {
    pub frequency_hz: f64,
}

impl Default for MissedGearSettings {
    fn default() -> Self {
        Self {
            frequency_hz: DEFAULT_FREQUENCY_HZ,
        }
    }
}

impl MissedGearSettings {
    pub fn valid(self) -> bool {
        self.frequency_hz.is_finite()
            && self.frequency_hz > 0.0
            && self.frequency_hz <= MAX_FREQUENCY_HZ
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MissedGearOutput {
    pub command: ToneCommand,
    pub levels: EffectLevels,
}

/// Every input must be supplied; anything missing is unavailable, not zero.
/// A gear outside neutral, a high clutch or a cleared engaged state is
/// supported but quiet.
#[derive(Clone, Copy, Debug, Default)]
pub struct MissedGearInput {
    pub gear: Option<u32>,
    pub clutch: Option<f64>,
    pub gear_engaged: Option<bool>,
    pub rpm: Option<u32>,
    pub max_rpm: Option<u32>,
}

pub fn missed_gear(
    input: MissedGearInput,
    settings: MissedGearSettings,
    shape: LevelShape,
) -> MissedGearOutput {
    let MissedGearInput {
        gear,
        clutch,
        gear_engaged,
        rpm,
        max_rpm,
    } = input;
    let (Some(gear), Some(clutch), Some(gear_engaged), Some(rpm), Some(max_rpm)) =
        (gear, clutch, gear_engaged, rpm, max_rpm)
    else {
        return MissedGearOutput::default();
    };
    if !settings.valid() || !shape.valid() || !clutch.is_finite() {
        return MissedGearOutput::default();
    }
    let missed = gear == GEAR_NEUTRAL && clutch < CLUTCH_THRESHOLD && gear_engaged;
    let raw = if missed {
        (f64::from(rpm) / (f64::from(max_rpm) + 1.0)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let shaped = shape.apply(raw);
    MissedGearOutput {
        command: if shaped > 0.0 {
            ToneCommand {
                frequency_hz: settings.frequency_hz,
                level: shaped,
            }
        } else {
            ToneCommand::default()
        },
        levels: EffectLevels {
            raw: Some(raw),
            shaped: Some(shaped),
            envelope: Some(shaped),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn missed_inputs(rpm: u32) -> MissedGearInput {
        MissedGearInput {
            gear: Some(GEAR_NEUTRAL),
            clutch: Some(10.0),
            gear_engaged: Some(true),
            rpm: Some(rpm),
            max_rpm: Some(8000),
        }
    }

    #[test]
    fn missed_shift_outputs_rpm_fraction() {
        let settings = MissedGearSettings::default();
        let shape = LevelShape::default();
        let output = missed_gear(missed_inputs(4000), settings, shape);
        // The reference divides by MaxRpm + 1, so 4000/8001 is just under half.
        let raw = output.levels.raw.unwrap();
        assert!((raw - 0.5).abs() < 0.001);
        let level = output.command.level;
        assert!((level - 0.5).abs() < 0.001);
        assert_eq!(output.command.frequency_hz, 44.0);
    }

    #[test]
    fn every_condition_gates_the_output() {
        let settings = MissedGearSettings::default();
        let shape = LevelShape::default();
        // In gear: quiet.
        let mut input = missed_inputs(4000);
        input.gear = Some(2);
        assert_eq!(missed_gear(input, settings, shape).levels.raw, Some(0.0));
        // Clutch above the threshold: quiet.
        let mut input = missed_inputs(4000);
        input.clutch = Some(20.0);
        assert_eq!(missed_gear(input, settings, shape).levels.raw, Some(0.0));
        // Engaged state cleared: quiet.
        let mut input = missed_inputs(4000);
        input.gear_engaged = Some(false);
        assert_eq!(missed_gear(input, settings, shape).levels.raw, Some(0.0));
    }

    #[test]
    fn missing_inputs_are_unavailable_and_level_clamps() {
        let settings = MissedGearSettings::default();
        let shape = LevelShape::default();
        let mut input = missed_inputs(4000);
        input.gear = None;
        assert_eq!(missed_gear(input, settings, shape).levels.raw, None);
        let mut input = missed_inputs(4000);
        input.clutch = None;
        assert_eq!(missed_gear(input, settings, shape).levels.raw, None);
        let mut input = missed_inputs(4000);
        input.gear_engaged = None;
        assert_eq!(missed_gear(input, settings, shape).levels.raw, None);
        let mut input = missed_inputs(4000);
        input.rpm = None;
        assert_eq!(missed_gear(input, settings, shape).levels.raw, None);
        let mut input = missed_inputs(4000);
        input.clutch = Some(f64::NAN);
        assert_eq!(missed_gear(input, settings, shape).levels.raw, None);
        // Deviation: the reference is unclamped; over-rev reads full scale.
        let input = missed_inputs(16000);
        assert_eq!(missed_gear(input, settings, shape).levels.raw, Some(1.0));
        assert!(!MissedGearSettings { frequency_hz: 0.0 }.valid());
    }
}
