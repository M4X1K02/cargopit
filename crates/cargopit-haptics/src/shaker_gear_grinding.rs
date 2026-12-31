//! Provisional gear-grinding effect driven by the game's grinding signal.
//!
//! Reference behavior: while the grinding signal is positive, output
//! `Offset(0, 0.8, RPM percent)` at a default 44 Hz carrier. The RPM
//! percent is `rpm / max_rpm` clamped to 0..1; a zero maximum reports
//! unavailable because the reference percent would divide by zero.
//! Mapper units require independent verification.

use crate::shaker_common::MAX_FREQUENCY_HZ;
use crate::shaker_effects::{EffectLevels, LevelShape, ToneCommand};

pub const DEFAULT_FREQUENCY_HZ: f64 = 44.0;
/// Reference RPM percent that reaches full level.
const FULL_SCALE_RPM_PERCENT: f64 = 0.8;

#[derive(Clone, Copy, Debug)]
pub struct GearGrindingSettings {
    pub frequency_hz: f64,
}

impl Default for GearGrindingSettings {
    fn default() -> Self {
        Self {
            frequency_hz: DEFAULT_FREQUENCY_HZ,
        }
    }
}

impl GearGrindingSettings {
    pub fn valid(self) -> bool {
        self.frequency_hz.is_finite()
            && self.frequency_hz > 0.0
            && self.frequency_hz <= MAX_FREQUENCY_HZ
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GearGrindingOutput {
    pub command: ToneCommand,
    pub levels: EffectLevels,
}

/// A missing grinding signal, RPM or maximum RPM is unavailable, not zero.
/// A non-positive grinding signal is supported but quiet.
pub fn gear_grinding(
    grinding: Option<f64>,
    rpm: Option<u32>,
    max_rpm: Option<u32>,
    settings: GearGrindingSettings,
    shape: LevelShape,
) -> GearGrindingOutput {
    let (Some(grinding), Some(rpm), Some(max_rpm)) = (grinding, rpm, max_rpm) else {
        return GearGrindingOutput::default();
    };
    if !settings.valid() || !shape.valid() || !grinding.is_finite() || max_rpm == 0 {
        return GearGrindingOutput::default();
    }
    let raw = if grinding > 0.0 {
        let rpm_percent = (f64::from(rpm) / f64::from(max_rpm)).clamp(0.0, 1.0);
        (rpm_percent / FULL_SCALE_RPM_PERCENT).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let shaped = shape.apply(raw);
    GearGrindingOutput {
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
    fn grinding_scales_with_rpm_percent() {
        let settings = GearGrindingSettings::default();
        let shape = LevelShape::default();
        // The reference reaches full level at 80 percent of maximum RPM.
        let full = gear_grinding(Some(1.0), Some(6400), Some(8000), settings, shape);
        assert_eq!(full.levels.raw, Some(1.0));
        assert_eq!(full.command.level, 1.0);
        let half = gear_grinding(Some(1.0), Some(3200), Some(8000), settings, shape);
        assert_eq!(half.levels.raw, Some(0.5));
        assert_eq!(half.command.level, 0.5);
        // Over-rev stays clamped.
        let over = gear_grinding(Some(1.0), Some(16000), Some(8000), settings, shape);
        assert_eq!(over.levels.raw, Some(1.0));
    }

    #[test]
    fn quiet_signal_is_distinct_from_unavailable() {
        let settings = GearGrindingSettings::default();
        let shape = LevelShape::default();
        let quiet = gear_grinding(Some(0.0), Some(4000), Some(8000), settings, shape);
        assert_eq!(quiet.levels.raw, Some(0.0));
        assert_eq!(quiet.command.level, 0.0);
        let negative = gear_grinding(Some(-1.0), Some(4000), Some(8000), settings, shape);
        assert_eq!(negative.levels.raw, Some(0.0));
        assert_eq!(
            gear_grinding(None, Some(4000), Some(8000), settings, shape)
                .levels
                .raw,
            None
        );
        assert_eq!(
            gear_grinding(Some(1.0), None, Some(8000), settings, shape)
                .levels
                .raw,
            None
        );
        assert_eq!(
            gear_grinding(Some(f64::NAN), Some(4000), Some(8000), settings, shape)
                .levels
                .raw,
            None
        );
        // A zero maximum cannot produce the reference RPM percent.
        assert_eq!(
            gear_grinding(Some(1.0), Some(4000), Some(0), settings, shape)
                .levels
                .raw,
            None
        );
        assert!(!GearGrindingSettings {
            frequency_hz: f64::INFINITY
        }
        .valid());
    }

    #[test]
    fn shaping_applies_on_top() {
        let settings = GearGrindingSettings::default();
        let shape = LevelShape {
            gamma: 2.0,
            ..LevelShape::default()
        };
        let half = gear_grinding(Some(1.0), Some(3200), Some(8000), settings, shape);
        assert_eq!(half.levels.raw, Some(0.5));
        assert_eq!(half.levels.shaped, Some(0.25));
        assert_eq!(half.command.level, 0.25);
    }
}
