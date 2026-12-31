//! Provisional localized wheel-rumble effect from per-wheel rumble signals.
//!
//! Reference behavior: each wheel contributes a rumble-strip level when it
//! is on a kerb (or whenever its rumble signal is positive without kerb
//! data) and a grass level when its rumble signal is positive off-kerb;
//! grass ramps down over time. Each corner's output is the stronger of its
//! own wheel and the other wheels attenuated by the localization setting.
//!
//! Deviations: the reference's randomized grass pulse transients belong to
//! ShakeIt's pulse playback mechanism and are not reproduced; this detector
//! uses the deterministic level path only, so replays stay reproducible.
//! The reference's speed-dependent pulse frequencies are likewise not
//! reproduced; the carrier is the container's default tone frequency.
//! Mapper units and the capability gates require independent verification.

use std::time::Duration;

use simapi_sys::WHEEL_COUNT;

use crate::shaker_common::{MAX_FREQUENCY_HZ, PERCENT_SCALE};
use crate::shaker_directional::{value, DirectionalValue};
use crate::shaker_effects::LevelShape;

pub const DEFAULT_MAX_EFFECT_SPEED: f64 = 80.0;
pub const DEFAULT_RAMP_DOWN_DELAY_MS: f64 = 1000.0;
pub const DEFAULT_RAMP_DOWN_TO: f64 = 25.0;
pub const DEFAULT_LOCALIZATION: f64 = 50.0;
pub const DEFAULT_FREQUENCY_HZ: f64 = 44.0;
/// Reference ramp span adds a fixed 500 ms window to the configured delay.
const RAMP_WINDOW_MS: f64 = 500.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelRumbleOutput {
    pub aggregate: DirectionalValue,
    pub corners: [DirectionalValue; WHEEL_COUNT],
}

#[derive(Clone, Copy, Debug)]
pub struct WheelRumbleSettings {
    pub max_effect_speed: f64,
    pub ramp_down_delay: f64,
    pub ramp_down_to: f64,
    pub use_vibration_ramp_down: bool,
    pub localization: f64,
    pub frequency_hz: f64,
}

impl Default for WheelRumbleSettings {
    fn default() -> Self {
        Self {
            max_effect_speed: DEFAULT_MAX_EFFECT_SPEED,
            ramp_down_delay: DEFAULT_RAMP_DOWN_DELAY_MS,
            ramp_down_to: DEFAULT_RAMP_DOWN_TO,
            use_vibration_ramp_down: true,
            localization: DEFAULT_LOCALIZATION,
            frequency_hz: DEFAULT_FREQUENCY_HZ,
        }
    }
}

impl WheelRumbleSettings {
    pub fn valid(self) -> bool {
        self.max_effect_speed.is_finite()
            && self.max_effect_speed > 0.0
            && self.ramp_down_delay.is_finite()
            && self.ramp_down_delay >= 0.0
            && self.ramp_down_to.is_finite()
            && (0.0..=100.0).contains(&self.ramp_down_to)
            && self.localization.is_finite()
            && (0.0..=100.0).contains(&self.localization)
            && self.frequency_hz.is_finite()
            && self.frequency_hz > 0.0
            && self.frequency_hz <= MAX_FREQUENCY_HZ
    }
}

/// Telemetry inputs for one wheel-rumble frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct WheelRumbleInput {
    pub speed_kmh: Option<f64>,
    pub wheel_rumble: Option<[f64; WHEEL_COUNT]>,
    pub wheels_on_kerbs: Option<[bool; WHEEL_COUNT]>,
}

/// The last consumed sample, re-evaluated while the ramp-down continues
/// between frames.
#[derive(Clone, Copy, Debug)]
struct Sample {
    speed_kmh: f64,
    rumble: [f64; WHEEL_COUNT],
    kerbs: Option<[bool; WHEEL_COUNT]>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WheelRumble {
    on_grass_since: [Option<Duration>; WHEEL_COUNT],
    sample: Option<Sample>,
    last_time: Option<Duration>,
}

impl WheelRumble {
    /// Consume one fresh sample. Missing, invalid, stale or backwards input
    /// clears the detector and reports unavailable levels.
    pub fn update(
        &mut self,
        now: Duration,
        input: WheelRumbleInput,
        fresh: bool,
        settings: WheelRumbleSettings,
        shape: LevelShape,
    ) -> WheelRumbleOutput {
        let (Some(speed_kmh), Some(rumble)) = (input.speed_kmh, input.wheel_rumble) else {
            return self.clear();
        };
        if !fresh
            || !settings.valid()
            || !shape.valid()
            || !speed_kmh.is_finite()
            || rumble.iter().any(|value| !value.is_finite())
            || self.last_time.is_some_and(|last| now < last)
        {
            return self.clear();
        }
        let sample = Sample {
            speed_kmh,
            rumble,
            kerbs: input.wheels_on_kerbs,
        };
        // Arm or clear each wheel's grass timer from this frame's branches.
        for (index, timer) in self.on_grass_since.iter_mut().enumerate() {
            if is_grass(index, &sample) {
                if timer.is_none() {
                    *timer = Some(now);
                }
            } else {
                *timer = None;
            }
        }
        self.sample = Some(sample);
        self.last_time = Some(now);
        self.output(now, settings, shape)
    }

