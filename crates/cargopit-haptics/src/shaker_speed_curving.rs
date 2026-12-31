//! Faithful port of ShakeIt's localized speed (speed curving) effect.
//!
//! Reference behavior: the container spawns one Left and one Right instance.
//! The level is `band * (1 - bias)`, or `band * max(0, -2 * bias)` with
//! OnlyInTurns, where `band` is the clamped normalize
//! `Offset(LowSpeed, max, |speed|)` and `bias = Offset(-span, span, yaw) * 2 - 1`
//! with `span = (101 - Curvature) / 100 * 100`. `max` is the container's
//! HighSpeed or, with AutoMaxSpeed, the adaptive maximum scaled by
//! MaxSpeedPercent; the adaptive maximum ratchets toward the observed speed
//! by at most 2 kmh per frame. The Right instance negates the yaw rate
//! before the curvature bias; every other placement keeps its sign.
//!
//! Deviations: the reference prefers the calibrated GroundSpeed and
//! DefaultMaxSpeed fields, which the host telemetry does not provide; speed
//! uses the frame's speed_kmh and the adaptive maximum starts from zero
//! (GetValueOrDefault semantics), which saturates the band at steady speed.
//! The reference's raw value can reach 2.0; the shared level path clamps to
//! 0..1 like every other effect. Stale or invalid input resets the adaptive
//! maximum, where the reference retains it until ResetData. Mapper units
//! (yaw degrees per second) and reference captures require independent
//! verification.

use std::time::Duration;

use crate::shaker_common::{MAX_FREQUENCY_HZ, PERCENT_SCALE};
use crate::shaker_directional::{value, DirectionalValue};
use crate::shaker_effects::LevelShape;

/// LocalizedSpeedContainer constructor default.
pub const DEFAULT_LOW_SPEED: f64 = 5.0;
/// LocalizedSpeedContainer constructor default.
pub const DEFAULT_HIGH_SPEED: f64 = 120.0;
/// LocalizedSpeedContainer constructor default.
pub const DEFAULT_MAX_SPEED_PERCENT: f64 = 90.0;
/// LocalizedSpeedContainer constructor default.
pub const DEFAULT_CURVATURE: f64 = 50.0;
/// SetAudioDefaults tone frequency.
pub const DEFAULT_FREQUENCY_HZ: f64 = 55.0;
/// Reference adaptive ramp: MaxSpeed grows by at most this per frame.
const MAX_SPEED_RAMP: f64 = 2.0;
/// Reference curvature span centers on (101 - Curvature).
const CURVATURE_CENTER: f64 = 101.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpeedCurvingOutput {
    /// All and Left placements: normal yaw sign.
    pub aggregate: DirectionalValue,
    /// Right placement: the reference negates yaw before the curvature bias.
    pub right: DirectionalValue,
}

#[derive(Clone, Copy, Debug)]
pub struct SpeedCurvingSettings {
    pub low_speed: f64,
    pub high_speed: f64,
    pub auto_max_speed: bool,
    pub max_speed_percent: f64,
    pub only_in_turns: bool,
    pub curvature: f64,
    pub frequency_hz: f64,
}

impl Default for SpeedCurvingSettings {
    fn default() -> Self {
        Self {
            low_speed: DEFAULT_LOW_SPEED,
            high_speed: DEFAULT_HIGH_SPEED,
            auto_max_speed: true,
            max_speed_percent: DEFAULT_MAX_SPEED_PERCENT,
            only_in_turns: false,
            curvature: DEFAULT_CURVATURE,
            frequency_hz: DEFAULT_FREQUENCY_HZ,
        }
    }
}

impl SpeedCurvingSettings {
    pub fn valid(self) -> bool {
        self.low_speed.is_finite()
            && self.low_speed >= 0.0
            && self.high_speed.is_finite()
            && self.high_speed >= 0.0
            && self.max_speed_percent.is_finite()
            && (0.0..=100.0).contains(&self.max_speed_percent)
            && self.curvature.is_finite()
            && (0.0..=100.0).contains(&self.curvature)
            && self.frequency_hz.is_finite()
            && self.frequency_hz > 0.0
            && self.frequency_hz <= MAX_FREQUENCY_HZ
    }
}

