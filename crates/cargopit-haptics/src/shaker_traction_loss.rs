//! Experimental offline localized traction-loss detector.
//!
//! The trigger and 50 Hz carrier are provisional until matched telemetry and
//! output captures are available. This module is not used by live playback.

use crate::shaker_directional::value;
pub use crate::shaker_directional::{
    DirectionalOutput as TractionLossOutput, DirectionalValue as TractionLossValue,
};
use crate::shaker_effects::LevelShape;

const MIN_FORWARD_SPEED: f64 = 0.1;
const FULL_SPEED_KMH: f64 = 5.0;
const CARRIER_HZ: f64 = 50.0;

/// The caller must establish each signal's capability; missing is unavailable.
#[derive(Clone, Copy, Debug, Default)]
pub struct TractionLossInput {
    pub lateral: Option<f64>,
    pub forward: Option<f64>,
    pub speed_kmh: Option<f64>,
    pub airborne: Option<bool>,
}

/// Split the signed lateral-to-forward velocity ratio into left and right.
/// The aggregate is the stronger side. This detector has no temporal state;
/// callers must discard its output when telemetry expires.
pub fn traction_loss(input: TractionLossInput, shape: LevelShape) -> TractionLossOutput {
    let (Some(lateral), Some(forward), Some(speed), Some(airborne)) = (
        input.lateral,
        input.forward,
        input.speed_kmh,
        input.airborne,
    ) else {
        return TractionLossOutput::default();
    };
    if !shape.valid()
        || !lateral.is_finite()
        || !forward.is_finite()
        || !speed.is_finite()
        || speed < 0.0
    {
        return TractionLossOutput::default();
    }
    let speed_factor = (speed / FULL_SPEED_KMH).clamp(0.0, 1.0);
    let ratio = if airborne || speed_factor == 0.0 {
        0.0
    } else {
        lateral / forward.max(MIN_FORWARD_SPEED)
    };
    let left = value((-ratio).max(0.0) * speed_factor, shape, CARRIER_HZ);
    let right = value(ratio.max(0.0) * speed_factor, shape, CARRIER_HZ);
    TractionLossOutput {
        aggregate: value(ratio.abs() * speed_factor, shape, CARRIER_HZ),
        left,
        right,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shaker_effects::ToneCommand;

    fn input(lateral: f64, forward: f64, speed_kmh: f64) -> TractionLossInput {
        TractionLossInput {
            lateral: Some(lateral),
            forward: Some(forward),
            speed_kmh: Some(speed_kmh),
            airborne: Some(false),
        }
    }

    #[test]
    fn signs_speed_ramp_and_shape_produce_localized_levels() {
        let shape = LevelShape {
            gamma: 2.0,
            ..LevelShape::default()
        };
        let right = traction_loss(input(2.0, 10.0, 2.5), shape);
        assert!((right.right.levels.raw.unwrap() - 0.1).abs() < 1e-12);
        assert!((right.right.command.level - 0.01).abs() < 1e-12);
        assert_eq!(right.right.command.frequency_hz, CARRIER_HZ);
        assert_eq!(right.left.levels.raw, Some(0.0));
        assert_eq!(right.aggregate, right.right);
        let left = traction_loss(input(-2.0, 10.0, 5.0), LevelShape::default());
        assert_eq!(left.left.command.level, 0.2);
        assert_eq!(left.right.command.level, 0.0);
        assert_eq!(left.aggregate, left.left);
        let stopped = traction_loss(input(2.0, 0.0, 0.0), shape);
        assert_eq!(stopped.aggregate.levels.raw, Some(0.0));
        assert_eq!(stopped.aggregate.command, ToneCommand::default());
    }

    #[test]
    fn missing_invalid_and_airborne_inputs_remain_distinct() {
        let shape = LevelShape::default();
        let mut frame = input(1.0, 1.0, 10.0);
        frame.airborne = None;
        assert_eq!(traction_loss(frame, shape).aggregate.levels.raw, None);
        frame.airborne = Some(true);
        assert_eq!(traction_loss(frame, shape).aggregate.levels.raw, Some(0.0));
        frame.airborne = Some(false);
        frame.lateral = Some(f64::NAN);
        assert_eq!(traction_loss(frame, shape).aggregate.levels.raw, None);
        frame.lateral = Some(1.0);
        frame.speed_kmh = Some(-1.0);
        assert_eq!(traction_loss(frame, shape).aggregate.levels.raw, None);
        frame.speed_kmh = Some(10.0);
        frame.forward = Some(0.0);
        assert_eq!(traction_loss(frame, shape).aggregate.command.level, 1.0);
        frame.lateral = Some(f64::MAX);
        frame.speed_kmh = Some(0.0);
        assert_eq!(traction_loss(frame, shape).aggregate.levels.raw, Some(0.0));
    }
}