    /// Re-evaluate the ramp-down at `now` without a new telemetry sample.
    pub fn advance(
        &mut self,
        now: Duration,
        fresh: bool,
        settings: WheelRumbleSettings,
        shape: LevelShape,
    ) -> WheelRumbleOutput {
        if !fresh || self.last_time.is_some_and(|last| now < last) {
            return self.clear();
        }
        if self.sample.is_none() {
            return WheelRumbleOutput::default();
        }
        self.last_time = Some(now);
        self.output(now, settings, shape)
    }

    fn output(
        &self,
        now: Duration,
        settings: WheelRumbleSettings,
        shape: LevelShape,
    ) -> WheelRumbleOutput {
        let Some(sample) = self.sample else {
            return WheelRumbleOutput::default();
        };
        let values = self.wheel_values(&sample, now, settings);
        // Each corner keeps its own wheel at full weight and the others
        // attenuated by the localization setting.
        let other_weight = 1.0 - settings.localization / PERCENT_SCALE;
        let corners = std::array::from_fn(|index| {
            let others = values
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != index)
                .map(|(_, value)| *value)
                .fold(0.0, f64::max);
            value(
                values[index].max(others * other_weight),
                shape,
                settings.frequency_hz,
            )
        });
        WheelRumbleOutput {
            aggregate: value(
                values.iter().copied().fold(0.0, f64::max),
                shape,
                settings.frequency_hz,
            ),
            corners,
        }
    }

    /// Per-wheel deterministic levels before localization cross-mixing.
    fn wheel_values(
        &self,
        sample: &Sample,
        now: Duration,
        settings: WheelRumbleSettings,
    ) -> [f64; WHEEL_COUNT] {
        let speed_factor = (sample.speed_kmh.abs() / settings.max_effect_speed).clamp(0.0, 1.0);
        std::array::from_fn(|index| {
            let rumble = sample.rumble[index];
            let on_kerb = sample.kerbs.map_or(rumble > 0.0, |kerbs| kerbs[index]);
            let strip = if on_kerb { rumble.max(0.0) } else { 0.0 };
            let grass = if is_grass(index, sample) {
                rumble * self.ramp_factor(index, now, settings)
            } else {
                0.0
            };
            grass.max(strip) * speed_factor
        })
    }

    fn ramp_factor(&self, index: usize, now: Duration, settings: WheelRumbleSettings) -> f64 {
        if !settings.use_vibration_ramp_down {
            return 1.0;
        }
        let Some(since) = self.on_grass_since[index] else {
            return 0.0;
        };
        let elapsed_ms = now.saturating_sub(since).as_millis() as f64;
        let span = settings.ramp_down_delay + RAMP_WINDOW_MS;
        let offset = ((RAMP_WINDOW_MS + elapsed_ms) / span).clamp(0.0, 1.0);
        (1.0 - offset) * (1.0 - settings.ramp_down_to / PERCENT_SCALE)
            + settings.ramp_down_to / PERCENT_SCALE
    }

    fn clear(&mut self) -> WheelRumbleOutput {
        *self = Self::default();
        WheelRumbleOutput::default()
    }
}

