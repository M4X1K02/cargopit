//! Deterministic building blocks for telemetry-driven shaker effects.

use std::time::Duration;

use cargopit_devices::haptic::{HapticEffect, HapticSettings, TyreId, VibrationEffect};
use cargopit_devices::telemetry::Telemetry;
use simapi_sys::WHEEL_COUNT;

const ABS_FULL_SPEED_KMH: f64 = 10.0;
const ABS_MINIMUM_LEVEL: f64 = 0.5;
pub const ABS_DEFAULT_HOLD: Duration = Duration::from_millis(80);
pub const ABS_CARRIER_HZ: f64 = 44.0;
const ENGINE_MIN_HZ: f64 = 34.0;
const ENGINE_MAX_HZ: f64 = 50.0;
const ROAD_MIN_SPEED_KMH: f64 = 5.0;
const ROAD_MAX_SPEED_KMH: f64 = 120.0;
const ROAD_MIN_HZ: f64 = 44.0;
const ROAD_MAX_HZ: f64 = 50.0;
const INFERRED_ABS_REFERENCE: f64 = 0.25;
const SUSPENSION_REFERENCE: f64 = 8.0;
const WHEEL_SLIP_FREQUENCY_HZ: f64 = 44.0;
const SUSPENSION_FREQUENCY_HZ: f64 = 50.0;
const SUSPENSION_HOLD: Duration = Duration::from_millis(100);
const REFERENCE_STEP_SECONDS: f64 = 0.016;
const LEGACY_ABS_PERIOD_MS: u128 = 125;
const LEGACY_ABS_ON_MS: u128 = 50;
const GEAR_NEUTRAL: u32 = 1;
const GEAR_FREQUENCY_HZ: f64 = 44.0;
const GEAR_HOLD: Duration = Duration::from_millis(80);
const GEAR_DEBOUNCE: Duration = Duration::from_millis(100);
const DEFAULT_GAMMA: f64 = 1.0;
const MAX_CURVE_POINTS: usize = 16;
const MIN_CURVE_POINTS: usize = 2;
const SUSPENSION_WHEELS: [TyreId; WHEEL_COUNT] = [
    TyreId::FrontLeft,
    TyreId::FrontRight,
    TyreId::RearLeft,
    TyreId::RearRight,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PitchSource {
    #[default]
    PreShape,
    PostShape,
}

/// A bounded, piecewise cubic Hermite curve with zero slope at control points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplineCurve {
    points: [[f64; 2]; MAX_CURVE_POINTS],
    len: usize,
}

impl SplineCurve {
    pub fn new(points: &[[f64; 2]]) -> Option<Self> {
        if !(MIN_CURVE_POINTS..=MAX_CURVE_POINTS).contains(&points.len())
            || points[0] != [0.0, 0.0]
            || points.last()?[0] != 1.0
            || points.iter().any(|point| {
                point
                    .iter()
                    .any(|value| !value.is_finite() || !(0.0..=1.0).contains(value))
            })
            || points.windows(2).any(|pair| pair[0][0] >= pair[1][0])
        {
            return None;
        }
        let mut stored = [[0.0; 2]; MAX_CURVE_POINTS];
        stored[..points.len()].copy_from_slice(points);
        Some(Self {
            points: stored,
            len: points.len(),
        })
    }

    pub fn evaluate(self, input: f64) -> f64 {
        if !input.is_finite() || input <= 0.0 {
            return 0.0;
        }
        let points = &self.points[..self.len];
        if input >= 1.0 {
            return points[self.len - 1][1];
        }
        let index = points.partition_point(|point| point[0] < input);
        let [x0, y0] = points[index - 1];
        let [x1, y1] = points[index];
        let t = (input - x0) / (x1 - x0);
        let smooth = t * t * (3.0 - 2.0 * t);
        y0 + (y1 - y0) * smooth
    }
}

/// Normalized threshold, response exponent and minimum active force.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelShape {
    pub threshold: f64,
    pub gamma: f64,
    pub minimum_force: f64,
    pub curve: Option<SplineCurve>,
    pub pitch_source: PitchSource,
}

impl Default for LevelShape {
    fn default() -> Self {
        Self {
            threshold: 0.0,
            gamma: DEFAULT_GAMMA,
            minimum_force: 0.0,
            curve: None,
            pitch_source: PitchSource::PreShape,
        }
    }
}

impl LevelShape {
    pub fn valid(self) -> bool {
        self.threshold.is_finite()
            && (0.0..1.0).contains(&self.threshold)
            && self.gamma.is_finite()
            && self.gamma > 0.0
            && self.minimum_force.is_finite()
            && (0.0..=1.0).contains(&self.minimum_force)
    }