/// Telemetry inputs for one speed-curving frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct SpeedCurvingInput {
    pub speed_kmh: Option<f64>,
    /// Signed yaw rate in degrees per second; the sign convention follows
    /// the reference mapper and requires independent verification.
    pub yaw_rate: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SpeedCurving {
    max_speed: f64,
    last_output: Option<SpeedCurvingOutput>,
    last_time: Option<Duration>,
}

impl SpeedCurving {
    /// Consume one fresh sample. Missing, invalid, stale or backwards input
    /// resets the adaptive maximum and reports unavailable levels.
    pub fn update(
        &mut self,
        now: Duration,
        input: SpeedCurvingInput,
        fresh: bool,
        settings: SpeedCurvingSettings,
        shape: LevelShape,
    ) -> SpeedCurvingOutput {
        let (Some(speed_kmh), Some(yaw_rate)) = (input.speed_kmh, input.yaw_rate) else {
            return self.clear();
        };
        if !fresh
            || !settings.valid()
            || !shape.valid()
            || !speed_kmh.is_finite()
            || !yaw_rate.is_finite()
            || self.last_time.is_some_and(|last| now < last)
        {
            return self.clear();
        }
        // Adaptive maximum: ratchet toward the observed speed by at most
        // MAX_SPEED_RAMP per fresh sample, mirroring the reference Min/Max
        // pair inside the speed gate.
        if speed_kmh > self.max_speed {
            self.max_speed = (self.max_speed + MAX_SPEED_RAMP).min(speed_kmh.max(self.max_speed));
        }
        let max = if settings.auto_max_speed {
            self.max_speed.max(0.0) * settings.max_speed_percent / PERCENT_SCALE
        } else {
            settings.high_speed
        };
        let band = offset(settings.low_speed, max, speed_kmh.abs(), true);
        // The reference divides by 100 and multiplies again; keep that order.
        let span = (CURVATURE_CENTER - settings.curvature) / 100.0 * 100.0;
        let output = SpeedCurvingOutput {
            aggregate: value(
                level(band, yaw_rate, span, settings),
                shape,
                settings.frequency_hz,
            ),
            right: value(
                level(band, -yaw_rate, span, settings),
                shape,
                settings.frequency_hz,
            ),
        };
        self.last_output = Some(output);
        self.last_time = Some(now);
        output
    }

    /// Hold the most recent output between frames. The reference recomputes
    /// only on game-data updates and carries no time-dependent state.
    pub fn advance(&mut self, now: Duration, fresh: bool) -> SpeedCurvingOutput {
        if !fresh || self.last_time.is_some_and(|last| now < last) {
            return self.clear();
        }
        self.last_output.unwrap_or_default()
    }

    fn clear(&mut self) -> SpeedCurvingOutput {
        *self = Self::default();
        SpeedCurvingOutput::default()
    }
}

/// One instance's level: `band * (1 - bias)` or the OnlyInTurns gate
/// `band * max(0, -2 * bias)`, mirroring the reference expression order.
fn level(band: f64, yaw: f64, span: f64, settings: SpeedCurvingSettings) -> f64 {
    let bias = offset(-span, span, yaw, true) * 2.0 - 1.0;
    if settings.only_in_turns {
        band * ((0.0 - bias) * 2.0).max(0.0)
    } else {
        band - band * bias
    }
}