/// The grass branch: positive rumble off-kerb, only when kerb data exists.
fn is_grass(index: usize, sample: &Sample) -> bool {
    match sample.kerbs {
        Some(kerbs) => !kerbs[index] && sample.rumble[index] > 0.0,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> WheelRumbleSettings {
        WheelRumbleSettings::default()
    }

    fn input(
        speed_kmh: Option<f64>,
        wheel_rumble: Option<[f64; WHEEL_COUNT]>,
        wheels_on_kerbs: Option<[bool; WHEEL_COUNT]>,
    ) -> WheelRumbleInput {
        WheelRumbleInput {
            speed_kmh,
            wheel_rumble,
            wheels_on_kerbs,
        }
    }

    #[test]
    fn own_wheel_dominates_and_localization_attenuates_others() {
        let mut rumble = WheelRumble::default();
        let shape = LevelShape::default();
        // Localization 50: another wheel contributes half.
        let mut signals = [0.0; WHEEL_COUNT];
        signals[1] = 0.8;
        let output = rumble.update(
            Duration::ZERO,
            input(Some(80.0), Some(signals), None),
            true,
            settings(),
            shape,
        );
        // Without kerb data the rumble signal is the strip: FL quiet, FR 0.8.
        assert_eq!(output.corners[0].levels.raw, Some(0.4));
        assert_eq!(output.corners[1].levels.raw, Some(0.8));
        // Localization 100 isolates the corner.
        let isolated = WheelRumbleSettings {
            localization: 100.0,
            ..settings()
        };
        let output = rumble.update(
            Duration::from_millis(10),
            input(Some(80.0), Some(signals), None),
            true,
            isolated,
            shape,
        );
        assert_eq!(output.corners[0].levels.raw, Some(0.0));
        assert_eq!(output.corners[1].levels.raw, Some(0.8));
    }

    #[test]
    fn speed_scales_and_missing_inputs_clear() {
        let mut rumble = WheelRumble::default();
        let shape = LevelShape::default();
        let signals = [0.8; WHEEL_COUNT];
        let half = rumble.update(
            Duration::ZERO,
            input(Some(40.0), Some(signals), None),
            true,
            settings(),
            shape,
        );
        // 40 of 80 km/h is half scale; all wheels equal.
        assert_eq!(half.corners[0].levels.raw, Some(0.4));
        assert_eq!(half.aggregate.levels.raw, Some(0.4));
        let cleared = rumble.update(
            Duration::from_millis(10),
            input(None, Some(signals), None),
            true,
            settings(),
            shape,
        );
        assert_eq!(cleared.aggregate.levels.raw, None);
        assert_eq!(cleared.corners[0].levels.raw, None);
    }

    #[test]
    fn kerb_branch_and_grass_ramp_down() {
        let shape = LevelShape::default();
        let mut signals = [0.0; WHEEL_COUNT];
        signals[0] = 1.0;
        // On a kerb: full strip level, no ramp.
        let mut rumble = WheelRumble::default();
        let kerb = rumble.update(
            Duration::ZERO,
            input(Some(80.0), Some(signals), Some([true, false, false, false])),
            true,
            settings(),
            shape,
        );
        assert_eq!(kerb.corners[0].levels.raw, Some(1.0));
        // Off-kerb with kerb data: grass branch, ramps down over time.
        let mut rumble = WheelRumble::default();
        let grass = rumble.update(
            Duration::ZERO,
            input(
                Some(80.0),
                Some(signals),
                Some([false, false, false, false]),
            ),
            true,
            settings(),
            shape,
        );
        // First grass frame: factor (1 - 500/1500) * 0.75 + 0.25 = 0.75.
        assert!((grass.corners[0].levels.raw.unwrap() - 0.75).abs() < 0.001);
        let later = rumble.advance(Duration::from_millis(1500), true, settings(), shape);
        // After the full span the factor bottoms out at RampDownTo (25%).
        assert!((later.corners[0].levels.raw.unwrap() - 0.25).abs() < 0.001);
    }

    #[test]
    fn ramp_down_disabled_is_constant() {
        let mut rumble = WheelRumble::default();
        let shape = LevelShape::default();
        let mut signals = [0.0; WHEEL_COUNT];
        signals[0] = 1.0;
        let settings = WheelRumbleSettings {
            use_vibration_ramp_down: false,
            ..settings()
        };
        let grass = rumble.update(
            Duration::ZERO,
            input(
                Some(80.0),
                Some(signals),
                Some([false, false, false, false]),
            ),
            true,
            settings,
            shape,
        );
        assert_eq!(grass.corners[0].levels.raw, Some(1.0));
        let later = rumble.advance(Duration::from_millis(5000), true, settings, shape);
        assert_eq!(later.corners[0].levels.raw, Some(1.0));
    }

    #[test]
    fn invalid_settings_and_nonfinite_rumble_are_unavailable() {
        let mut rumble = WheelRumble::default();
        let shape = LevelShape::default();
        let signals = [f64::NAN; WHEEL_COUNT];
        let output = rumble.update(
            Duration::ZERO,
            input(Some(80.0), Some(signals), None),
            true,
            settings(),
            shape,
        );
        assert_eq!(output.aggregate.levels.raw, None);
        assert!(!WheelRumbleSettings {
            max_effect_speed: 0.0,
            ..settings()
        }
        .valid());
        assert!(!WheelRumbleSettings {
            localization: 101.0,
            ..settings()
        }
        .valid());
        assert!(!WheelRumbleSettings {
            ramp_down_to: -1.0,
            ..settings()
        }
        .valid());
    }
}