    /// Threshold is remapped to zero before gamma and the active-force floor.
    pub fn apply(self, level: f64) -> f64 {
        if !self.valid() || !level.is_finite() || level <= self.threshold {
            return 0.0;
        }
        let normalized = ((level - self.threshold) / (1.0 - self.threshold)).clamp(0.0, 1.0);
        let curved = normalized.powf(self.gamma);
        let curved = self.curve.map_or(curved, |curve| curve.evaluate(curved));
        self.minimum_force + (1.0 - self.minimum_force) * curved
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReferenceShapes {
    pub abs: LevelShape,
    pub suspension: LevelShape,
    pub road: LevelShape,
    pub engine: LevelShape,
    pub gear: LevelShape,
    pub wheel_spin: LevelShape,
    pub wheel_lock: LevelShape,
    pub wheel_spin_lock: LevelShape,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GearMode {
    #[default]
    Always,
    Engage,
    Disengage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GearSettings {
    pub mode: GearMode,
    pub debounce: Duration,
}

impl Default for GearSettings {
    fn default() -> Self {
        Self {
            mode: GearMode::Always,
            debounce: GEAR_DEBOUNCE,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AbsSource {
    #[default]
    Auto,
    GameFlag,
    Inferred,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AbsEnvelope {
    #[default]
    Hold,
    LegacyGate,
}

/// Input capabilities must come from the caller's verified mapper registry.
#[derive(Clone, Copy, Debug, Default)]
pub struct Capabilities {
    pub speed: bool,
    pub engine_rpm: bool,
    pub gear: bool,
    pub abs_flag: bool,
    pub verified_abs_flag: bool,
    pub wheel_slip: bool,
    pub suspension_velocity: bool,
    pub wheel_spin: bool,
    pub wheel_lock: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerSource {
    GameFlag,
    Inferred,
    Unavailable,
}

/// Normalized input, shaped value and post-envelope command at this instant.
/// None means the input is unavailable; Some(0) means it is supported and quiet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectLevels {
    pub raw: Option<f64>,
    pub shaped: Option<f64>,
    pub envelope: Option<f64>,
}

impl EffectLevels {
    fn new(raw: f64, shape: LevelShape, envelope: f64) -> Self {
        Self {
            raw: Some(raw),
            shaped: Some(shape.apply(raw)),
            envelope: Some(envelope),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReferenceLevels {
    pub abs: EffectLevels,
    pub suspension: EffectLevels,
    pub suspension_corners: [EffectLevels; WHEEL_COUNT],
    pub road: EffectLevels,
    pub engine: EffectLevels,
    pub gear: EffectLevels,
    pub wheel_spin: EffectLevels,
    pub wheel_spin_corners: [EffectLevels; WHEEL_COUNT],
    pub wheel_lock: EffectLevels,
    pub wheel_lock_corners: [EffectLevels; WHEEL_COUNT],
    pub wheel_spin_lock: EffectLevels,
    pub wheel_spin_lock_corners: [EffectLevels; WHEEL_COUNT],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReferenceCommands {
    pub abs: ToneCommand,
    pub abs_source: TriggerSource,
    pub suspension: ToneCommand,
    pub suspension_corners: [ToneCommand; WHEEL_COUNT],
    pub road: ToneCommand,
    pub engine: ToneCommand,
    pub gear: ToneCommand,
    pub wheel_spin: ToneCommand,
    pub wheel_spin_corners: [ToneCommand; WHEEL_COUNT],
    pub wheel_lock: ToneCommand,
    pub wheel_lock_corners: [ToneCommand; WHEEL_COUNT],
    pub wheel_spin_lock: ToneCommand,
    pub wheel_spin_lock_corners: [ToneCommand; WHEEL_COUNT],
    pub levels: ReferenceLevels,
}

/// The experimental reference engine is independent of the legacy playback path.
pub struct ReferenceEngine {
    abs_source: AbsSource,
    abs_envelope: AbsEnvelope,
    gear_settings: GearSettings,
    shapes: ReferenceShapes,
    flag_abs: FlagAbs,
    inferred_hold: PeakHold,
    inferred: HapticEffect,
    suspension: SuspensionChannel,
    suspension_corners: [SuspensionChannel; WHEEL_COUNT],
    gear_hold: PeakHold,
    last_gear: Option<u32>,
    last_gear_hit: Option<Duration>,
    last_time: Option<Duration>,
    last_output_time: Option<Duration>,
    flag_state: AbsFlag,
    flag_speed_kmh: f64,
    cached: ReferenceCommands,
}

fn detector(effect: VibrationEffect) -> HapticEffect {
    detector_for(effect, TyreId::AllFour)
}

fn detector_for(effect: VibrationEffect, tyre: TyreId) -> HapticEffect {
    HapticEffect::new(&HapticSettings {
        effect,
        tyre,
        ..HapticSettings::default()
    })
}

impl ReferenceEngine {
    pub fn new(abs_source: AbsSource) -> Self {
        Self::with_envelope(abs_source, AbsEnvelope::Hold)
    }

    pub fn with_envelope(abs_source: AbsSource, abs_envelope: AbsEnvelope) -> Self {
        Self::with_shapes(abs_source, abs_envelope, ReferenceShapes::default())
    }

    pub fn with_shapes(
        abs_source: AbsSource,
        abs_envelope: AbsEnvelope,
        shapes: ReferenceShapes,
    ) -> Self {
        Self::with_settings(abs_source, abs_envelope, GearSettings::default(), shapes)
    }

    pub fn with_settings(
        abs_source: AbsSource,
        abs_envelope: AbsEnvelope,
        gear_settings: GearSettings,
        shapes: ReferenceShapes,
    ) -> Self {
        Self {
            abs_source,
            abs_envelope,
            gear_settings,
            shapes,
            flag_abs: FlagAbs::default(),
            inferred_hold: PeakHold::default(),
            inferred: detector(VibrationEffect::AbsBrakes),
            suspension: SuspensionChannel::new(TyreId::AllFour),
            suspension_corners: SUSPENSION_WHEELS.map(SuspensionChannel::new),
            gear_hold: PeakHold::default(),
            last_gear: None,
            last_gear_hit: None,
            last_time: None,
            last_output_time: None,
            flag_state: AbsFlag::Unavailable,
            flag_speed_kmh: 0.0,
            cached: ReferenceCommands::silent(),
        }
    }

    /// `fresh` is false for invalid or stale telemetry and clears all envelopes.
    pub fn update(
        &mut self,
        now: Duration,
        frame: &Telemetry,
        caps: Capabilities,
        fresh: bool,
    ) -> ReferenceCommands {
        if !fresh || self.last_output_time.is_some_and(|last| now < last) {
            *self = Self::with_settings(
                self.abs_source,
                self.abs_envelope,
                self.gear_settings,
                self.shapes,
            );
            return ReferenceCommands::silent();
        }
        let dt = self
            .last_time
            .map_or(REFERENCE_STEP_SECONDS, |last| (now - last).as_secs_f64());
        self.last_time = Some(now);
        self.last_output_time = Some(now);
        let (abs, abs_source, abs_levels) = self.abs(now, frame, caps, dt);
        let shape = self.shapes.suspension;
        let (suspension, suspension_levels) = self.suspension.update(now, frame, caps, dt, shape);
        let corners: [(ToneCommand, EffectLevels); WHEEL_COUNT] = std::array::from_fn(|index| {
            self.suspension_corners[index].update(now, frame, caps, dt, shape)
        });
        let (gear, gear_levels) = self.gear(now, frame, caps);
        let spin = wheel_slip_effect(
            frame,
            caps.speed && caps.wheel_spin,
            VibrationEffect::TyreSlip,
            self.shapes.wheel_spin,
            dt,
        );
        let lock = wheel_slip_effect(
            frame,
            caps.speed && caps.wheel_lock,
            VibrationEffect::TyreLock,
            self.shapes.wheel_lock,
            dt,
        );
        let spin_lock = combine_wheel_slip(spin, lock, self.shapes.wheel_spin_lock);
        let raw_road = road_texture(f64::from(frame.velocity()));
        let raw_engine = engine_tone(f64::from(frame.rpms()), f64::from(frame.maxrpm()));
        let road = if caps.speed {
            shape_tone(raw_road, self.shapes.road, ROAD_MAX_HZ, ROAD_MIN_HZ)
        } else {
            ToneCommand::default()
        };
        let engine_available = caps.engine_rpm && frame.maxrpm() > 0;
        let engine = if engine_available {
            shape_tone(raw_engine, self.shapes.engine, ENGINE_MIN_HZ, ENGINE_MAX_HZ)
        } else {
            ToneCommand::default()
        };
        self.cached = ReferenceCommands {
            abs,
            abs_source,
            suspension,
            suspension_corners: corners.map(|(tone, _)| tone),
            road,
            engine,
            gear,
            wheel_spin: spin.0 .0,
            wheel_spin_corners: spin.1.map(|(tone, _)| tone),
            wheel_lock: lock.0 .0,
            wheel_lock_corners: lock.1.map(|(tone, _)| tone),
            wheel_spin_lock: spin_lock.0 .0,
            wheel_spin_lock_corners: spin_lock.1.map(|(tone, _)| tone),
            levels: ReferenceLevels {
                abs: abs_levels,
                suspension: suspension_levels,
                suspension_corners: corners.map(|(_, levels)| levels),
                gear: gear_levels,
                wheel_spin: spin.0 .1,
                wheel_spin_corners: spin.1.map(|(_, levels)| levels),
                wheel_lock: lock.0 .1,
                wheel_lock_corners: lock.1.map(|(_, levels)| levels),
                wheel_spin_lock: spin_lock.0 .1,
                wheel_spin_lock_corners: spin_lock.1.map(|(_, levels)| levels),
                road: if caps.speed {
                    EffectLevels::new(raw_road.level, self.shapes.road, road.level)
                } else {
                    EffectLevels::default()
                },
                engine: if engine_available {
                    EffectLevels::new(raw_engine.level, self.shapes.engine, engine.level)
                } else {
                    EffectLevels::default()
                },
            },
        };
        self.output(now)
    }

    /// Advance envelopes between telemetry frames without reprocessing a held sample.
    pub fn advance(&mut self, now: Duration, fresh: bool) -> ReferenceCommands {
        if !fresh || self.last_output_time.is_none_or(|last| now < last) {
            *self = Self::with_settings(
                self.abs_source,
                self.abs_envelope,
                self.gear_settings,
                self.shapes,
            );
            return ReferenceCommands::silent();
        }
        self.last_output_time = Some(now);
        self.cached.abs = match self.cached.abs_source {
            TriggerSource::GameFlag => self.flag_abs.update_shaped(
                now,
                self.flag_state,
                self.flag_speed_kmh,
                self.shapes.abs,
            ),
            TriggerSource::Inferred => command(
                ABS_CARRIER_HZ,
                self.inferred_hold.update(now, 0.0, ABS_DEFAULT_HOLD),
            ),
            TriggerSource::Unavailable => ToneCommand::default(),
        };
        self.cached.suspension = self.suspension.advance(now);
        for (index, channel) in self.suspension_corners.iter_mut().enumerate() {
            self.cached.suspension_corners[index] = channel.advance(now);
        }
        self.cached.gear = command(
            GEAR_FREQUENCY_HZ,
            self.gear_hold.update(now, 0.0, GEAR_HOLD),
        );
        self.output(now)
    }

    fn output(&self, now: Duration) -> ReferenceCommands {
        let mut commands = self.cached;
        if self.abs_envelope == AbsEnvelope::LegacyGate
            && now.as_millis() % LEGACY_ABS_PERIOD_MS >= LEGACY_ABS_ON_MS
        {
            commands.abs = ToneCommand::default();
        }
        if commands.levels.abs.raw.is_some() {
            commands.levels.abs.envelope = Some(commands.abs.level);
        }
        if commands.levels.suspension.raw.is_some() {
            commands.levels.suspension.envelope = Some(commands.suspension.level);
        }
        for (levels, command) in commands
            .levels
            .suspension_corners
            .iter_mut()
            .zip(commands.suspension_corners)
        {
            if levels.raw.is_some() {
                levels.envelope = Some(command.level);
            }
        }
        if commands.levels.gear.raw.is_some() {
            commands.levels.gear.envelope = Some(commands.gear.level);
        }
        commands
    }

    fn gear(
        &mut self,
        now: Duration,
        frame: &Telemetry,
        caps: Capabilities,
    ) -> (ToneCommand, EffectLevels) {
        if !caps.gear {
            self.gear_hold.reset();
            self.last_gear = None;
            self.last_gear_hit = None;
            return (ToneCommand::default(), EffectLevels::default());
        }
        let current = frame.gear();
        let previous = self.last_gear.replace(current);
        let hit = previous.is_some_and(|previous| self.gear_transition(previous, current, now));
        if hit {
            self.last_gear_hit = Some(now);
        }
        let raw = f64::from(u8::from(hit));
        let held = self
            .gear_hold
            .update(now, self.shapes.gear.apply(raw), GEAR_HOLD);
        (
            command(GEAR_FREQUENCY_HZ, held),
            EffectLevels::new(raw, self.shapes.gear, held),
        )
    }

    fn gear_transition(&self, previous: u32, current: u32, now: Duration) -> bool {
        if previous == current {
            return false;
        }
        match self.gear_settings.mode {
            GearMode::Engage => current != GEAR_NEUTRAL,
            GearMode::Disengage => previous != GEAR_NEUTRAL,
            GearMode::Always => {
                previous != GEAR_NEUTRAL
                    || self
                        .last_gear_hit
                        .is_none_or(|last| now.saturating_sub(last) > self.gear_settings.debounce)
            }
        }
    }

    fn abs(
        &mut self,
        now: Duration,
        frame: &Telemetry,
        caps: Capabilities,
        dt: f64,
    ) -> (ToneCommand, TriggerSource, EffectLevels) {
        if !caps.speed {
            self.flag_abs.hold.reset();
            self.inferred = detector(VibrationEffect::AbsBrakes);
            self.inferred_hold.reset();
            return (
                ToneCommand::default(),
                TriggerSource::Unavailable,
                EffectLevels::default(),
            );
        }
        let use_flag = match self.abs_source {
            AbsSource::Auto => caps.verified_abs_flag,
            AbsSource::GameFlag => true,
            AbsSource::Inferred => false,
        };
        if use_flag {
            let flag = if !caps.abs_flag || !frame.abs().is_finite() || frame.abs() < 0.0 {
                AbsFlag::Unavailable
            } else if frame.abs() > 0.0 {
                AbsFlag::Active
            } else {
                AbsFlag::Inactive
            };
            let source = if flag == AbsFlag::Unavailable {
                TriggerSource::Unavailable
            } else {
                TriggerSource::GameFlag
            };
            self.flag_state = flag;
            self.flag_speed_kmh = f64::from(frame.velocity());
            self.inferred_hold.reset();
            self.inferred = detector(VibrationEffect::AbsBrakes);
            let command = self.flag_abs.update_shaped(
                now,
                flag,
                f64::from(frame.velocity()),
                self.shapes.abs,
            );
            let levels = if flag == AbsFlag::Unavailable {
                EffectLevels::default()
            } else {
                EffectLevels::new(
                    abs_flag_level(flag == AbsFlag::Active, f64::from(frame.velocity())),
                    self.shapes.abs,
                    command.level,
                )
            };
            return (command, source, levels);
        }
        self.flag_abs.hold.reset();
        if !caps.wheel_slip
            || !frame.brake().is_finite()
            || !frame.y_velocity().is_finite()
            || !frame.z_velocity().is_finite()
            || (0..WHEEL_COUNT).any(|i| !frame.tyre_slip(i).is_finite())
        {
            self.inferred = detector(VibrationEffect::AbsBrakes);
            self.inferred_hold.reset();
            return (
                ToneCommand::default(),
                TriggerSource::Unavailable,
                EffectLevels::default(),
            );
        }
        if frame.velocity() == 0 {
            self.inferred = detector(VibrationEffect::AbsBrakes);
            self.inferred_hold.reset();
            return (
                ToneCommand::default(),
                TriggerSource::Inferred,
                EffectLevels::new(0.0, self.shapes.abs, 0.0),
            );
        }
        let raw = self.inferred.play(frame, dt);
        let raw = (raw / INFERRED_ABS_REFERENCE).clamp(0.0, 1.0);
        let level = self.shapes.abs.apply(raw);
        let held = self.inferred_hold.update(now, level, ABS_DEFAULT_HOLD);
        (
            command(ABS_CARRIER_HZ, held),
            TriggerSource::Inferred,
            EffectLevels::new(raw, self.shapes.abs, held),
        )
    }
}

type WheelSlipOutput = (
    (ToneCommand, EffectLevels),
    [(ToneCommand, EffectLevels); WHEEL_COUNT],
);

// Provisional until matched captures establish the combined effect's behavior.
fn combine_wheel_slip(
    spin: WheelSlipOutput,
    lock: WheelSlipOutput,
    shape: LevelShape,
) -> WheelSlipOutput {
    let combine = |spin: (ToneCommand, EffectLevels), lock: (ToneCommand, EffectLevels)| {
        let (Some(spin_raw), Some(lock_raw)) = (spin.1.raw, lock.1.raw) else {
            return (ToneCommand::default(), EffectLevels::default());
        };
        let raw = spin_raw.max(lock_raw);
        let level = shape.apply(raw);
        (
            command(WHEEL_SLIP_FREQUENCY_HZ, level),
            EffectLevels::new(raw, shape, level),
        )
    };
    (
        combine(spin.0, lock.0),
        std::array::from_fn(|index| combine(spin.1[index], lock.1[index])),
    )
}

// Direct slip is explicitly capability-gated so a supported all-zero sample
// cannot fall through to the legacy wheel-speed estimator.
fn wheel_slip_effect(
    frame: &Telemetry,
    available: bool,
    effect: VibrationEffect,
    shape: LevelShape,
    dt: f64,
) -> WheelSlipOutput {
    let unavailable = (ToneCommand::default(), EffectLevels::default());
    let pedal = match effect {
        VibrationEffect::TyreSlip => frame.gas(),
        VibrationEffect::TyreLock => frame.brake(),
        _ => return (unavailable, [unavailable; WHEEL_COUNT]),
    };
    if !available
        || !pedal.is_finite()
        || !frame.y_velocity().is_finite()
        || !frame.z_velocity().is_finite()
        || (0..WHEEL_COUNT).any(|i| !frame.tyre_slip(i).is_finite())
    {
        return (unavailable, [unavailable; WHEEL_COUNT]);
    }
    let calculate = |tyre| {
        let raw = if frame.velocity() == 0 || (0..WHEEL_COUNT).all(|i| frame.tyre_slip(i) == 0.0) {
            0.0
        } else {
            detector_for(effect, tyre).play(frame, dt).clamp(0.0, 1.0)
        };
        let level = shape.apply(raw);
        (
            command(WHEEL_SLIP_FREQUENCY_HZ, level),
            EffectLevels::new(raw, shape, level),
        )
    };
    (calculate(TyreId::AllFour), SUSPENSION_WHEELS.map(calculate))
}

struct SuspensionChannel {
    tyre: TyreId,
    detector: HapticEffect,
    hold: PeakHold,
    active: bool,
}

impl SuspensionChannel {
    fn new(tyre: TyreId) -> Self {
        Self {
            tyre,
            detector: detector_for(VibrationEffect::Suspension, tyre),
            hold: PeakHold::default(),
            active: false,
        }
    }

    fn advance(&mut self, now: Duration) -> ToneCommand {
        command(
            SUSPENSION_FREQUENCY_HZ,
            self.hold.update(now, 0.0, SUSPENSION_HOLD),
        )
    }

    fn update(
        &mut self,
        now: Duration,
        frame: &Telemetry,
        caps: Capabilities,
        dt: f64,
        shape: LevelShape,
    ) -> (ToneCommand, EffectLevels) {
        if !caps.speed
            || !caps.suspension_velocity
            || frame.velocity() == 0
            || (0..WHEEL_COUNT).any(|i| !frame.susp_velocity(i).is_finite())
        {
            *self = Self::new(self.tyre);
            let levels = if caps.speed
                && caps.suspension_velocity
                && frame.velocity() == 0
                && (0..WHEEL_COUNT).all(|i| frame.susp_velocity(i).is_finite())
            {
                EffectLevels::new(0.0, shape, 0.0)
            } else {
                EffectLevels::default()
            };
            return (ToneCommand::default(), levels);
        }
        let raw = self.detector.play(frame, dt);
        let raw = (raw / SUSPENSION_REFERENCE).clamp(0.0, 1.0).sqrt();
        let level = shape.apply(raw);
        let hit = if self.active { 0.0 } else { level };
        self.active = level > 0.0;
        let held = self.hold.update(now, hit, SUSPENSION_HOLD);
        (
            command(SUSPENSION_FREQUENCY_HZ, held),
            EffectLevels::new(raw, shape, held),
        )
    }
}

fn command(frequency_hz: f64, level: f64) -> ToneCommand {
    if level <= 0.0 {
        return ToneCommand::default();
    }
    ToneCommand {
        frequency_hz,
        level,
    }
}

fn shape_tone(tone: ToneCommand, shape: LevelShape, start_hz: f64, end_hz: f64) -> ToneCommand {
    let level = shape.apply(tone.level);
    let frequency = match shape.pitch_source {
        PitchSource::PreShape => tone.frequency_hz,
        PitchSource::PostShape => start_hz + (end_hz - start_hz) * level,
    };
    command(frequency, level)
}

impl ReferenceCommands {
    fn silent() -> Self {
        Self {
            abs: ToneCommand::default(),
            abs_source: TriggerSource::Unavailable,
            suspension: ToneCommand::default(),
            suspension_corners: [ToneCommand::default(); WHEEL_COUNT],
            road: ToneCommand::default(),
            engine: ToneCommand::default(),
            gear: ToneCommand::default(),
            wheel_spin: ToneCommand::default(),
            wheel_spin_corners: [ToneCommand::default(); WHEEL_COUNT],
            wheel_lock: ToneCommand::default(),
            wheel_lock_corners: [ToneCommand::default(); WHEEL_COUNT],
            wheel_spin_lock: ToneCommand::default(),
            wheel_spin_lock_corners: [ToneCommand::default(); WHEEL_COUNT],
            levels: ReferenceLevels::default(),
        }
    }
}

/// A normalized oscillator command. Silence has zero level and frequency.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ToneCommand {
    pub frequency_hz: f64,
    pub level: f64,
}

/// Normalized RPM drives pitch directly, before any subsequent gain shaping.
pub fn engine_tone(rpm: f64, max_rpm: f64) -> ToneCommand {
    if !rpm.is_finite() || !max_rpm.is_finite() || rpm <= 0.0 || max_rpm <= 0.0 {
        return ToneCommand::default();
    }
    let level = (rpm / max_rpm).clamp(0.0, 1.0);
    ToneCommand {
        frequency_hz: ENGINE_MIN_HZ + (ENGINE_MAX_HZ - ENGINE_MIN_HZ) * level,
        level,
    }
}

/// Speed-driven road texture, independent of suspension impact processing.
pub fn road_texture(speed_kmh: f64) -> ToneCommand {
    if !speed_kmh.is_finite() || speed_kmh <= ROAD_MIN_SPEED_KMH {
        return ToneCommand::default();
    }
    let level = ((speed_kmh - ROAD_MIN_SPEED_KMH) / (ROAD_MAX_SPEED_KMH - ROAD_MIN_SPEED_KMH))
        .clamp(0.0, 1.0);
    ToneCommand {
        frequency_hz: ROAD_MAX_HZ + (ROAD_MIN_HZ - ROAD_MAX_HZ) * level,
        level,
    }
}

/// A verified flag may be inactive; unavailable or stale input must not trigger a hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbsFlag {
    Active,
    Inactive,
    Unavailable,
}

#[derive(Debug, Default)]
pub struct FlagAbs {
    hold: PeakHold,
}

impl FlagAbs {
    pub fn update(&mut self, now: Duration, flag: AbsFlag, speed_kmh: f64) -> ToneCommand {
        self.update_shaped(now, flag, speed_kmh, LevelShape::default())
    }

    fn update_shaped(
        &mut self,
        now: Duration,
        flag: AbsFlag,
        speed_kmh: f64,
        shape: LevelShape,
    ) -> ToneCommand {
        if flag == AbsFlag::Unavailable || !speed_kmh.is_finite() || speed_kmh <= 0.0 {
            self.hold.reset();
            return ToneCommand::default();
        }
        let raw = shape.apply(abs_flag_level(flag == AbsFlag::Active, speed_kmh));
        let level = self.hold.update(now, raw, ABS_DEFAULT_HOLD);
        if level == 0.0 {
            return ToneCommand::default();
        }
        ToneCommand {
            frequency_hz: ABS_CARRIER_HZ,
            level,
        }
    }
}

/// Deterministic mono floating-point PCM renderer for offline effect previews.
pub struct OfflineTone {
    sample_rate: u32,
    phase: f64,
    noise_state: u64,
}

impl OfflineTone {
    pub fn new(sample_rate: u32) -> Option<Self> {
        Self::with_seed(sample_rate, DEFAULT_NOISE_SEED)
    }

    pub fn with_seed(sample_rate: u32, seed: u64) -> Option<Self> {
        (sample_rate > 0).then_some(Self {
            sample_rate,
            phase: 0.0,
            noise_state: if seed == 0 { DEFAULT_NOISE_SEED } else { seed },
        })
    }

    pub fn render(&mut self, command: ToneCommand, output: &mut [f32]) {
        self.render_with_grain(command, 0.0, output);
    }

    /// Grain is a seeded amplitude variation from zero to one.
    pub fn render_with_grain(&mut self, command: ToneCommand, grain: f64, output: &mut [f32]) {
        if !command.frequency_hz.is_finite()
            || !command.level.is_finite()
            || command.frequency_hz <= 0.0
            || command.frequency_hz >= f64::from(self.sample_rate) / 2.0
            || command.level <= 0.0
        {
            output.fill(0.0);
            return;
        }
        let step = std::f64::consts::TAU * command.frequency_hz / f64::from(self.sample_rate);
        let level = command.level.clamp(0.0, 1.0);
        let grain = if grain.is_finite() {
            grain.clamp(0.0, 1.0)
        } else {
            0.0
        };
        for sample in output {
            let grain_gain = if grain > 0.0 {
                self.noise_state ^= self.noise_state << 13;
                self.noise_state ^= self.noise_state >> 7;
                self.noise_state ^= self.noise_state << 17;
                let noise = (self.noise_state >> NOISE_SHIFT) as f64 / NOISE_SCALE;
                1.0 - grain + grain * noise
            } else {
                1.0
            };
            *sample = (self.phase.sin() * level * grain_gain) as f32;
            self.phase = (self.phase + step) % std::f64::consts::TAU;
        }
    }
}

const DEFAULT_NOISE_SEED: u64 = 0x9e37_79b9_7f4a_7c15;
const NOISE_SHIFT: u32 = 11;
const NOISE_SCALE: f64 = (1_u64 << (u64::BITS - NOISE_SHIFT)) as f64;

/// Holds the strongest input until the configured time after the last input.
#[derive(Debug, Default)]
pub struct PeakHold {
    last_active: Option<Duration>,
    peak: f64,
}

impl PeakHold {
    pub fn update(&mut self, now: Duration, input: f64, duration: Duration) -> f64 {
        if !input.is_finite() {
            self.reset();
            return 0.0;
        }
        if self.last_active.is_some_and(|last| now < last) {
            self.reset();
        }
        if input > 0.0 {
            self.peak = self.peak.max(input.clamp(0.0, 1.0));
            self.last_active = Some(now);
            return self.peak;
        }
        if self.last_active.is_some_and(|last| now - last < duration) {
            return self.peak;
        }
        self.reset();
        0.0
    }

    pub fn reset(&mut self) {
        self.last_active = None;
        self.peak = 0.0;
    }
}

/// Derive ABS intensity from a verified game intervention flag.
pub fn abs_flag_level(active: bool, speed_kmh: f64) -> f64 {
    if !active || !speed_kmh.is_finite() || speed_kmh <= 0.0 {
        return 0.0;
    }
    let speed = (speed_kmh / ABS_FULL_SPEED_KMH).clamp(0.0, 1.0);
    ABS_MINIMUM_LEVEL + (1.0 - ABS_MINIMUM_LEVEL) * speed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peak_hold_tracks_strongest_hit_and_expires_after_last_input() {
        let mut hold = PeakHold::default();
        assert_eq!(hold.update(Duration::ZERO, 0.4, ABS_DEFAULT_HOLD), 0.4);
        assert_eq!(
            hold.update(Duration::from_millis(20), 0.8, ABS_DEFAULT_HOLD),
            0.8
        );
        assert_eq!(
            hold.update(Duration::from_millis(30), 0.2, ABS_DEFAULT_HOLD),
            0.8
        );
        assert_eq!(
            hold.update(Duration::from_millis(109), 0.0, ABS_DEFAULT_HOLD),
            0.8
        );
        assert_eq!(
            hold.update(Duration::from_millis(110), 0.0, ABS_DEFAULT_HOLD),
            0.0
        );
    }

    #[test]
    fn abs_level_requires_intervention_and_motion() {
        assert_eq!(abs_flag_level(false, 20.0), 0.0);
        assert_eq!(abs_flag_level(true, 0.0), 0.0);
        assert_eq!(abs_flag_level(true, f64::NAN), 0.0);
        assert_eq!(abs_flag_level(true, 5.0), 0.75);
        assert_eq!(abs_flag_level(true, 20.0), 1.0);
    }

    #[test]
    fn invalid_input_and_clock_reset_clear_the_previous_hit() {
        let mut hold = PeakHold::default();
        hold.update(Duration::from_millis(100), 0.9, ABS_DEFAULT_HOLD);
        assert_eq!(
            hold.update(Duration::from_millis(101), f64::NAN, ABS_DEFAULT_HOLD),
            0.0
        );
        hold.update(Duration::from_millis(100), 0.9, ABS_DEFAULT_HOLD);
        assert_eq!(
            hold.update(Duration::from_millis(10), 0.2, ABS_DEFAULT_HOLD),
            0.2
        );
    }

    #[test]
    fn presets_use_normalized_inputs_and_reject_invalid_values() {
        assert_eq!(engine_tone(0.0, 8000.0), ToneCommand::default());
        assert_eq!(
            engine_tone(4000.0, 8000.0),
            ToneCommand {
                frequency_hz: 42.0,
                level: 0.5
            }
        );
        assert_eq!(
            engine_tone(9000.0, 8000.0),
            ToneCommand {
                frequency_hz: 50.0,
                level: 1.0
            }
        );
        assert_eq!(engine_tone(f64::NAN, 8000.0), ToneCommand::default());
        assert_eq!(road_texture(5.0), ToneCommand::default());
        assert_eq!(
            road_texture(120.0),
            ToneCommand {
                frequency_hz: 44.0,
                level: 1.0
            }
        );
        assert_eq!(road_texture(f64::INFINITY), ToneCommand::default());
        let middle = road_texture(62.5);
        assert_eq!(
            middle,
            ToneCommand {
                frequency_hz: 47.0,
                level: 0.5
            }
        );
    }

    #[test]
    fn abs_holds_a_verified_hit_but_drops_unavailable_or_stationary_input() {
        let mut abs = FlagAbs::default();
        let hit = abs.update(Duration::ZERO, AbsFlag::Active, 5.0);
        assert_eq!(
            hit,
            ToneCommand {
                frequency_hz: ABS_CARRIER_HZ,
                level: 0.75
            }
        );
        assert_eq!(
            abs.update(Duration::from_millis(79), AbsFlag::Inactive, 5.0),
            hit
        );
        assert_eq!(
            abs.update(Duration::from_millis(80), AbsFlag::Inactive, 5.0),
            ToneCommand::default()
        );
        abs.update(Duration::from_millis(81), AbsFlag::Active, 10.0);
        assert_eq!(
            abs.update(Duration::from_millis(82), AbsFlag::Unavailable, 10.0),
            ToneCommand::default()
        );
        assert_eq!(
            abs.update(Duration::from_millis(83), AbsFlag::Inactive, 10.0),
            ToneCommand::default()
        );
        abs.update(Duration::from_millis(84), AbsFlag::Active, 10.0);
        assert_eq!(
            abs.update(Duration::from_millis(85), AbsFlag::Active, 0.0),
            ToneCommand::default()
        );
    }

    #[test]
    fn offline_tone_is_repeatable_across_chunks_and_bounds_output() {
        const RATE: u32 = 4_400;
        let command = ToneCommand {
            frequency_hz: ABS_CARRIER_HZ,
            level: 0.5,
        };
        let mut whole = vec![0.0; RATE as usize];
        let mut chunked = vec![0.0; RATE as usize];
        OfflineTone::new(RATE).unwrap().render(command, &mut whole);
        let mut renderer = OfflineTone::new(RATE).unwrap();
        for chunk in chunked.chunks_mut(137) {
            renderer.render(command, chunk);
        }
        assert_eq!(whole, chunked);
        assert!(whole.iter().all(|sample| sample.abs() <= 0.5));
        let crossings = whole
            .windows(2)
            .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
            .count();
        assert_eq!(crossings, ABS_CARRIER_HZ as usize);
        renderer.render(
            ToneCommand {
                frequency_hz: f64::NAN,
                level: 1.0,
            },
            &mut chunked,
        );
        assert!(chunked.iter().all(|sample| *sample == 0.0));
        assert!(OfflineTone::new(0).is_none());
    }

    #[test]
    fn auto_abs_uses_only_verified_flag_and_rejects_stale_frames() {
        let mut engine = ReferenceEngine::new(AbsSource::Auto);
        let mut frame = Telemetry::new();
        frame.set_velocity(20);
        frame.set_y_velocity(20.0);
        frame.set_brake(0.5);
        frame.set_abs(1.0);
        let mut caps = Capabilities {
            speed: true,
            abs_flag: true,
            wheel_slip: true,
            ..Capabilities::default()
        };
        let first = engine.update(Duration::ZERO, &frame, caps, true);
        assert_eq!(first.abs_source, TriggerSource::Inferred);
        assert_eq!(first.abs.level, 0.0);
        caps.verified_abs_flag = true;
        let hit = engine.update(Duration::from_millis(16), &frame, caps, true);
        assert_eq!(hit.abs_source, TriggerSource::GameFlag);
        assert_eq!(hit.abs.level, 1.0);
        frame.set_abs(0.0);
        let held = engine.update(Duration::from_millis(32), &frame, caps, true);
        assert_eq!(held.abs.level, 1.0);
        let stale = engine.update(Duration::from_millis(48), &frame, caps, false);
        assert_eq!(stale, ReferenceCommands::silent());
        assert_eq!(
            engine
                .update(Duration::from_millis(64), &frame, caps, true)
                .abs
                .level,
            0.0
        );
    }

    #[test]
    fn explicit_game_flag_requires_supported_finite_input() {
        let mut engine = ReferenceEngine::new(AbsSource::GameFlag);
        let mut frame = Telemetry::new();
        frame.set_velocity(20);
        frame.set_abs(1.0);
        let mut caps = Capabilities {
            speed: true,
            ..Capabilities::default()
        };
        assert_eq!(
            engine.update(Duration::ZERO, &frame, caps, true).abs_source,
            TriggerSource::Unavailable
        );
        caps.abs_flag = true;
        assert_eq!(
            engine
                .update(Duration::from_millis(1), &frame, caps, true)
                .abs
                .level,
            1.0
        );
        frame.set_abs(f64::NAN);
        let invalid = engine.update(Duration::from_millis(2), &frame, caps, true);
        assert_eq!(invalid.abs_source, TriggerSource::Unavailable);
        assert_eq!(invalid.abs.level, 0.0);
        frame.set_abs(1.0);
        engine.update(Duration::from_millis(3), &frame, caps, true);
        frame.set_abs(-1.0);
        let invalid = engine.update(Duration::from_millis(4), &frame, caps, true);
        assert_eq!(invalid.abs_source, TriggerSource::Unavailable);
        assert_eq!(invalid.abs.level, 0.0);
    }

    #[test]
    fn missing_speed_and_rpm_capabilities_are_silent() {
        let mut engine = ReferenceEngine::new(AbsSource::GameFlag);
        let mut frame = Telemetry::new();
        frame.set_velocity(100);
        frame.set_rpms(4000);
        frame.set_maxrpm(8000);
        frame.set_abs(1.0);
        let output = engine.update(
            Duration::ZERO,
            &frame,
            Capabilities {
                abs_flag: true,
                ..Capabilities::default()
            },
            true,
        );
        assert_eq!(output.abs_source, TriggerSource::Unavailable);
        assert_eq!(output.abs.level, 0.0);
        assert_eq!(output.road.level, 0.0);
        assert_eq!(output.engine.level, 0.0);
        assert_eq!(output.levels.abs, EffectLevels::default());
        assert_eq!(output.levels.road, EffectLevels::default());
        assert_eq!(output.levels.engine, EffectLevels::default());
    }

    #[test]
    fn gear_modes_detect_transitions_and_debounce_neutral_reengagement() {
        const FIRST_GEAR: u32 = 2;
        let caps = Capabilities {
            gear: true,
            ..Capabilities::default()
        };
        for (mode, expected) in [
            (GearMode::Always, [1.0, 1.0, 0.0]),
            (GearMode::Engage, [1.0, 0.0, 1.0]),
            (GearMode::Disengage, [0.0, 1.0, 0.0]),
        ] {
            let settings = GearSettings {
                mode,
                ..GearSettings::default()
            };
            let mut engine = ReferenceEngine::with_settings(
                AbsSource::Auto,
                AbsEnvelope::Hold,
                settings,
                ReferenceShapes::default(),
            );
            let mut frame = Telemetry::new();
            frame.set_gear(GEAR_NEUTRAL);
            assert_eq!(
                engine
                    .update(Duration::ZERO, &frame, caps, true)
                    .levels
                    .gear
                    .raw,
                Some(0.0)
            );
            for (index, gear) in [FIRST_GEAR, GEAR_NEUTRAL, FIRST_GEAR]
                .into_iter()
                .enumerate()
            {
                frame.set_gear(gear);
                let now = Duration::from_millis((index as u64 + 1) * 10);
                assert_eq!(
                    engine.update(now, &frame, caps, true).levels.gear.raw,
                    Some(expected[index])
                );
            }
        }
    }

    #[test]
    fn gear_hold_expires_and_missing_telemetry_rearms_without_a_false_shift() {
        const FIRST_GEAR: u32 = 2;
        let caps = Capabilities {
            gear: true,
            ..Capabilities::default()
        };
        let mut engine = ReferenceEngine::new(AbsSource::Auto);
        let mut frame = Telemetry::new();
        frame.set_gear(GEAR_NEUTRAL);
        engine.update(Duration::ZERO, &frame, caps, true);
        frame.set_gear(FIRST_GEAR);
        let hit = engine.update(Duration::from_millis(10), &frame, caps, true);
        assert_eq!(
            hit.gear,
            ToneCommand {
                frequency_hz: GEAR_FREQUENCY_HZ,
                level: 1.0
            }
        );
        assert_eq!(
            engine.advance(Duration::from_millis(89), true).gear.level,
            1.0
        );
        assert_eq!(
            engine.advance(Duration::from_millis(90), true).gear.level,
            0.0
        );
        assert_eq!(
            engine
                .update(
                    Duration::from_millis(100),
                    &frame,
                    Capabilities::default(),
                    true
                )
                .levels
                .gear,
            EffectLevels::default()
        );
        frame.set_gear(GEAR_NEUTRAL);
        let primed = engine.update(Duration::from_millis(110), &frame, caps, true);
        assert_eq!(primed.levels.gear.raw, Some(0.0));
        assert_eq!(primed.gear.level, 0.0);
    }

    #[test]
    fn inferred_abs_uses_slip_pumping_and_stops_at_standstill() {
        let mut engine = ReferenceEngine::new(AbsSource::Inferred);
        let mut frame = Telemetry::new();
        frame.set_velocity(100);
        frame.set_y_velocity(100.0);
        frame.set_brake(0.5);
        frame.set_tyre_slip(0, 0.5);
        let caps = Capabilities {
            speed: true,
            wheel_slip: true,
            ..Capabilities::default()
        };
        assert_eq!(
            engine.update(Duration::ZERO, &frame, caps, true).abs.level,
            0.0
        );
        frame.set_tyre_slip(0, 0.9);
        assert!(
            engine
                .update(Duration::from_millis(16), &frame, caps, true)
                .abs
                .level
                > 0.0
        );
        frame.set_velocity(0);
        assert_eq!(
            engine
                .update(Duration::from_millis(32), &frame, caps, true)
                .abs
                .level,
            0.0
        );
    }

    #[test]
    fn advancing_between_frames_does_not_resample_the_slip_detector() {
        let mut advanced = ReferenceEngine::new(AbsSource::Inferred);
        let mut direct = ReferenceEngine::new(AbsSource::Inferred);
        let mut frame = Telemetry::new();
        frame.set_velocity(100);
        frame.set_y_velocity(100.0);
        frame.set_brake(0.5);
        frame.set_tyre_slip(0, 0.5);
        let caps = Capabilities {
            speed: true,
            wheel_slip: true,
            ..Capabilities::default()
        };
        advanced.update(Duration::ZERO, &frame, caps, true);
        direct.update(Duration::ZERO, &frame, caps, true);
        for ms in (10..80).step_by(10) {
            advanced.advance(Duration::from_millis(ms), true);
        }
        frame.set_tyre_slip(0, 0.9);
        let expected = direct.update(Duration::from_millis(80), &frame, caps, true);
        let actual = advanced.update(Duration::from_millis(80), &frame, caps, true);
        assert_eq!(actual.abs, expected.abs);
        assert!(actual.abs.level > 0.0);
        assert_eq!(
            advanced.advance(Duration::from_millis(159), true).abs,
            actual.abs
        );
        assert_eq!(
            advanced.advance(Duration::from_millis(160), true).abs,
            ToneCommand::default()
        );
    }

    #[test]
    fn flag_hold_and_suspension_advance_without_new_frames() {
        let mut engine = ReferenceEngine::new(AbsSource::GameFlag);
        let mut frame = Telemetry::new();
        frame.set_velocity(50);
        frame.set_abs(1.0);
        frame.set_susp_velocity(0, 0.2);
        let caps = Capabilities {
            speed: true,
            abs_flag: true,
            suspension_velocity: true,
            ..Capabilities::default()
        };
        engine.update(Duration::ZERO, &frame, caps, true);
        assert_eq!(
            engine.advance(Duration::from_millis(10), true).abs.level,
            1.0
        );
        frame.set_abs(0.0);
        frame.set_susp_velocity(0, 5.0);
        let hit = engine.update(Duration::from_millis(20), &frame, caps, true);
        assert!(hit.suspension.level > 0.0);
        let held = engine.advance(Duration::from_millis(89), true);
        assert_eq!(held.abs.level, 1.0);
        assert_eq!(held.suspension, hit.suspension);
        assert_eq!(
            engine.advance(Duration::from_millis(90), true).abs.level,
            0.0
        );
        assert_eq!(
            engine
                .advance(Duration::from_millis(120), true)
                .suspension
                .level,
            0.0
        );
        assert_eq!(
            engine.advance(Duration::from_millis(121), false),
            ReferenceCommands::silent()
        );
    }

    #[test]
    fn level_shape_rejects_invalid_values_and_keeps_silence_silent() {
        let shape = LevelShape {
            threshold: 0.2,
            gamma: 2.0,
            minimum_force: 0.2,
            curve: None,
            pitch_source: PitchSource::PreShape,
        };
        assert!(shape.valid());
        assert_eq!(shape.apply(0.0), 0.0);
        assert_eq!(shape.apply(0.2), 0.0);
        assert!((shape.apply(0.6) - 0.4).abs() < 1e-12);
        assert_eq!(shape.apply(1.0), 1.0);
        assert_eq!(shape.apply(f64::NAN), 0.0);
        assert!(!LevelShape {
            gamma: 0.0,
            ..shape
        }
        .valid());
        assert_eq!(
            LevelShape {
                threshold: 1.0,
                ..shape
            }
            .apply(1.0),
            0.0
        );
    }

    #[test]
    fn spline_passes_through_points_without_overshooting() {
        let curve = SplineCurve::new(&[[0.0, 0.0], [0.5, 0.25], [1.0, 1.0]]).unwrap();
        assert_eq!(curve.evaluate(0.0), 0.0);
        assert_eq!(curve.evaluate(0.25), 0.125);
        assert_eq!(curve.evaluate(0.5), 0.25);
        assert_eq!(curve.evaluate(0.75), 0.625);
        assert_eq!(curve.evaluate(1.0), 1.0);
        let values: Vec<f64> = (0..=100)
            .map(|value| curve.evaluate(f64::from(value) / 100.0))
            .collect();
        assert!(values.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(SplineCurve::new(&[[0.0, 0.0], [0.5, 0.3], [0.5, 0.7], [1.0, 1.0]]).is_none());
        assert!(SplineCurve::new(&[[0.0, 0.1], [1.0, 1.0]]).is_none());
        assert!(SplineCurve::new(&[[0.0, 0.0], [f64::NAN, 1.0]]).is_none());
    }

    #[test]
    fn shaping_precedes_abs_hold_and_does_not_change_engine_pitch() {
        let shape = LevelShape {
            gamma: 2.0,
            ..LevelShape::default()
        };
        let shapes = ReferenceShapes {
            abs: shape,
            engine: shape,
            ..ReferenceShapes::default()
        };
        let mut engine =
            ReferenceEngine::with_shapes(AbsSource::GameFlag, AbsEnvelope::Hold, shapes);
        let mut frame = Telemetry::new();
        frame.set_velocity(5);
        frame.set_abs(1.0);
        frame.set_rpms(4000);
        frame.set_maxrpm(8000);
        let caps = Capabilities {
            speed: true,
            engine_rpm: true,
            abs_flag: true,
            ..Capabilities::default()
        };
        let hit = engine.update(Duration::ZERO, &frame, caps, true);
        assert_eq!(hit.abs.level, 0.75_f64.powi(2));
        assert_eq!(hit.levels.abs.raw, Some(0.75));
        assert_eq!(hit.levels.abs.shaped, Some(0.75_f64.powi(2)));
        assert_eq!(hit.levels.abs.envelope, Some(0.75_f64.powi(2)));
        assert_eq!(
            hit.engine,
            ToneCommand {
                frequency_hz: 42.0,
                level: 0.25
            }
        );
        frame.set_abs(0.0);
        let held = engine.update(Duration::from_millis(10), &frame, caps, true);
        assert_eq!(held.abs, hit.abs);
        assert_eq!(held.levels.abs.raw, Some(0.0));
        assert_eq!(held.levels.abs.shaped, Some(0.0));
        assert_eq!(held.levels.abs.envelope, Some(hit.abs.level));
        assert_eq!(
            engine.advance(Duration::from_millis(80), true).abs.level,
            0.0
        );
    }

    #[test]
    fn post_shape_pitch_uses_shaped_level_for_engine_and_road() {
        let shape = LevelShape {
            gamma: 2.0,
            pitch_source: PitchSource::PostShape,
            ..LevelShape::default()
        };
        let shapes = ReferenceShapes {
            engine: shape,
            road: shape,
            ..ReferenceShapes::default()
        };
        let mut engine = ReferenceEngine::with_shapes(AbsSource::Auto, AbsEnvelope::Hold, shapes);
        let mut frame = Telemetry::new();
        frame.set_rpms(4000);
        frame.set_maxrpm(8000);
        // Integer SIMAPI speed is 62 km/h, so calculate the expected road level explicitly.
        frame.set_velocity(62);
        let output = engine.update(
            Duration::ZERO,
            &frame,
            Capabilities {
                speed: true,
                engine_rpm: true,
                ..Capabilities::default()
            },
            true,
        );
        assert_eq!(
            output.engine,
            ToneCommand {
                frequency_hz: 38.0,
                level: 0.25
            }
        );
        let road_level = road_texture(62.0).level.powi(2);
        assert!(
            (output.road.frequency_hz - (ROAD_MAX_HZ + (ROAD_MIN_HZ - ROAD_MAX_HZ) * road_level))
                .abs()
                < 1e-12
        );
        assert_eq!(output.road.level, road_level);
    }

    #[test]
    fn optional_legacy_gate_has_the_expected_eight_hz_window() {
        let mut engine =
            ReferenceEngine::with_envelope(AbsSource::GameFlag, AbsEnvelope::LegacyGate);
        let mut frame = Telemetry::new();
        frame.set_velocity(20);
        frame.set_abs(1.0);
        let caps = Capabilities {
            speed: true,
            abs_flag: true,
            ..Capabilities::default()
        };
        assert!(
            engine
                .update(Duration::from_millis(49), &frame, caps, true)
                .abs
                .level
                > 0.0
        );
        let closed = engine.update(Duration::from_millis(50), &frame, caps, true);
        assert_eq!(closed.abs.level, 0.0);
        assert_eq!(closed.levels.abs.raw, Some(1.0));
        assert_eq!(closed.levels.abs.shaped, Some(1.0));
        assert_eq!(closed.levels.abs.envelope, Some(0.0));
        assert!(
            engine
                .update(Duration::from_millis(125), &frame, caps, true)
                .abs
                .level
                > 0.0
        );
    }

    #[test]
    fn suspension_is_an_impact_and_clears_on_missing_capability() {
        let mut engine = ReferenceEngine::new(AbsSource::Auto);
        let mut frame = Telemetry::new();
        frame.set_velocity(100);
        frame.set_susp_velocity(0, 0.2);
        let caps = Capabilities {
            speed: true,
            suspension_velocity: true,
            ..Capabilities::default()
        };
        assert_eq!(
            engine
                .update(Duration::ZERO, &frame, caps, true)
                .suspension
                .level,
            0.0
        );
        frame.set_susp_velocity(0, 5.0);
        let hit = engine
            .update(Duration::from_millis(16), &frame, caps, true)
            .suspension;
        assert!(hit.level > 0.0);
        assert_eq!(
            engine
                .update(Duration::from_millis(32), &frame, caps, true)
                .suspension,
            hit
        );
        assert_eq!(
            engine
                .update(
                    Duration::from_millis(33),
                    &frame,
                    Capabilities::default(),
                    true
                )
                .suspension
                .level,
            0.0
        );
    }

    #[test]
    fn suspension_impacts_are_localized_and_reset_when_input_is_unavailable() {
        const FRONT_LEFT: usize = 0;
        let caps = Capabilities {
            speed: true,
            suspension_velocity: true,
            ..Capabilities::default()
        };
        let mut engine = ReferenceEngine::new(AbsSource::Auto);
        let mut frame = Telemetry::new();
        frame.set_velocity(100);
        for index in 0..WHEEL_COUNT {
            frame.set_susp_velocity(index, 0.2);
        }
        engine.update(Duration::ZERO, &frame, caps, true);
        frame.set_susp_velocity(FRONT_LEFT, 5.0);
        let hit = engine.update(Duration::from_millis(16), &frame, caps, true);
        assert!(hit.suspension.level > 0.0);
        assert!(hit.suspension_corners[FRONT_LEFT].level > 0.0);
        assert!(hit.suspension_corners[1..]
            .iter()
            .all(|tone| tone.level == 0.0));
        let held = engine.advance(Duration::from_millis(100), true);
        assert_eq!(
            held.suspension_corners[FRONT_LEFT],
            hit.suspension_corners[FRONT_LEFT]
        );
        let unavailable = engine.update(
            Duration::from_millis(101),
            &frame,
            Capabilities::default(),
            true,
        );
        assert!(unavailable
            .suspension_corners
            .iter()
            .all(|tone| tone.level == 0.0));
        assert!(unavailable
            .levels
            .suspension_corners
            .iter()
            .all(|levels| levels.raw.is_none()));
    }
    #[test]
    fn wheel_spin_and_lock_follow_corner_sign_pedals_and_shape() {
        const FRONT_LEFT: usize = 0;
        const REAR_LEFT: usize = 2;
        let shapes = ReferenceShapes {
            wheel_spin: LevelShape {
                gamma: 2.0,
                ..LevelShape::default()
            },
            ..ReferenceShapes::default()
        };
        let mut engine = ReferenceEngine::with_shapes(AbsSource::Auto, AbsEnvelope::Hold, shapes);
        let mut frame = Telemetry::new();
        frame.set_velocity(80);
        frame.set_y_velocity(20.0);
        frame.set_gas(0.5);
        frame.set_brake(0.5);
        frame.set_tyre_slip(FRONT_LEFT, -0.5);
        frame.set_tyre_slip(REAR_LEFT, 0.3);
        let caps = Capabilities {
            speed: true,
            wheel_spin: true,
            wheel_lock: true,
            ..Capabilities::default()
        };
        let output = engine.update(Duration::ZERO, &frame, caps, true);
        assert_eq!(output.wheel_spin_corners[FRONT_LEFT].level, 0.25);
        assert_eq!(output.wheel_spin.level, 0.25);
        assert_eq!(output.levels.wheel_spin_corners[FRONT_LEFT].raw, Some(0.5));
        assert_eq!(output.wheel_lock_corners[REAR_LEFT].level, 0.3);
        assert_eq!(output.wheel_lock.level, 0.3);
        for (index, tone) in output.wheel_spin_corners.iter().enumerate() {
            if index != FRONT_LEFT {
                assert_eq!(tone.level, 0.0);
            }
        }
        for (index, tone) in output.wheel_lock_corners.iter().enumerate() {
            if index != REAR_LEFT {
                assert_eq!(tone.level, 0.0);
            }
        }
        frame.set_gas(0.0);
        frame.set_brake(0.0);
        let quiet = engine.update(Duration::from_millis(16), &frame, caps, true);
        assert_eq!(quiet.wheel_spin.level, 0.0);
        assert_eq!(quiet.wheel_lock.level, 0.0);
        assert_eq!(quiet.levels.wheel_spin.raw, Some(0.0));
        assert_eq!(quiet.levels.wheel_lock.raw, Some(0.0));
    }

    #[test]
    fn combined_spin_lock_shapes_raw_inputs_and_requires_both_capabilities() {
        const FRONT_LEFT: usize = 0;
        const REAR_LEFT: usize = 2;
        let shapes = ReferenceShapes {
            wheel_spin: LevelShape {
                gamma: 3.0,
                ..LevelShape::default()
            },
            wheel_lock: LevelShape {
                gamma: 3.0,
                ..LevelShape::default()
            },
            wheel_spin_lock: LevelShape {
                gamma: 2.0,
                ..LevelShape::default()
            },
            ..ReferenceShapes::default()
        };
        let mut engine = ReferenceEngine::with_shapes(AbsSource::Auto, AbsEnvelope::Hold, shapes);
        let mut frame = Telemetry::new();
        frame.set_velocity(80);
        frame.set_y_velocity(20.0);
        frame.set_gas(0.5);
        frame.set_brake(0.5);
        frame.set_tyre_slip(FRONT_LEFT, -0.5);
        frame.set_tyre_slip(REAR_LEFT, 0.3);
        let caps = Capabilities {
            speed: true,
            wheel_spin: true,
            wheel_lock: true,
            ..Capabilities::default()
        };
        let active = engine.update(Duration::ZERO, &frame, caps, true);
        assert_eq!(active.wheel_spin_lock.level, 0.25);
        assert_eq!(active.levels.wheel_spin_lock.raw, Some(0.5));
        assert_eq!(active.wheel_spin_lock_corners[FRONT_LEFT].level, 0.25);
        assert_eq!(active.wheel_spin_lock_corners[REAR_LEFT].level, 0.09);
        assert_eq!(active.wheel_spin_lock_corners[1].level, 0.0);
        assert_eq!(active.levels.wheel_spin_lock_corners[1].raw, Some(0.0));
        let missing = engine.update(
            Duration::from_millis(16),
            &frame,
            Capabilities {
                wheel_lock: false,
                ..caps
            },
            true,
        );
        assert_eq!(missing.levels.wheel_spin_lock.raw, None);
        assert_eq!(missing.wheel_spin_lock.level, 0.0);
        assert!(missing
            .levels
            .wheel_spin_lock_corners
            .iter()
            .all(|levels| levels.raw.is_none()));
        frame.set_brake(f64::NAN);
        let invalid = engine.update(Duration::from_millis(32), &frame, caps, true);
        assert_eq!(invalid.levels.wheel_spin_lock.raw, None);
        frame.set_brake(0.5);
        engine.update(Duration::from_millis(48), &frame, caps, true);
        let stale = engine.advance(Duration::from_millis(64), false);
        assert_eq!(stale.wheel_spin_lock.level, 0.0);
        assert_eq!(stale.levels.wheel_spin_lock.raw, None);
    }

    #[test]
    fn wheel_slip_zero_unavailable_invalid_and_stale_are_distinct() {
        let mut engine = ReferenceEngine::new(AbsSource::Auto);
        let mut frame = Telemetry::new();
        frame.set_velocity(80);
        frame.set_y_velocity(20.0);
        frame.set_gas(0.5);
        frame.set_brake(0.5);
        for wheel in 0..WHEEL_COUNT {
            frame.set_tyre_diameter(wheel, 1.0);
            frame.set_tyre_rps(wheel, 1.0);
        }
        let caps = Capabilities {
            speed: true,
            wheel_spin: true,
            wheel_lock: true,
            ..Capabilities::default()
        };
        let quiet = engine.update(Duration::ZERO, &frame, caps, true);
        assert_eq!(quiet.levels.wheel_spin.raw, Some(0.0));
        assert_eq!(quiet.levels.wheel_lock.raw, Some(0.0));
        frame.set_tyre_slip(0, -0.5);
        let active = engine.update(Duration::from_millis(16), &frame, caps, true);
        assert!(active.wheel_spin.level > 0.0);
        let stale = engine.advance(Duration::from_millis(32), false);
        assert_eq!(stale.wheel_spin.level, 0.0);
        assert_eq!(stale.levels.wheel_spin.raw, None);
        let missing = engine.update(
            Duration::from_millis(48),
            &frame,
            Capabilities::default(),
            true,
        );
        assert_eq!(missing.levels.wheel_spin.raw, None);
        assert_eq!(missing.levels.wheel_lock.raw, None);
        frame.set_tyre_slip(0, f64::NAN);
        let invalid = engine.update(Duration::from_millis(64), &frame, caps, true);
        assert_eq!(invalid.levels.wheel_spin.raw, None);
        assert_eq!(invalid.levels.wheel_lock.raw, None);
    }
}
