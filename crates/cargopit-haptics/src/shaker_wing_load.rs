//! Provisional flight wing-load effect from airborne pitch and roll rates.
//!
//! Reference behavior: value = sqrt((pitch rate * 2)^2 + (roll rate / 2)^2),
//! normalized against max = 150 - sensitivity / 100 * 150, then squared.
//! Mapper units and the capability gates require independent verification.

use crate::shaker_common::{MAX_FREQUENCY_HZ, PERCENT_SCALE};
use crate::shaker_effects::{EffectLevels, LevelShape, ToneCommand};

pub const DEFAULT_SENSITIVITY: f64 = 50.0;
pub const DEFAULT_FREQUENCY_HZ: f64 = 50.0;
/// Reference scale factor before sensitivity reduction.
const LOAD_RANGE: f64 = 150.0;

#[derive(Clone, Copy, Debug)]
pub struct WingLoadSettings {
    pub sensitivity: f64,
    pub frequency_hz: f64,
}

impl Default for WingLoadSettings {
    fn default() -> Self {
        Self {
            sensitivity: DEFAULT_SENSITIVITY,
            frequency_hz: DEFAULT_FREQUENCY_HZ,
        }
    }
}

impl WingLoadSettings {
    pub fn valid(self) -> bool {
        self.sensitivity.is_finite()
            && (0.0..=100.0).contains(&self.sensitivity)
            && self.frequency_hz.is_finite()
            && self.frequency_hz > 0.0
            && self.frequency_hz <= MAX_FREQUENCY_HZ
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WingLoadOutput {
    pub command: ToneCommand,
    pub levels: EffectLevels,
}

/// Both rates must be supplied; a missing rate is unavailable, not zero.
/// Invalid settings, shape or non-finite rates also report unavailable.
pub fn wing_load(
    pitch_rate: Option<f64>,
    roll_rate: Option<f64>,
    settings: WingLoadSettings,
    shape: LevelShape,
) -> WingLoadOutput {
    let (Some(pitch), Some(roll)) = (pitch_rate, roll_rate) else {
        return WingLoadOutput::default();
    };
    if !settings.valid() || !shape.valid() || !pitch.is_finite() || !roll.is_finite() {
        return WingLoadOutput::default();
    }
    let value = (pitch * 2.0).hypot(roll / 2.0);
    let max = LOAD_RANGE - settings.sensitivity / PERCENT_SCALE * LOAD_RANGE;
    // Deviation: sensitivity 100 collapses the reference range to zero, where
    // the reference divides by zero. Any load then reads full scale.
    let normalized = if max <= 0.0 {
        if value > 0.0 {
            1.0
        } else {
            0.0
        }
    } else {
        (value / max).clamp(0.0, 1.0)
    };
    // The reference squares the normalized offset as its transfer curve.
    let raw = normalized * normalized;
    let shaped = shape.apply(raw);
    WingLoadOutput {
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

    #[test]
    fn load_normalizes_and_squares() {
        let settings = WingLoadSettings::default();
        let shape = LevelShape::default();
        // Pitch 37.5 deg/s with no roll: value 75 = max at sensitivity 50.
        let full = wing_load(Some(37.5), Some(0.0), settings, shape);
        assert_eq!(full.levels.raw, Some(1.0));
        assert_eq!(full.command.level, 1.0);
        // Half the rate quarters the squared level.
        let half = wing_load(Some(18.75), Some(0.0), settings, shape);
        assert_eq!(half.levels.raw, Some(0.25));
        assert_eq!(half.command.level, 0.25);
        // Roll contributes at half weight: roll 150 -> value 75.
        let roll_only = wing_load(Some(0.0), Some(150.0), settings, shape);
        assert_eq!(roll_only.levels.raw, Some(1.0));
        assert_eq!(
            wing_load(Some(0.0), Some(0.0), settings, shape).levels.raw,
            Some(0.0)
        );
    }

    #[test]
    fn shaping_applies_on_top_of_the_reference_curve() {
        let settings = WingLoadSettings::default();
        let shape = LevelShape {
            gamma: 2.0,
            ..LevelShape::default()
        };
        let half = wing_load(Some(18.75), Some(0.0), settings, shape);
        assert_eq!(half.levels.raw, Some(0.25));
        assert_eq!(half.levels.shaped, Some(0.0625));
        assert_eq!(half.command.level, 0.0625);
    }

    #[test]
    fn missing_invalid_and_extreme_rates_are_distinct() {
        let settings = WingLoadSettings::default();
        let shape = LevelShape::default();
        assert_eq!(wing_load(None, Some(0.0), settings, shape).levels.raw, None);
        assert_eq!(wing_load(Some(0.0), None, settings, shape).levels.raw, None);
        assert_eq!(
            wing_load(Some(f64::NAN), Some(0.0), settings, shape)
                .levels
                .raw,
            None
        );
        assert_eq!(
            wing_load(Some(0.0), Some(0.0), settings, shape).levels.raw,
            Some(0.0)
        );
        // Finite extremes stay finite after the hypot.
        let extreme = wing_load(Some(f64::MAX), Some(f64::MAX), settings, shape);
        assert_eq!(extreme.levels.raw, Some(1.0));
        assert!(!WingLoadSettings {
            sensitivity: 101.0,
            ..settings
        }
        .valid());
        assert!(!WingLoadSettings {
            frequency_hz: f64::INFINITY,
            ..settings
        }
        .valid());
    }

    #[test]
    fn collapsed_range_reads_any_load_full_scale() {
        let settings = WingLoadSettings {
            sensitivity: 100.0,
            ..WingLoadSettings::default()
        };
        let shape = LevelShape::default();
        assert_eq!(
            wing_load(Some(0.0), Some(0.0), settings, shape).levels.raw,
            Some(0.0)
        );
        assert_eq!(
            wing_load(Some(0.1), Some(0.0), settings, shape).levels.raw,
            Some(1.0)
        );
    }
}
