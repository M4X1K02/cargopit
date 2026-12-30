//! Provisional offline speed-band effect, pending reference capture validation.

use crate::shaker_effects::{EffectLevels, LevelShape, ToneCommand};

pub const DEFAULT_MIN_KMH: f64 = 0.0;
pub const DEFAULT_MAX_KMH: f64 = 200.0;
pub const DEFAULT_CARRIER_HZ: f64 = 50.0;
// Below the 48 kHz renderer's Nyquist frequency.
pub const MAX_CARRIER_HZ: f64 = 20_000.0;

#[derive(Clone, Copy, Debug)]
pub struct SpeedSettings {
    pub min_kmh: f64,
    pub max_kmh: f64,
    pub frequency_hz: f64,
}

impl Default for SpeedSettings {
    fn default() -> Self {
        Self {
            min_kmh: DEFAULT_MIN_KMH,
            max_kmh: DEFAULT_MAX_KMH,
            frequency_hz: DEFAULT_CARRIER_HZ,
        }
    }
}

impl SpeedSettings {
    pub fn valid(self) -> bool {
        self.min_kmh.is_finite()
            && self.max_kmh.is_finite()
            && self.min_kmh >= 0.0
            && self.max_kmh > self.min_kmh
            && self.frequency_hz.is_finite()
            && self.frequency_hz > 0.0
            && self.frequency_hz <= MAX_CARRIER_HZ
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpeedOutput {
    pub command: ToneCommand,
    pub levels: EffectLevels,
}

/// A missing speed denotes unavailable or stale telemetry, distinct from zero.
pub fn speed(speed_kmh: Option<f64>, settings: SpeedSettings, shape: LevelShape) -> SpeedOutput {
    let Some(speed_kmh) = speed_kmh else {
        return SpeedOutput::default();
    };
    if !settings.valid() || !shape.valid() || !speed_kmh.is_finite() || speed_kmh < 0.0 {
        return SpeedOutput::default();
    }
    let raw =
        ((speed_kmh - settings.min_kmh) / (settings.max_kmh - settings.min_kmh)).clamp(0.0, 1.0);
    let shaped = shape.apply(raw);
    SpeedOutput {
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
    fn speed_band_clamps_and_shapes() {
        let settings = SpeedSettings {
            min_kmh: 20.0,
            max_kmh: 120.0,
            frequency_hz: 40.0,
        };
        let shape = LevelShape {
            gamma: 2.0,
            ..LevelShape::default()
        };
        assert_eq!(speed(Some(0.0), settings, shape).levels.raw, Some(0.0));
        let middle = speed(Some(70.0), settings, shape);
        assert_eq!(middle.levels.raw, Some(0.5));
        assert_eq!(middle.command.level, 0.25);
        assert_eq!(middle.command.frequency_hz, 40.0);
        assert_eq!(speed(Some(200.0), settings, shape).command.level, 1.0);
    }

    #[test]
    fn unavailable_input_is_distinct_from_stopped() {
        let settings = SpeedSettings::default();
        let shape = LevelShape::default();
        assert_eq!(speed(None, settings, shape).levels.raw, None);
        assert_eq!(speed(Some(f64::NAN), settings, shape).levels.raw, None);
        assert_eq!(speed(Some(-1.0), settings, shape).levels.raw, None);
        assert_eq!(speed(Some(0.0), settings, shape).levels.raw, Some(0.0));
        assert!(!SpeedSettings {
            max_kmh: 0.0,
            ..settings
        }
        .valid());
        assert!(!SpeedSettings {
            frequency_hz: f64::INFINITY,
            ..settings
        }
        .valid());
    }
}