/// Clamped linear normalize recovered from WoteverCommon's
/// `MathExtensions.Offset` (CIL-verified): a degenerate band returns 0, an
/// inverted band swaps its bounds, `clamp` pins values outside the band to
/// the nearer bound, and a swapped band inverts the normalized result.
fn offset(low: f64, high: f64, value: f64, clamp: bool) -> f64 {
    if low == high {
        return 0.0;
    }
    let (low, high, swapped) = if high < low {
        (high, low, true)
    } else {
        (low, high, false)
    };
    if clamp && value < low {
        return 0.0;
    }
    if clamp && value > high {
        return 1.0;
    }
    let t = (value - low) / (high - low);
    if swapped {
        1.0 - t
    } else {
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> SpeedCurvingSettings {
        // Manual band keeps the adaptive maximum out of these cases.
        SpeedCurvingSettings {
            auto_max_speed: false,
            ..SpeedCurvingSettings::default()
        }
    }

    fn input(speed: f64, yaw: f64) -> SpeedCurvingInput {
        SpeedCurvingInput {
            speed_kmh: Some(speed),
            yaw_rate: Some(yaw),
        }
    }

    fn update(
        detector: &mut SpeedCurving,
        ms: u64,
        input: SpeedCurvingInput,
    ) -> SpeedCurvingOutput {
        detector.update(
            Duration::from_millis(ms),
            input,
            true,
            settings(),
            LevelShape::default(),
        )
    }

    #[test]
    fn offset_normalizes_and_clamps() {
        assert_eq!(offset(5.0, 120.0, 5.0, true), 0.0);
        assert!((offset(5.0, 120.0, 62.5, true) - 0.5).abs() < 1e-12);
        assert_eq!(offset(5.0, 120.0, 120.0, true), 1.0);
        assert_eq!(offset(5.0, 120.0, 0.0, true), 0.0);
        assert_eq!(offset(5.0, 120.0, 200.0, true), 1.0);
    }

    #[test]
    fn offset_inverted_band_swaps_and_inverts() {
        assert!((offset(120.0, 5.0, 62.5, true) - 0.5).abs() < 1e-12);
        // Values beyond the (swapped) bounds clamp before the inversion.
        assert_eq!(offset(120.0, 5.0, 120.0, true), 0.0);
        assert_eq!(offset(120.0, 5.0, 5.0, true), 1.0);
    }

    #[test]
    fn offset_degenerate_band_is_zero_and_optional_clamp_extrapolates() {
        assert_eq!(offset(50.0, 50.0, 99.0, true), 0.0);
        assert!(offset(5.0, 120.0, 0.0, false) < 0.0);
        assert!(offset(5.0, 120.0, 200.0, false) > 1.0);
    }

    #[test]
    fn band_saturates_outside_the_manual_band() {
        let mut detector = SpeedCurving::default();
        // Default low=5, high=120, curvature=50, yaw=0 keeps bias at 0.
        let below = update(&mut detector, 0, input(2.0, 0.0));
        assert_eq!(below.aggregate.levels.raw, Some(0.0));
        let above = update(&mut detector, 10, input(200.0, 0.0));
        assert_eq!(above.aggregate.levels.raw, Some(1.0));
    }

    #[test]
    fn adaptive_max_ratchets_by_at_most_two_per_frame() {
        let mut detector = SpeedCurving::default();
        let auto = SpeedCurvingSettings {
            auto_max_speed: true,
            max_speed_percent: 100.0,
            ..SpeedCurvingSettings::default()
        };
        detector.update(
            Duration::from_millis(0),
            input(100.0, 0.0),
            true,
            auto,
            LevelShape::default(),
        );
        assert_eq!(detector.max_speed, 2.0);
        detector.update(
            Duration::from_millis(10),
            input(100.0, 0.0),
            true,
            auto,
            LevelShape::default(),
        );
        assert_eq!(detector.max_speed, 4.0);
        // Stale input resets the adaptive state like the reference ResetData.
        detector.update(
            Duration::from_millis(5),
            input(100.0, 0.0),
            true,
            auto,
            LevelShape::default(),
        );
        assert_eq!(detector.max_speed, 0.0);
    }

    #[test]
    fn only_in_turns_gates_by_yaw_direction() {
        // Curvature 50 gives span 51: yaw -51 -> bias -1, yaw +51 -> bias +1.
        let turns = SpeedCurvingSettings {
            only_in_turns: true,
            ..settings()
        };
        let mut detector = SpeedCurving::default();
        // Negative yaw doubles the band; positive yaw silences the effect.
        let active = detector.update(
            Duration::from_millis(0),
            input(60.0, -51.0),
            true,
            turns,
            LevelShape::default(),
        );
        let band = 55.0 / 115.0;
        assert!((active.aggregate.levels.raw.unwrap() - band * 2.0).abs() < 1e-12);
        let quiet = detector.update(
            Duration::from_millis(10),
            input(60.0, 51.0),
            true,
            turns,
            LevelShape::default(),
        );
        assert_eq!(quiet.aggregate.levels.raw, Some(0.0));
        // Zero yaw has bias 0 and is likewise silent under OnlyInTurns.
        let neutral = detector.update(
            Duration::from_millis(20),
            input(60.0, 0.0),
            true,
            turns,
            LevelShape::default(),
        );
        assert_eq!(neutral.aggregate.levels.raw, Some(0.0));
    }

    #[test]
    fn curvature_bias_cancels_and_doubles_the_band() {
        // Non-turn: bias +1 cancels the band, bias -1 doubles it.
        let mut detector = SpeedCurving::default();
        let quiet = update(&mut detector, 0, input(60.0, 51.0));
        assert_eq!(quiet.aggregate.levels.raw, Some(0.0));
        let strong = update(&mut detector, 10, input(120.0, -51.0));
        // Band 1 doubled by bias -1 reaches 2.0; the level path clamps it.
        assert_eq!(strong.aggregate.levels.raw, Some(1.0));
    }

    #[test]
    fn zero_yaw_keeps_the_plain_band() {
        let mut detector = SpeedCurving::default();
        let output = update(&mut detector, 0, input(62.5, 0.0));
        // band = (62.5 - 5) / (120 - 5) with bias 0.
        assert!((output.aggregate.levels.raw.unwrap() - 57.5 / 115.0).abs() < 1e-12);
    }

    #[test]
    fn right_variant_mirrors_the_yaw_response() {
        let mut detector = SpeedCurving::default();
        let output = update(&mut detector, 0, input(120.0, 51.0));
        // aggregate keeps +yaw (bias +1 -> zero); right negates it (bias -1).
        assert_eq!(output.aggregate.levels.raw, Some(0.0));
        assert_eq!(output.right.levels.raw, Some(1.0));
    }

    #[test]
    fn missing_stale_or_invalid_input_is_unavailable() {
        let mut detector = SpeedCurving::default();
        assert!(update(&mut detector, 0, input(60.0, 10.0))
            .aggregate
            .levels
            .raw
            .is_some());
        // Missing yaw clears and reports unavailable levels.
        let missing = detector.update(
            Duration::from_millis(10),
            SpeedCurvingInput {
                speed_kmh: Some(60.0),
                yaw_rate: None,
            },
            true,
            settings(),
            LevelShape::default(),
        );
        assert_eq!(missing, SpeedCurvingOutput::default());
        // A backwards timestamp clears as well.
        detector.update(
            Duration::from_millis(20),
            input(60.0, 0.0),
            true,
            settings(),
            LevelShape::default(),
        );
        let backwards = detector.update(
            Duration::from_millis(15),
            input(60.0, 0.0),
            true,
            settings(),
            LevelShape::default(),
        );
        assert_eq!(backwards, SpeedCurvingOutput::default());
    }

    #[test]
    fn advance_holds_the_last_output_between_frames() {
        let mut detector = SpeedCurving::default();
        let first = update(&mut detector, 0, input(60.0, 0.0));
        let held = detector.advance(Duration::from_millis(5), true);
        assert_eq!(held, first);
        let stale = detector.advance(Duration::from_millis(4), false);
        assert_eq!(stale, SpeedCurvingOutput::default());
    }

    #[test]
    fn invalid_settings_report_unavailable() {
        let mut detector = SpeedCurving::default();
        update(&mut detector, 0, input(60.0, 0.0));
        let invalid = detector.update(
            Duration::from_millis(10),
            input(60.0, 0.0),
            true,
            SpeedCurvingSettings {
                frequency_hz: 0.0,
                ..settings()
            },
            LevelShape::default(),
        );
        assert_eq!(invalid, SpeedCurvingOutput::default());
    }
}
