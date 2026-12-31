//! Provisional directional G-force effect. Input is explicitly supplied in g units.
//! Mapper support and its sign conventions require independent verification.

use crate::shaker_common::MAX_FREQUENCY_HZ;
use crate::shaker_directional::{value, DirectionalOutput};
use crate::shaker_effects::LevelShape;

pub const DEFAULT_FULL_SCALE_G: f64 = 2.0;
pub const DEFAULT_FREQUENCY_HZ: f64 = 50.0;

#[derive(Clone, Copy, Debug)]
pub struct GForceSettings {
    pub full_scale_g: f64,
    pub frequency_hz: f64,
}

impl Default for GForceSettings {
    fn default() -> Self {
        Self {
            full_scale_g: DEFAULT_FULL_SCALE_G,
            frequency_hz: DEFAULT_FREQUENCY_HZ,
        }
    }
}

impl GForceSettings {
    pub fn valid(self) -> bool {
        self.full_scale_g.is_finite()
            && self.full_scale_g > 0.0
            && self.frequency_hz.is_finite()
            && self.frequency_hz > 0.0
            && self.frequency_hz <= MAX_FREQUENCY_HZ
    }
}

/// Positive acceleration is assigned to `right`, negative to `left`. The caller maps those signs to physical locations.
/// Missing, stale or invalid input remains unavailable rather than a zero.
pub fn signed_g_force(
    input: Option<f64>,
    settings: GForceSettings,
    shape: LevelShape,
) -> DirectionalOutput {
    let Some(input) = input else {
        return DirectionalOutput::default();
    };
    if !input.is_finite() || !settings.valid() || !shape.valid() {
        return DirectionalOutput::default();
    }
    // Clamp before division to avoid overflowing on finite extreme inputs.
    let normalized =
        input.clamp(-settings.full_scale_g, settings.full_scale_g) / settings.full_scale_g;
    DirectionalOutput {
        aggregate: value(normalized.abs(), shape, settings.frequency_hz),
        left: value((-normalized).max(0.0), shape, settings.frequency_hz),
        right: value(normalized.max(0.0), shape, settings.frequency_hz),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_acceleration_is_localized_and_shaped() {
        let settings = GForceSettings::default();
        let shape = LevelShape {
            gamma: 2.0,
            ..LevelShape::default()
        };
        let right = signed_g_force(Some(1.0), settings, shape);
        assert_eq!(right.right.levels.raw, Some(0.5));
        assert_eq!(right.right.command.level, 0.25);
        assert_eq!(right.left.levels.raw, Some(0.0));
        assert_eq!(right.aggregate, right.right);
        let left = signed_g_force(Some(-4.0), settings, shape);
        assert_eq!(left.left.command.level, 1.0);
        assert_eq!(left.right.command.level, 0.0);
        assert_eq!(left.aggregate, left.left);
    }

    #[test]
    fn missing_invalid_and_zero_are_distinct() {
        let settings = GForceSettings::default();
        let shape = LevelShape::default();
        assert_eq!(
            signed_g_force(None, settings, shape).aggregate.levels.raw,
            None
        );
        assert_eq!(
            signed_g_force(Some(f64::NAN), settings, shape)
                .aggregate
                .levels
                .raw,
            None
        );
        assert_eq!(
            signed_g_force(Some(0.0), settings, shape)
                .aggregate
                .levels
                .raw,
            Some(0.0)
        );
        assert_eq!(
            signed_g_force(Some(f64::MAX), settings, shape)
                .aggregate
                .levels
                .raw,
            Some(1.0)
        );
        assert!(!GForceSettings {
            full_scale_g: 0.0,
            ..settings
        }
        .valid());
    }
}
