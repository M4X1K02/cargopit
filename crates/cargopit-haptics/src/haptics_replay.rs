//! Offline reference-effect replay. Input capabilities are declared explicitly.

use std::io::{self, Write};
use std::time::Duration;

use crate::shaker_directional::DirectionalOutput;
use crate::shaker_effects::{
    AbsEnvelope, AbsSource, Capabilities, EffectLevels, GearMode, GearSettings, LevelShape,
    OfflineTone, PitchSource, ReferenceCommands, ReferenceEngine, ReferenceShapes, SplineCurve,
    ToneCommand, TriggerSource,
};
use crate::shaker_g_force::{signed_g_force, GForceSettings};
use crate::shaker_gear_grinding::{gear_grinding, GearGrindingOutput, GearGrindingSettings};
use crate::shaker_impact::{Impact, ImpactOutput, ImpactSettings};
use crate::shaker_jump::{Jump, JumpOutput, JumpSettings};
use crate::shaker_missed_gear::{
    missed_gear, MissedGearInput, MissedGearOutput, MissedGearSettings,
};
use crate::shaker_speed::{speed, SpeedOutput, SpeedSettings};
use crate::shaker_speed_curving::{
    SpeedCurving, SpeedCurvingInput, SpeedCurvingOutput, SpeedCurvingSettings,
};
use crate::shaker_touchdown::{Touchdown, TouchdownOutput, TouchdownSettings};
use crate::shaker_traction_control::{TractionControl, TractionControlOutput};
use crate::shaker_traction_loss::{traction_loss, TractionLossInput, TractionLossOutput};
use crate::shaker_wheel_rumble::{
    WheelRumble, WheelRumbleInput, WheelRumbleOutput, WheelRumbleSettings,
};
use crate::shaker_wing_load::{wing_load, WingLoadOutput, WingLoadSettings};
use cargopit_config::calibration::{Calibration, CalibrationSample};
use cargopit_devices::haptic::TyreId;
use cargopit_devices::telemetry::Telemetry;
use serde::{Deserialize, Serialize};
use simapi_sys::WHEEL_COUNT;

#[path = "haptics_live.rs"]
pub mod live;

const SAMPLE_RATE: u32 = 48_000;
const SAMPLE_BYTES: u32 = 2;
const DEFAULT_CHANNELS: u16 = 1;
const CHANNELS_STEREO: u16 = 2;
const CHANNELS_QUAD: u16 = 4;
const CHANNELS_SURROUND_51: u16 = 6;
const CHANNELS_SURROUND_71: u16 = 8;
const MAX_CHANNELS: usize = CHANNELS_SURROUND_71 as usize;
const TICK_MS: u64 = 10;
const MAX_FRAME_AGE_MS: u64 = 100;
const MAX_DURATION_MS: u64 = 600_000;
const MS_PER_SECOND: u64 = 1_000;
const WAV_HEADER_LEN: u32 = 44;
const WAV_EXTENSIBLE_HEADER_LEN: u32 = 68;
const WAV_FORMAT_PCM: u16 = 1;
const WAV_FORMAT_EXTENSIBLE: u16 = 0xfffe;
const WAV_PCM_FORMAT_BYTES: u32 = 16;
const WAV_EXTENSIBLE_FORMAT_BYTES: u32 = 40;
const WAV_EXTENSION_BYTES: u16 = 22;
const WAV_BITS: u16 = 16;
const WAV_PCM_GUID: [u8; 16] = [
    1, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71,
];
const WAV_MASK_QUAD: u32 = 0x0033;
const WAV_MASK_SURROUND_51: u32 = 0x003f;
const WAV_MASK_SURROUND_71: u32 = 0x063f;
const PCM_MAX: f32 = i16::MAX as f32;
const EFFECT_COUNT: usize = 21;
const LOCATION_COUNT: usize = WHEEL_COUNT + 5;
const ALL_LOCATION: usize = 0;
const CORNER_OFFSET: usize = 1;
const LEFT_LOCATION: usize = CORNER_OFFSET + WHEEL_COUNT;
const RIGHT_LOCATION: usize = LEFT_LOCATION + 1;
const FRONT_LOCATION: usize = RIGHT_LOCATION + 1;
const REAR_LOCATION: usize = FRONT_LOCATION + 1;
const ABS_INDEX: usize = 0;
const SUSPENSION_INDEX: usize = 1;
const ROAD_INDEX: usize = 2;
const ENGINE_INDEX: usize = 3;
const GEAR_INDEX: usize = 4;
const WHEEL_SPIN_INDEX: usize = 5;
const WHEEL_LOCK_INDEX: usize = 6;
const WHEEL_SPIN_LOCK_INDEX: usize = 7;
const TRACTION_LOSS_INDEX: usize = 8;
const TRACTION_CONTROL_INDEX: usize = 9;
const SPEED_INDEX: usize = 10;
const LATERAL_G_INDEX: usize = 11;
const LONGITUDINAL_G_INDEX: usize = 12;
const IMPACT_INDEX: usize = 13;
const WING_LOAD_INDEX: usize = 14;
const TOUCHDOWN_INDEX: usize = 15;
const JUMP_INDEX: usize = 16;
const GEAR_GRINDING_INDEX: usize = 17;
const MISSED_GEAR_INDEX: usize = 18;
const WHEEL_RUMBLE_INDEX: usize = 19;
const SPEED_CURVING_INDEX: usize = 20;
const MAX_GEAR_DEBOUNCE_MS: u64 = 60_000;
const DEFAULT_SEED: u64 = 1;
const SUSPENSION_CALIBRATED_MAX: f64 = 8.0;
const TRACE_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Replay {
    pub end_ms: u64,
    #[serde(default)]
    pub verified_abs_flag: bool,
    #[serde(default)]
    pub abs_source: ReplayAbsSource,
    #[serde(default)]
    pub abs_envelope: ReplayAbsEnvelope,
    #[serde(default)]
    pub gear_mode: ReplayGearMode,
    #[serde(default = "default_gear_debounce_ms")]
    pub gear_debounce_ms: u64,
    #[serde(default)]
    pub road_grain: f64,
    #[serde(default)]
    pub speed: ReplaySpeed,
    #[serde(default)]
    pub lateral_g: ReplayGForce,
    #[serde(default)]
    pub longitudinal_g: ReplayGForce,
    #[serde(default)]
    pub impact: ReplayImpact,
    #[serde(default)]
    pub wing_load: ReplayWingLoad,
    #[serde(default)]
    pub touchdown: ReplayTouchdown,
    #[serde(default)]
    pub jump: ReplayJump,
    #[serde(default)]
    pub gear_grinding: ReplayGearGrinding,
    #[serde(default)]
    pub missed_gear: ReplayMissedGear,
    #[serde(default)]
    pub wheel_rumble: ReplayWheelRumble,
    #[serde(default)]
    pub speed_curving: ReplaySpeedCurving,
    #[serde(default = "default_seed")]
    pub seed: u64,
    #[serde(default = "default_channels")]
    pub channels: u16,
    #[serde(default = "default_gain")]
    pub ceiling: f32,
    #[serde(default = "default_gain")]
    pub global_gain: f32,
    #[serde(default = "default_gain")]
    pub profile_gain: f32,
    /// Optional per-output trim applied before the final PCM ceiling.
    #[serde(default)]
    pub channel_trims: Option<Vec<f32>>,
    #[serde(default)]
    pub effects: Vec<EffectMix>,
    #[serde(default)]
    pub groups: Vec<GroupMix>,
    pub ducking: Option<Ducking>,
    #[serde(default)]
    pub shaping: ReplayShaping,
    pub routes: Option<Vec<Route>>,
    pub frames: Vec<Frame>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReplayShaping {
    pub abs: ReplayShape,
    pub suspension: ReplayShape,
    pub road: ReplayShape,
    pub engine: ReplayShape,
    pub gear: ReplayShape,
    pub wheel_spin: ReplayShape,
    pub wheel_lock: ReplayShape,
    pub wheel_spin_lock: ReplayShape,
    pub traction_loss: ReplayShape,
    pub traction_control: ReplayShape,
    pub speed: ReplayShape,
    pub lateral_g: ReplayShape,
    pub longitudinal_g: ReplayShape,
    pub impact: ReplayShape,
    pub wing_load: ReplayShape,
    pub touchdown: ReplayShape,
    pub jump: ReplayShape,
    pub gear_grinding: ReplayShape,
    pub missed_gear: ReplayShape,
    pub wheel_rumble: ReplayShape,
    pub speed_curving: ReplayShape,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReplaySpeed {
    pub min_kmh: f64,
    pub max_kmh: f64,
    pub frequency_hz: f64,
}

impl Default for ReplaySpeed {
    fn default() -> Self {
        let settings = SpeedSettings::default();
        Self {
            min_kmh: settings.min_kmh,
            max_kmh: settings.max_kmh,
            frequency_hz: settings.frequency_hz,
        }
    }
}

impl From<ReplaySpeed> for SpeedSettings {
    fn from(value: ReplaySpeed) -> Self {
        Self {
            min_kmh: value.min_kmh,
            max_kmh: value.max_kmh,
            frequency_hz: value.frequency_hz,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReplayGForce {
    pub full_scale_g: f64,
    pub frequency_hz: f64,
}

impl Default for ReplayGForce {
    fn default() -> Self {
        let settings = GForceSettings::default();
        Self {
            full_scale_g: settings.full_scale_g,
            frequency_hz: settings.frequency_hz,
        }
    }
}

impl From<ReplayGForce> for GForceSettings {
    fn from(value: ReplayGForce) -> Self {
        Self {
            full_scale_g: value.full_scale_g,
            frequency_hz: value.frequency_hz,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReplayImpact {
    pub threshold_mps: f64,
    pub full_scale_mps: f64,
    pub frequency_hz: f64,
}

impl Default for ReplayImpact {
    fn default() -> Self {
        let settings = ImpactSettings::default();
        Self {
            threshold_mps: settings.threshold_mps,
            full_scale_mps: settings.full_scale_mps,
            frequency_hz: settings.frequency_hz,
        }
    }
}

impl From<ReplayImpact> for ImpactSettings {
    fn from(value: ReplayImpact) -> Self {
        Self {
            threshold_mps: value.threshold_mps,
            full_scale_mps: value.full_scale_mps,
            frequency_hz: value.frequency_hz,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReplayWingLoad {
    pub sensitivity: f64,
    pub frequency_hz: f64,
}

impl Default for ReplayWingLoad {
    fn default() -> Self {
        let settings = WingLoadSettings::default();
        Self {
            sensitivity: settings.sensitivity,
            frequency_hz: settings.frequency_hz,
        }
    }
}

impl From<ReplayWingLoad> for WingLoadSettings {
    fn from(value: ReplayWingLoad) -> Self {
        Self {
            sensitivity: value.sensitivity,
            frequency_hz: value.frequency_hz,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReplayTouchdown {
    pub frequency_hz: f64,
}

impl Default for ReplayTouchdown {
    fn default() -> Self {
        let settings = TouchdownSettings::default();
        Self {
            frequency_hz: settings.frequency_hz,
        }
    }
}

impl From<ReplayTouchdown> for TouchdownSettings {
    fn from(value: ReplayTouchdown) -> Self {
        Self {
            frequency_hz: value.frequency_hz,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReplayJump {
    pub full_scale_force: f64,
    pub frequency_hz: f64,
}

impl Default for ReplayJump {
    fn default() -> Self {
        let settings = JumpSettings::default();
        Self {
            full_scale_force: settings.full_scale_force,
            frequency_hz: settings.frequency_hz,
        }
    }
}

impl From<ReplayJump> for JumpSettings {
    fn from(value: ReplayJump) -> Self {
        Self {
            full_scale_force: value.full_scale_force,
            frequency_hz: value.frequency_hz,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReplayGearGrinding {
    pub frequency_hz: f64,
}

impl Default for ReplayGearGrinding {
    fn default() -> Self {
        let settings = GearGrindingSettings::default();
        Self {
            frequency_hz: settings.frequency_hz,
        }
    }
}

impl From<ReplayGearGrinding> for GearGrindingSettings {
    fn from(value: ReplayGearGrinding) -> Self {
        Self {
            frequency_hz: value.frequency_hz,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReplayMissedGear {
    pub frequency_hz: f64,
}

impl Default for ReplayMissedGear {
    fn default() -> Self {
        let settings = MissedGearSettings::default();
        Self {
            frequency_hz: settings.frequency_hz,
        }
    }
}

impl From<ReplayMissedGear> for MissedGearSettings {
    fn from(value: ReplayMissedGear) -> Self {
        Self {
            frequency_hz: value.frequency_hz,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReplayWheelRumble {
    pub max_effect_speed: f64,
    pub ramp_down_delay: f64,
    pub ramp_down_to: f64,
    pub use_vibration_ramp_down: bool,
    pub localization: f64,
    pub frequency_hz: f64,
}

impl Default for ReplayWheelRumble {
    fn default() -> Self {
        let settings = WheelRumbleSettings::default();
        Self {
            max_effect_speed: settings.max_effect_speed,
            ramp_down_delay: settings.ramp_down_delay,
            ramp_down_to: settings.ramp_down_to,
            use_vibration_ramp_down: settings.use_vibration_ramp_down,
            localization: settings.localization,
            frequency_hz: settings.frequency_hz,
        }
    }
}

impl From<ReplayWheelRumble> for WheelRumbleSettings {
    fn from(value: ReplayWheelRumble) -> Self {
        Self {
            max_effect_speed: value.max_effect_speed,
            ramp_down_delay: value.ramp_down_delay,
            ramp_down_to: value.ramp_down_to,
            use_vibration_ramp_down: value.use_vibration_ramp_down,
            localization: value.localization,
            frequency_hz: value.frequency_hz,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReplaySpeedCurving {
    pub low_speed: f64,
    pub high_speed: f64,
    pub auto_max_speed: bool,
    pub max_speed_percent: f64,
    pub only_in_turns: bool,
    pub curvature: f64,
    pub frequency_hz: f64,
}

impl Default for ReplaySpeedCurving {
    fn default() -> Self {
        let settings = SpeedCurvingSettings::default();
        Self {
            low_speed: settings.low_speed,
            high_speed: settings.high_speed,
            auto_max_speed: settings.auto_max_speed,
            max_speed_percent: settings.max_speed_percent,
            only_in_turns: settings.only_in_turns,
            curvature: settings.curvature,
            frequency_hz: settings.frequency_hz,
        }
    }
}

impl From<ReplaySpeedCurving> for SpeedCurvingSettings {
    fn from(value: ReplaySpeedCurving) -> Self {
        Self {
            low_speed: value.low_speed,
            high_speed: value.high_speed,
            auto_max_speed: value.auto_max_speed,
            max_speed_percent: value.max_speed_percent,
            only_in_turns: value.only_in_turns,
            curvature: value.curvature,
            frequency_hz: value.frequency_hz,
        }
    }
}

impl ReplayShaping {
    fn compile(&self) -> Result<ReferenceShapes, &'static str> {
        Ok(ReferenceShapes {
            abs: self.abs.compile()?,
            suspension: self.suspension.compile()?,
            road: self.road.compile()?,
            engine: self.engine.compile()?,
            gear: self.gear.compile()?,
            wheel_spin: self.wheel_spin.compile()?,
            wheel_lock: self.wheel_lock.compile()?,
            wheel_spin_lock: self.wheel_spin_lock.compile()?,
        })
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReplayShape {
    pub threshold: f64,
    pub gamma: f64,
    pub minimum_force: f64,
    pub curve: Option<Vec<[f64; 2]>>,
    pub pitch_source: ReplayPitchSource,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplayPitchSource {
    #[default]
    PreShape,
    PostShape,
}

impl From<ReplayPitchSource> for PitchSource {
    fn from(value: ReplayPitchSource) -> Self {
        match value {
            ReplayPitchSource::PreShape => Self::PreShape,
            ReplayPitchSource::PostShape => Self::PostShape,
        }
    }
}

impl Default for ReplayShape {
    fn default() -> Self {
        let shape = LevelShape::default();
        Self {
            threshold: shape.threshold,
            gamma: shape.gamma,
            minimum_force: shape.minimum_force,
            curve: None,
            pitch_source: ReplayPitchSource::default(),
        }
    }
}

impl ReplayShape {
    fn compile(&self) -> Result<LevelShape, &'static str> {
        let curve = self
            .curve
            .as_ref()
            .map(|points| SplineCurve::new(points).ok_or("invalid shaping spline"))
            .transpose()?;
        let shape = LevelShape {
            threshold: self.threshold,
            gamma: self.gamma,
            minimum_force: self.minimum_force,
            curve,
            pitch_source: self.pitch_source.into(),
        };
        if !shape.valid() {
            return Err(
                "shaping requires threshold in [0,1), positive gamma, and minimum_force in [0,1]",
            );
        }
        Ok(shape)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Abs,
    Suspension,
    Road,
    Engine,
    Gear,
    WheelSpin,
    WheelLock,
    WheelSpinLock,
    TractionLoss,
    TractionControl,
    Speed,
    LateralG,
    LongitudinalG,
    Impact,
    WingLoad,
    Touchdown,
    Jump,
    GearGrinding,
    MissedGear,
    WheelRumble,
    SpeedCurving,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplayGearMode {
    #[default]
    Always,
    Engage,
    Disengage,
}

impl From<ReplayGearMode> for GearMode {
    fn from(value: ReplayGearMode) -> Self {
        match value {
            ReplayGearMode::Always => Self::Always,
            ReplayGearMode::Engage => Self::Engage,
            ReplayGearMode::Disengage => Self::Disengage,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EffectMix {
    pub effect: Effect,
    #[serde(default = "default_gain")]
    pub gain: f32,
    #[serde(default)]
    pub mute: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default)]
    pub priority: u8,
    pub group: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GroupMix {
    pub name: String,
    #[serde(default = "default_gain")]
    pub gain: f32,
    #[serde(default)]
    pub mute: bool,
    #[serde(default)]
    pub solo: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Ducking {
    pub attenuation: f32,
    #[serde(default)]
    pub threshold: f64,
}

impl Effect {
    // Keep older replays unchanged; newly introduced effects require explicit routes.
    const DEFAULTS: [Self; 5] = [
        Self::Abs,
        Self::Suspension,
        Self::Road,
        Self::Engine,
        Self::Gear,
    ];

    fn index(self) -> usize {
        match self {
            Self::Abs => ABS_INDEX,
            Self::Suspension => SUSPENSION_INDEX,
            Self::Road => ROAD_INDEX,
            Self::Engine => ENGINE_INDEX,
            Self::Gear => GEAR_INDEX,
            Self::WheelSpin => WHEEL_SPIN_INDEX,
            Self::WheelLock => WHEEL_LOCK_INDEX,
            Self::WheelSpinLock => WHEEL_SPIN_LOCK_INDEX,
            Self::TractionLoss => TRACTION_LOSS_INDEX,
            Self::TractionControl => TRACTION_CONTROL_INDEX,
            Self::Speed => SPEED_INDEX,
            Self::LateralG => LATERAL_G_INDEX,
            Self::LongitudinalG => LONGITUDINAL_G_INDEX,
            Self::Impact => IMPACT_INDEX,
            Self::WingLoad => WING_LOAD_INDEX,
            Self::Touchdown => TOUCHDOWN_INDEX,
            Self::Jump => JUMP_INDEX,
            Self::GearGrinding => GEAR_GRINDING_INDEX,
            Self::MissedGear => MISSED_GEAR_INDEX,
            Self::WheelRumble => WHEEL_RUMBLE_INDEX,
            Self::SpeedCurving => SPEED_CURVING_INDEX,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Location {
    #[default]
    All,
    FrontLeft,
    FrontRight,
    RearLeft,
    RearRight,
    Left,
    Right,
    Front,
    Rear,
}

impl Location {
    fn index(self) -> usize {
        match self {
            Self::All => ALL_LOCATION,
            Self::FrontLeft => CORNER_OFFSET + TyreId::FrontLeft as usize,
            Self::FrontRight => CORNER_OFFSET + TyreId::FrontRight as usize,
            Self::RearLeft => CORNER_OFFSET + TyreId::RearLeft as usize,
            Self::RearRight => CORNER_OFFSET + TyreId::RearRight as usize,
            Self::Left => LEFT_LOCATION,
            Self::Right => RIGHT_LOCATION,
            Self::Front => FRONT_LOCATION,
            Self::Rear => REAR_LOCATION,
        }
    }

    fn supports(self, effect: Effect) -> bool {
        match self {
            Self::All => true,
            Self::Left | Self::Right => matches!(
                effect,
                Effect::TractionLoss | Effect::LateralG | Effect::SpeedCurving
            ),
            Self::Front | Self::Rear => matches!(effect, Effect::LongitudinalG | Effect::Jump),
            Self::FrontLeft | Self::FrontRight | Self::RearLeft | Self::RearRight => matches!(
                effect,
                Effect::Suspension
                    | Effect::WheelSpin
                    | Effect::WheelLock
                    | Effect::WheelSpinLock
                    | Effect::WheelRumble
            ),
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub effect: Effect,
    #[serde(default)]
    pub location: Location,
    pub channel: u16,
    #[serde(default = "default_gain")]
    pub gain: f32,
    #[serde(default)]
    pub mute: bool,
    #[serde(default)]
    pub solo: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplayAbsEnvelope {
    #[default]
    Hold,
    LegacyGate,
}

impl From<ReplayAbsEnvelope> for AbsEnvelope {
    fn from(value: ReplayAbsEnvelope) -> Self {
        match value {
            ReplayAbsEnvelope::Hold => Self::Hold,
            ReplayAbsEnvelope::LegacyGate => Self::LegacyGate,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplayAbsSource {
    #[default]
    Auto,
    GameFlag,
    Inferred,
}

impl From<ReplayAbsSource> for AbsSource {
    fn from(value: ReplayAbsSource) -> Self {
        match value {
            ReplayAbsSource::Auto => Self::Auto,
            ReplayAbsSource::GameFlag => Self::GameFlag,
            ReplayAbsSource::Inferred => Self::Inferred,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub time_ms: u64,
    #[serde(default = "default_valid")]
    pub valid: bool,
    pub speed_kmh: Option<u32>,
    pub rpm: Option<u32>,
    pub max_rpm: Option<u32>,
    pub gear: Option<u32>,
    pub local_y_velocity: Option<f64>,
    pub local_x_velocity: Option<f64>,
    pub local_z_velocity: Option<f64>,
    pub airborne: Option<bool>,
    pub brake: Option<f64>,
    pub gas: Option<f64>,
    pub abs: Option<f64>,
    pub tc_active: Option<f64>,
    pub wheel_slip: Option<[f64; WHEEL_COUNT]>,
    pub wheel_speed: Option<[f64; WHEEL_COUNT]>,
    pub suspension_velocity: Option<[f64; WHEEL_COUNT]>,
    pub roll: Option<f64>,
    /// Signed lateral acceleration in g; positive is routed to the right.
    pub lateral_g: Option<f64>,
    /// Signed longitudinal acceleration in g; positive is routed to the front.
    pub longitudinal_g: Option<f64>,
    /// Signed yaw rate in degrees per second; speed curving requires it.
    pub yaw_rate: Option<f64>,
    /// Airborne pitch rate; wing load requires it together with roll rate.
    pub pitch_rate: Option<f64>,
    /// Airborne roll rate; wing load requires it together with pitch rate.
    pub roll_rate: Option<f64>,
    /// Wheels in contact with the ground; touchdown pulses on an increase.
    pub ground_contacts: Option<u32>,
    /// Landing impact force at the front axle.
    pub landing_force_front: Option<f64>,
    /// Landing impact force at the rear axle.
    pub landing_force_rear: Option<f64>,
    /// Gear-grinding signal; a positive value means active grinding.
    pub gear_grinding: Option<f64>,
    /// Clutch position in percent; missed gear requires it below 20.
    pub clutch: Option<f64>,
    /// Runtime gear-button engagement state; missed gear requires it set.
    pub gear_engaged: Option<bool>,
    /// Per-wheel road-rumble signal; positive values feed the wheel-rumble effect.
    pub wheel_rumble: Option<[f64; WHEEL_COUNT]>,
    /// Per-wheel kerb contact; separates rumble strips from grass.
    pub wheels_on_kerbs: Option<[bool; WHEEL_COUNT]>,
}

fn default_valid() -> bool {
    true
}

fn default_seed() -> u64 {
    DEFAULT_SEED
}

fn default_gear_debounce_ms() -> u64 {
    GearSettings::default().debounce.as_millis() as u64
}

fn default_channels() -> u16 {
    DEFAULT_CHANNELS
}

fn default_gain() -> f32 {
    1.0
}

fn valid_gain(value: f32) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}

impl Replay {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.end_ms == 0 || self.end_ms > MAX_DURATION_MS {
            return Err("end_ms must be between 1 and 600000");
        }
        if self.gear_debounce_ms > MAX_GEAR_DEBOUNCE_MS {
            return Err("gear_debounce_ms must not exceed 60000");
        }
        if !self.road_grain.is_finite() || !(0.0..=1.0).contains(&self.road_grain) {
            return Err("road_grain must be between 0 and 1");
        }
        if !SpeedSettings::from(self.speed).valid() {
            return Err("speed requires a finite nonnegative minimum, greater maximum, and frequency in (0, 20000]");
        }
        if !GForceSettings::from(self.lateral_g).valid() {
            return Err(
                "lateral_g requires positive finite full_scale_g and frequency in (0, 20000]",
            );
        }
        if !GForceSettings::from(self.longitudinal_g).valid() {
            return Err(
                "longitudinal_g requires positive finite full_scale_g and frequency in (0, 20000]",
            );
        }
        if !ImpactSettings::from(self.impact).valid() {
            return Err("impact requires finite nonnegative threshold, greater full scale, and frequency in (0, 20000]");
        }
        if !WingLoadSettings::from(self.wing_load).valid() {
            return Err(
                "wing_load requires finite sensitivity in 0..=100 and frequency in (0, 20000]",
            );
        }
        if !TouchdownSettings::from(self.touchdown).valid() {
            return Err("touchdown requires frequency in (0, 20000]");
        }
        if !JumpSettings::from(self.jump).valid() {
            return Err(
                "jump requires positive finite full_scale_force and frequency in (0, 20000]",
            );
        }
        if !GearGrindingSettings::from(self.gear_grinding).valid() {
            return Err("gear_grinding requires frequency in (0, 20000]");
        }
        if !MissedGearSettings::from(self.missed_gear).valid() {
            return Err("missed_gear requires frequency in (0, 20000]");
        }
        if !WheelRumbleSettings::from(self.wheel_rumble).valid() {
            return Err("wheel_rumble requires positive finite max_effect_speed, nonnegative finite ramp_down_delay, ramp_down_to and localization in 0..=100, and frequency in (0, 20000]");
        }
        if !SpeedCurvingSettings::from(self.speed_curving).valid() {
            return Err("speed_curving requires finite low_speed and high_speed >= 0, max_speed_percent and curvature in 0..=100, and frequency in (0, 20000]");
        }
        if wav_layout(self.channels).is_none() {
            return Err("channels must be 1, 2, 4, 6, or 8");
        }
        if !valid_gain(self.ceiling) {
            return Err("ceiling must be between 0 and 1");
        }
        if !valid_gain(self.global_gain) || !valid_gain(self.profile_gain) {
            return Err("global_gain and profile_gain must be between 0 and 1");
        }
        if self.channel_trims.as_ref().is_some_and(|trims| {
            trims.len() != usize::from(self.channels)
                || trims.iter().any(|trim| !trim.is_finite() || *trim < 0.0)
        }) {
            return Err("channel_trims requires one finite nonnegative value per channel");
        }
        self.shaping.compile()?;
        self.shaping.traction_loss.compile()?;
        self.shaping.traction_control.compile()?;
        self.shaping.speed.compile()?;
        self.shaping.lateral_g.compile()?;
        self.shaping.longitudinal_g.compile()?;
        self.shaping.impact.compile()?;
        self.shaping.wing_load.compile()?;
        self.shaping.touchdown.compile()?;
        self.shaping.jump.compile()?;
        self.shaping.gear_grinding.compile()?;
        self.shaping.missed_gear.compile()?;
        self.shaping.wheel_rumble.compile()?;
        self.shaping.speed_curving.compile()?;
        if self.routes.as_ref().is_some_and(|routes| {
            routes.iter().any(|route| {
                route.channel >= self.channels
                    || !valid_gain(route.gain)
                    || !route.location.supports(route.effect)
            })
        }) {
            return Err("routes require a valid channel, gain, and effect location");
        }
        self.compile_mixer()?;
        if self.frames.is_empty() || self.frames[0].time_ms != 0 {
            return Err("the first frame must start at time_ms 0");
        }
        if self.frames.iter().any(|frame| frame.time_ms >= self.end_ms)
            || self
                .frames
                .windows(2)
                .any(|pair| pair[0].time_ms >= pair[1].time_ms)
        {
            return Err("frame times must increase strictly and precede end_ms");
        }
        Ok(())
    }

    /// Learns from each valid recorded frame once, never from repeated render ticks.
    pub fn learn(&self, calibration: &mut Calibration) -> Result<usize, &'static str> {
        self.validate()?;
        if calibration.frozen {
            return Err("calibration is frozen");
        }
        let mut count = 0;
        for frame in self.frames.iter().filter(|frame| frame.valid) {
            calibration.observe(&CalibrationSample {
                wheel_speed: frame
                    .wheel_speed
                    .map(|values| values.map(Some))
                    .unwrap_or_default(),
                slip: frame
                    .wheel_slip
                    .map(|values| values.map(Some))
                    .unwrap_or_default(),
                suspension: frame
                    .suspension_velocity
                    .map(|values| values.map(Some))
                    .unwrap_or_default(),
                rpm: frame.rpm.map(f64::from),
                roll: frame.roll,
            });
            count += 1;
        }
        Ok(count)
    }

    fn compile_mixer(&self) -> Result<MixMatrix, &'static str> {
        for (index, group) in self.groups.iter().enumerate() {
            if group.name.trim().is_empty()
                || !valid_gain(group.gain)
                || self.groups[..index]
                    .iter()
                    .any(|other| other.name == group.name)
            {
                return Err("groups require unique nonempty names and gain between 0 and 1");
            }
        }
        for (index, effect) in self.effects.iter().enumerate() {
            if !valid_gain(effect.gain)
                || self.effects[..index]
                    .iter()
                    .any(|other| other.effect == effect.effect)
                || effect
                    .group
                    .as_ref()
                    .is_some_and(|name| !self.groups.iter().any(|group| &group.name == name))
            {
                return Err("effects require unique names, valid gain, and an existing group");
            }
        }
        if self.ducking.is_some_and(|ducking| {
            !valid_gain(ducking.attenuation)
                || !ducking.threshold.is_finite()
                || !(0.0..=1.0).contains(&ducking.threshold)
        }) {
            return Err("ducking attenuation and threshold must be between 0 and 1");
        }
        let defaults = default_routes(self.channels);
        let routes = self.routes.as_ref().unwrap_or(&defaults);
        let solo = routes.iter().any(|route| {
            let (effect, group) = self.effect_and_group(route.effect);
            route_enabled(route, effect, group, false)
                && (route.solo
                    || effect.is_some_and(|effect| effect.solo)
                    || group.is_some_and(|group| group.solo))
        });
        let mut matrix = MixMatrix {
            gains: [[[0.0; MAX_CHANNELS]; LOCATION_COUNT]; EFFECT_COUNT],
            priorities: [0; EFFECT_COUNT],
            ducking: self.ducking,
        };
        for route in routes {
            let (effect, group) = self.effect_and_group(route.effect);
            if !route_enabled(route, effect, group, solo) {
                continue;
            }
            let effect_gain = effect.map_or(1.0, |setting| setting.gain);
            let group_gain = group.map_or(1.0, |setting| setting.gain);
            matrix.gains[route.effect.index()][route.location.index()]
                [usize::from(route.channel)] += route.gain * effect_gain * group_gain;
            matrix.priorities[route.effect.index()] = effect.map_or(0, |setting| setting.priority);
        }
        Ok(matrix)
    }

    fn effect_and_group(&self, effect: Effect) -> (Option<&EffectMix>, Option<&GroupMix>) {
        let effect = self.effects.iter().find(|setting| setting.effect == effect);
        let group = effect
            .and_then(|setting| setting.group.as_ref())
            .and_then(|name| self.groups.iter().find(|group| &group.name == name));
        (effect, group)
    }
}

struct MixMatrix {
    gains: [[[f32; MAX_CHANNELS]; LOCATION_COUNT]; EFFECT_COUNT],
    priorities: [u8; EFFECT_COUNT],
    ducking: Option<Ducking>,
}

fn default_routes(channels: u16) -> Vec<Route> {
    Effect::DEFAULTS
        .into_iter()
        .flat_map(|effect| {
            (0..channels).map(move |channel| Route {
                effect,
                location: Location::All,
                channel,
                gain: 1.0,
                mute: false,
                solo: false,
            })
        })
        .collect()
}

fn route_enabled(
    route: &Route,
    effect: Option<&EffectMix>,
    group: Option<&GroupMix>,
    solo: bool,
) -> bool {
    if route.mute
        || effect.is_some_and(|effect| effect.mute)
        || group.is_some_and(|group| group.mute)
    {
        return false;
    }
    !solo
        || route.solo
        || effect.is_some_and(|effect| effect.solo)
        || group.is_some_and(|group| group.solo)
}

impl Frame {
    pub fn telemetry(&self) -> Telemetry {
        let mut frame = Telemetry::new();
        frame.set_velocity(self.speed_kmh.unwrap_or_default());
        frame.set_rpms(self.rpm.unwrap_or_default());
        frame.set_maxrpm(self.max_rpm.unwrap_or_default());
        frame.set_gear(self.gear.unwrap_or_default());
        frame.set_y_velocity(self.local_y_velocity.unwrap_or_default());
        frame.set_z_velocity(self.local_z_velocity.unwrap_or_default());
        frame.set_brake(self.brake.unwrap_or_default());
        frame.set_gas(self.gas.unwrap_or_default());
        frame.set_abs(self.abs.unwrap_or_default());
        for (index, slip) in self.wheel_slip.unwrap_or_default().into_iter().enumerate() {
            frame.set_tyre_slip(index, slip);
        }
        for (index, velocity) in self
            .suspension_velocity
            .unwrap_or_default()
            .into_iter()
            .enumerate()
        {
            frame.set_susp_velocity(index, velocity);
        }
        frame
    }

    fn capabilities(
        &self,
        verified_abs_flag: bool,
        calibration: Option<&Calibration>,
    ) -> Capabilities {
        let calibrated_rpm = calibration.is_some_and(|calibration| {
            calibration.rpm.peak > 0.0 && calibration.rpm.peak.is_finite()
        });
        Capabilities {
            speed: self.speed_kmh.is_some(),
            engine_rpm: self.rpm.is_some() && (self.max_rpm.is_some() || calibrated_rpm),
            gear: self.gear.is_some(),
            abs_flag: self.abs.is_some(),
            verified_abs_flag,
            wheel_slip: self.wheel_slip.is_some()
                && self.brake.is_some()
                && self.local_y_velocity.is_some()
                && self.local_z_velocity.is_some(),
            suspension_velocity: self.suspension_velocity.is_some(),
            wheel_spin: self.speed_kmh.is_some()
                && self.wheel_slip.is_some()
                && self.gas.is_some()
                && self.local_y_velocity.is_some()
                && self.local_z_velocity.is_some(),
            wheel_lock: self.speed_kmh.is_some()
                && self.wheel_slip.is_some()
                && self.brake.is_some()
                && self.local_y_velocity.is_some()
                && self.local_z_velocity.is_some(),
        }
    }
}

/// Renders signed 16-bit WAV and returns quantized PCM peaks per output channel.
pub fn render(replay: &Replay, output: &mut impl Write) -> io::Result<Vec<f32>> {
    render_with_calibration(replay, output, None)
}

pub fn render_with_calibration(
    replay: &Replay,
    output: &mut impl Write,
    calibration: Option<&Calibration>,
) -> io::Result<Vec<f32>> {
    render_with_trace(replay, output, calibration, None)
}

/// Optionally write one JSON diagnostic record per replay interval.
pub fn render_with_trace(
    replay: &Replay,
    output: &mut impl Write,
    calibration: Option<&Calibration>,
    mut trace: Option<&mut dyn Write>,
) -> io::Result<Vec<f32>> {
    replay
        .validate()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let shapes = replay
        .shaping
        .compile()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let traction_shape = replay
        .shaping
        .traction_loss
        .compile()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let tc_shape = replay
        .shaping
        .traction_control
        .compile()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let speed_shape = replay
        .shaping
        .speed
        .compile()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let g_shape = replay
        .shaping
        .lateral_g
        .compile()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let longitudinal_g_shape = replay
        .shaping
        .longitudinal_g
        .compile()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let impact_shape = replay
        .shaping
        .impact
        .compile()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let wing_load_shape = replay
        .shaping
        .wing_load
        .compile()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let touchdown_shape = replay
        .shaping
        .touchdown
        .compile()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let jump_shape = replay
        .shaping
        .jump
        .compile()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let gear_grinding_shape = replay
        .shaping
        .gear_grinding
        .compile()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let missed_gear_shape = replay
        .shaping
        .missed_gear
        .compile()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let wheel_rumble_shape = replay
        .shaping
        .wheel_rumble
        .compile()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let speed_curving_shape = replay
        .shaping
        .speed_curving
        .compile()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let mut bus = replay
        .compile_bus()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    write_header(output, replay.end_ms, replay.channels)?;
    let gear_settings = GearSettings {
        mode: replay.gear_mode.into(),
        debounce: Duration::from_millis(replay.gear_debounce_ms),
    };
    let mut engine = ReferenceEngine::with_settings(
        replay.abs_source.into(),
        replay.abs_envelope.into(),
        gear_settings,
        shapes,
    );
    let mut tc = TractionControl::default();
    let mut impact = Impact::default();
    let mut touchdown = Touchdown::default();
    let mut jump = Jump::default();
    let mut wheel_rumble = WheelRumble::default();
    let mut speed_curving = SpeedCurving::default();
    let mut index = 0;
    let mut time = 0;
    let mut peaks = vec![0.0_f32; usize::from(replay.channels)];
    while time < replay.end_ms {
        while index + 1 < replay.frames.len() && replay.frames[index + 1].time_ms <= time {
            index += 1;
        }
        let source = &replay.frames[index];
        let next_frame = replay
            .frames
            .get(index + 1)
            .map_or(replay.end_ms, |frame| frame.time_ms);
        let expiry = source.time_ms + MAX_FRAME_AGE_MS;
        let mut end = (time + TICK_MS).min(next_frame).min(replay.end_ms);
        if time < expiry {
            end = end.min(expiry);
        }
        let now = Duration::from_millis(time);
        let fresh = source.valid && time - source.time_ms < MAX_FRAME_AGE_MS;
        let commands = if time == source.time_ms {
            let mut frame = source.telemetry();
            if let Some(calibration) = calibration {
                apply_calibration(&mut frame, source, calibration);
            }
            engine.update(
                now,
                &frame,
                source.capabilities(replay.verified_abs_flag, calibration),
                fresh,
            )
        } else {
            engine.advance(now, fresh)
        };
        let traction = traction_loss(
            TractionLossInput {
                lateral: source.local_x_velocity.filter(|_| fresh),
                forward: source.local_y_velocity.filter(|_| fresh),
                speed_kmh: source.speed_kmh.filter(|_| fresh).map(f64::from),
                airborne: source.airborne.filter(|_| fresh),
            },
            traction_shape,
        );
        let tc_output = if time == source.time_ms {
            tc.update(
                now,
                source.speed_kmh.map(f64::from),
                source.tc_active,
                fresh,
                tc_shape,
            )
        } else {
            tc.advance(now, fresh)
        };
        let speed_output = speed(
            source.speed_kmh.filter(|_| fresh).map(f64::from),
            replay.speed.into(),
            speed_shape,
        );
        let g_output = signed_g_force(
            source.lateral_g.filter(|_| fresh),
            replay.lateral_g.into(),
            g_shape,
        );
        let longitudinal_g_output = signed_g_force(
            source.longitudinal_g.filter(|_| fresh),
            replay.longitudinal_g.into(),
            longitudinal_g_shape,
        );
        let impact_output = if time == source.time_ms {
            impact.update(
                now,
                [
                    source.local_x_velocity,
                    source.local_y_velocity,
                    source.local_z_velocity,
                ],
                fresh,
                replay.impact.into(),
                impact_shape,
            )
        } else {
            impact.advance(now, fresh, replay.impact.frequency_hz)
        };
        let wing_load_output = wing_load(
            source.pitch_rate.filter(|_| fresh),
            source.roll_rate.filter(|_| fresh),
            replay.wing_load.into(),
            wing_load_shape,
        );
        let touchdown_output = if time == source.time_ms {
            touchdown.update(
                now,
                source.ground_contacts,
                fresh,
                replay.touchdown.into(),
                touchdown_shape,
            )
        } else {
            touchdown.advance(now, fresh, replay.touchdown.frequency_hz)
        };
        let jump_output = if time == source.time_ms {
            jump.update(
                now,
                source.landing_force_front,
                source.landing_force_rear,
                fresh,
                replay.jump.into(),
                jump_shape,
            )
        } else {
            jump.advance(now, fresh, replay.jump.into(), jump_shape)
        };
        let gear_grinding_output = gear_grinding(
            source.gear_grinding.filter(|_| fresh),
            source.rpm.filter(|_| fresh),
            source.max_rpm.filter(|_| fresh),
            replay.gear_grinding.into(),
            gear_grinding_shape,
        );
        let missed_gear_output = missed_gear(
            MissedGearInput {
                gear: source.gear.filter(|_| fresh),
                clutch: source.clutch.filter(|_| fresh),
                gear_engaged: source.gear_engaged.filter(|_| fresh),
                rpm: source.rpm.filter(|_| fresh),
                max_rpm: source.max_rpm.filter(|_| fresh),
            },
            replay.missed_gear.into(),
            missed_gear_shape,
        );
        let wheel_rumble_output = if time == source.time_ms {
            wheel_rumble.update(
                now,
                WheelRumbleInput {
                    speed_kmh: source.speed_kmh.filter(|_| fresh).map(f64::from),
                    wheel_rumble: source.wheel_rumble.filter(|_| fresh),
                    wheels_on_kerbs: source.wheels_on_kerbs.filter(|_| fresh),
                },
                fresh,
                replay.wheel_rumble.into(),
                wheel_rumble_shape,
            )
        } else {
            wheel_rumble.advance(now, fresh, replay.wheel_rumble.into(), wheel_rumble_shape)
        };
        let speed_curving_output = if time == source.time_ms {
            speed_curving.update(
                now,
                SpeedCurvingInput {
                    speed_kmh: source.speed_kmh.filter(|_| fresh).map(f64::from),
                    yaw_rate: source.yaw_rate.filter(|_| fresh),
                },
                fresh,
                replay.speed_curving.into(),
                speed_curving_shape,
            )
        } else {
            speed_curving.advance(now, fresh)
        };
        let extras = ExtraOutputs {
            traction: &traction,
            tc: &tc_output,
            speed: &speed_output,
            g_force: &g_output,
            longitudinal_g: &longitudinal_g_output,
            impact: &impact_output,
            wing_load: &wing_load_output,
            touchdown: &touchdown_output,
            jump: &jump_output,
            gear_grinding: &gear_grinding_output,
            missed_gear: &missed_gear_output,
            wheel_rumble: &wheel_rumble_output,
            speed_curving: &speed_curving_output,
        };
        if let Some(writer) = trace.as_deref_mut() {
            write_trace(writer, replay, time, fresh, commands, &extras)?;
        }
        let tones = positioned_commands(commands, &extras);
        let frame_count = ((end - time) * u64::from(SAMPLE_RATE) / MS_PER_SECOND) as usize;
        bus.render_frames(output, tones, frame_count, &mut peaks)?;
        time = end;
    }
    Ok(peaks)
}

struct ExtraOutputs<'a> {
    traction: &'a TractionLossOutput,
    tc: &'a TractionControlOutput,
    speed: &'a SpeedOutput,
    g_force: &'a DirectionalOutput,
    longitudinal_g: &'a DirectionalOutput,
    impact: &'a ImpactOutput,
    wing_load: &'a WingLoadOutput,
    touchdown: &'a TouchdownOutput,
    jump: &'a JumpOutput,
    gear_grinding: &'a GearGrindingOutput,
    missed_gear: &'a MissedGearOutput,
    wheel_rumble: &'a WheelRumbleOutput,
    speed_curving: &'a SpeedCurvingOutput,
}

fn positioned_commands(
    commands: ReferenceCommands,
    extras: &ExtraOutputs<'_>,
) -> [[ToneCommand; LOCATION_COUNT]; EFFECT_COUNT] {
    let mut positioned = [[ToneCommand::default(); LOCATION_COUNT]; EFFECT_COUNT];
    positioned[ABS_INDEX][ALL_LOCATION] = commands.abs;
    positioned[SUSPENSION_INDEX][ALL_LOCATION] = commands.suspension;
    positioned[ROAD_INDEX][ALL_LOCATION] = commands.road;
    positioned[ENGINE_INDEX][ALL_LOCATION] = commands.engine;
    positioned[GEAR_INDEX][ALL_LOCATION] = commands.gear;
    positioned[WHEEL_SPIN_INDEX][ALL_LOCATION] = commands.wheel_spin;
    positioned[WHEEL_LOCK_INDEX][ALL_LOCATION] = commands.wheel_lock;
    positioned[WHEEL_SPIN_LOCK_INDEX][ALL_LOCATION] = commands.wheel_spin_lock;
    positioned[SUSPENSION_INDEX][CORNER_OFFSET..LEFT_LOCATION]
        .copy_from_slice(&commands.suspension_corners);
    positioned[WHEEL_SPIN_INDEX][CORNER_OFFSET..LEFT_LOCATION]
        .copy_from_slice(&commands.wheel_spin_corners);
    positioned[WHEEL_LOCK_INDEX][CORNER_OFFSET..LEFT_LOCATION]
        .copy_from_slice(&commands.wheel_lock_corners);
    positioned[WHEEL_SPIN_LOCK_INDEX][CORNER_OFFSET..LEFT_LOCATION]
        .copy_from_slice(&commands.wheel_spin_lock_corners);
    positioned[TRACTION_LOSS_INDEX][ALL_LOCATION] = extras.traction.aggregate.command;
    positioned[TRACTION_LOSS_INDEX][LEFT_LOCATION] = extras.traction.left.command;
    positioned[TRACTION_LOSS_INDEX][RIGHT_LOCATION] = extras.traction.right.command;
    positioned[TRACTION_CONTROL_INDEX][ALL_LOCATION] = extras.tc.command;
    positioned[SPEED_INDEX][ALL_LOCATION] = extras.speed.command;
    positioned[LATERAL_G_INDEX][ALL_LOCATION] = extras.g_force.aggregate.command;
    positioned[LATERAL_G_INDEX][LEFT_LOCATION] = extras.g_force.left.command;
    positioned[LATERAL_G_INDEX][RIGHT_LOCATION] = extras.g_force.right.command;
    positioned[LONGITUDINAL_G_INDEX][ALL_LOCATION] = extras.longitudinal_g.aggregate.command;
    positioned[LONGITUDINAL_G_INDEX][FRONT_LOCATION] = extras.longitudinal_g.right.command;
    positioned[LONGITUDINAL_G_INDEX][REAR_LOCATION] = extras.longitudinal_g.left.command;
    positioned[IMPACT_INDEX][ALL_LOCATION] = extras.impact.command;
    positioned[WING_LOAD_INDEX][ALL_LOCATION] = extras.wing_load.command;
    positioned[TOUCHDOWN_INDEX][ALL_LOCATION] = extras.touchdown.command;
    positioned[JUMP_INDEX][ALL_LOCATION] = extras.jump.aggregate.command;
    positioned[JUMP_INDEX][FRONT_LOCATION] = extras.jump.front.command;
    positioned[JUMP_INDEX][REAR_LOCATION] = extras.jump.rear.command;
    positioned[GEAR_GRINDING_INDEX][ALL_LOCATION] = extras.gear_grinding.command;
    positioned[MISSED_GEAR_INDEX][ALL_LOCATION] = extras.missed_gear.command;
    positioned[WHEEL_RUMBLE_INDEX][ALL_LOCATION] = extras.wheel_rumble.aggregate.command;
    for (index, corner) in extras.wheel_rumble.corners.iter().enumerate() {
        positioned[WHEEL_RUMBLE_INDEX][CORNER_OFFSET + index] = corner.command;
    }
    // The reference Right instance negates the yaw rate; every other
    // placement keeps the normal sign.
    positioned[SPEED_CURVING_INDEX][ALL_LOCATION] = extras.speed_curving.aggregate.command;
    positioned[SPEED_CURVING_INDEX][LEFT_LOCATION] = extras.speed_curving.aggregate.command;
    positioned[SPEED_CURVING_INDEX][RIGHT_LOCATION] = extras.speed_curving.right.command;
    positioned
}

#[derive(Serialize)]
struct TraceEffect {
    raw: Option<f64>,
    shaped: Option<f64>,
    post_envelope: Option<f64>,
    frequency_hz: f64,
    command_level: f64,
}

impl TraceEffect {
    fn new(levels: EffectLevels, command: ToneCommand) -> Self {
        Self {
            raw: levels.raw,
            shaped: levels.shaped,
            post_envelope: levels.envelope,
            frequency_hz: command.frequency_hz,
            command_level: command.level,
        }
    }
}

#[derive(Serialize)]
struct TraceRecord<'a> {
    schema_version: u32,
    time_ms: u64,
    fresh: bool,
    abs_source: &'static str,
    abs: TraceEffect,
    suspension: TraceEffect,
    suspension_corners: [TraceEffect; WHEEL_COUNT],
    road: TraceEffect,
    engine: TraceEffect,
    gear: TraceEffect,
    wheel_spin: TraceEffect,
    wheel_spin_corners: [TraceEffect; WHEEL_COUNT],
    wheel_lock: TraceEffect,
    wheel_lock_corners: [TraceEffect; WHEEL_COUNT],
    wheel_spin_lock: TraceEffect,
    wheel_spin_lock_corners: [TraceEffect; WHEEL_COUNT],
    traction_loss: TraceEffect,
    traction_loss_left: TraceEffect,
    traction_loss_right: TraceEffect,
    traction_control: TraceEffect,
    speed: TraceEffect,
    lateral_g: TraceEffect,
    lateral_g_left: TraceEffect,
    lateral_g_right: TraceEffect,
    longitudinal_g: TraceEffect,
    longitudinal_g_front: TraceEffect,
    longitudinal_g_rear: TraceEffect,
    impact: TraceEffect,
    wing_load: TraceEffect,
    touchdown: TraceEffect,
    jump: TraceEffect,
    jump_front: TraceEffect,
    jump_rear: TraceEffect,
    gear_grinding: TraceEffect,
    missed_gear: TraceEffect,
    wheel_rumble: TraceEffect,
    wheel_rumble_corners: [TraceEffect; WHEEL_COUNT],
    speed_curving: TraceEffect,
    speed_curving_right: TraceEffect,
    channels: u16,
    routes: &'a Option<Vec<Route>>,
    effects: &'a [EffectMix],
    groups: &'a [GroupMix],
    ducking: Option<Ducking>,
    profile_gain: f32,
    global_gain: f32,
    channel_trims: &'a Option<Vec<f32>>,
    ceiling: f32,
}

fn write_trace(
    writer: &mut dyn Write,
    replay: &Replay,
    time_ms: u64,
    fresh: bool,
    commands: ReferenceCommands,
    extras: &ExtraOutputs<'_>,
) -> io::Result<()> {
    let abs_source = match commands.abs_source {
        TriggerSource::GameFlag => "game_flag",
        TriggerSource::Inferred => "inferred",
        TriggerSource::Unavailable => "unavailable",
    };
    let record = TraceRecord {
        schema_version: TRACE_SCHEMA_VERSION,
        time_ms,
        fresh,
        abs_source,
        abs: TraceEffect::new(commands.levels.abs, commands.abs),
        suspension: TraceEffect::new(commands.levels.suspension, commands.suspension),
        suspension_corners: std::array::from_fn(|index| {
            TraceEffect::new(
                commands.levels.suspension_corners[index],
                commands.suspension_corners[index],
            )
        }),
        road: TraceEffect::new(commands.levels.road, commands.road),
        engine: TraceEffect::new(commands.levels.engine, commands.engine),
        gear: TraceEffect::new(commands.levels.gear, commands.gear),
        wheel_spin: TraceEffect::new(commands.levels.wheel_spin, commands.wheel_spin),
        wheel_spin_corners: std::array::from_fn(|index| {
            TraceEffect::new(
                commands.levels.wheel_spin_corners[index],
                commands.wheel_spin_corners[index],
            )
        }),
        wheel_lock: TraceEffect::new(commands.levels.wheel_lock, commands.wheel_lock),
        wheel_lock_corners: std::array::from_fn(|index| {
            TraceEffect::new(
                commands.levels.wheel_lock_corners[index],
                commands.wheel_lock_corners[index],
            )
        }),
        wheel_spin_lock: TraceEffect::new(
            commands.levels.wheel_spin_lock,
            commands.wheel_spin_lock,
        ),
        wheel_spin_lock_corners: std::array::from_fn(|index| {
            TraceEffect::new(
                commands.levels.wheel_spin_lock_corners[index],
                commands.wheel_spin_lock_corners[index],
            )
        }),
        traction_loss: TraceEffect::new(
            extras.traction.aggregate.levels,
            extras.traction.aggregate.command,
        ),
        traction_loss_left: TraceEffect::new(
            extras.traction.left.levels,
            extras.traction.left.command,
        ),
        traction_loss_right: TraceEffect::new(
            extras.traction.right.levels,
            extras.traction.right.command,
        ),
        traction_control: TraceEffect::new(extras.tc.levels, extras.tc.command),
        speed: TraceEffect::new(extras.speed.levels, extras.speed.command),
        lateral_g: TraceEffect::new(
            extras.g_force.aggregate.levels,
            extras.g_force.aggregate.command,
        ),
        lateral_g_left: TraceEffect::new(extras.g_force.left.levels, extras.g_force.left.command),
        lateral_g_right: TraceEffect::new(
            extras.g_force.right.levels,
            extras.g_force.right.command,
        ),
        longitudinal_g: TraceEffect::new(
            extras.longitudinal_g.aggregate.levels,
            extras.longitudinal_g.aggregate.command,
        ),
        longitudinal_g_front: TraceEffect::new(
            extras.longitudinal_g.right.levels,
            extras.longitudinal_g.right.command,
        ),
        longitudinal_g_rear: TraceEffect::new(
            extras.longitudinal_g.left.levels,
            extras.longitudinal_g.left.command,
        ),
        impact: TraceEffect::new(extras.impact.levels, extras.impact.command),
        wing_load: TraceEffect::new(extras.wing_load.levels, extras.wing_load.command),
        touchdown: TraceEffect::new(extras.touchdown.levels, extras.touchdown.command),
        jump: TraceEffect::new(extras.jump.aggregate.levels, extras.jump.aggregate.command),
        jump_front: TraceEffect::new(extras.jump.front.levels, extras.jump.front.command),
        jump_rear: TraceEffect::new(extras.jump.rear.levels, extras.jump.rear.command),
        gear_grinding: TraceEffect::new(extras.gear_grinding.levels, extras.gear_grinding.command),
        missed_gear: TraceEffect::new(extras.missed_gear.levels, extras.missed_gear.command),
        wheel_rumble: TraceEffect::new(
            extras.wheel_rumble.aggregate.levels,
            extras.wheel_rumble.aggregate.command,
        ),
        wheel_rumble_corners: std::array::from_fn(|index| {
            TraceEffect::new(
                extras.wheel_rumble.corners[index].levels,
                extras.wheel_rumble.corners[index].command,
            )
        }),
        speed_curving: TraceEffect::new(
            extras.speed_curving.aggregate.levels,
            extras.speed_curving.aggregate.command,
        ),
        speed_curving_right: TraceEffect::new(
            extras.speed_curving.right.levels,
            extras.speed_curving.right.command,
        ),
        channels: replay.channels,
        routes: &replay.routes,
        effects: &replay.effects,
        groups: &replay.groups,
        ducking: replay.ducking,
        profile_gain: replay.profile_gain,
        global_gain: replay.global_gain,
        channel_trims: &replay.channel_trims,
        ceiling: replay.ceiling,
    };
    serde_json::to_writer(&mut *writer, &record).map_err(io::Error::other)?;
    writer.write_all(b"\n")
}

fn apply_calibration(frame: &mut Telemetry, source: &Frame, calibration: &Calibration) {
    apply_rpm_calibration(frame, calibration);
    if let Some(slip) = source.wheel_slip {
        for (index, value) in slip.into_iter().enumerate() {
            if let Some(normalized) =
                calibration.slip[index].normalize(value, calibration.sensitivity)
            {
                frame.set_tyre_slip(index, normalized.copysign(value));
            }
        }
    }
    if let Some(suspension) = source.suspension_velocity {
        for (index, value) in suspension.into_iter().enumerate() {
            if let Some(normalized) =
                calibration.suspension[index].normalize(value, calibration.sensitivity)
            {
                frame.set_susp_velocity(
                    index,
                    (normalized * SUSPENSION_CALIBRATED_MAX).copysign(value),
                );
            }
        }
    }
}

fn apply_rpm_calibration(frame: &mut Telemetry, calibration: &Calibration) {
    if calibration.rpm.peak <= 0.0 || !calibration.rpm.peak.is_finite() {
        return;
    }
    if calibration.sensitivity <= 0.0 || !calibration.sensitivity.is_finite() {
        frame.set_rpms(0);
        return;
    }
    let max_rpm = (calibration.rpm.peak / calibration.sensitivity)
        .round()
        .clamp(1.0, f64::from(u32::MAX));
    frame.set_maxrpm(max_rpm as u32);
}

/// Stateful renderer for one independently routed output bus.
pub(crate) struct MixBus {
    oscillators: [[OfflineTone; LOCATION_COUNT]; EFFECT_COUNT],
    mixer: MixMatrix,
    channels: usize,
    grain: f64,
    profile_gain: f32,
    global_gain: f32,
    channel_trims: [f32; MAX_CHANNELS],
    ceiling: f32,
}

impl MixBus {
    fn new(replay: &Replay, mixer: MixMatrix) -> Self {
        let mut channel_trims = [1.0; MAX_CHANNELS];
        if let Some(trims) = &replay.channel_trims {
            channel_trims[..trims.len()].copy_from_slice(trims);
        }
        Self {
            oscillators: std::array::from_fn(|_| {
                std::array::from_fn(|_| OfflineTone::with_seed(SAMPLE_RATE, replay.seed).unwrap())
            }),
            mixer,
            channels: usize::from(replay.channels),
            grain: replay.road_grain,
            profile_gain: replay.profile_gain,
            global_gain: replay.global_gain,
            channel_trims,
            ceiling: replay.ceiling,
        }
    }

    pub(crate) fn render_frames(
        &mut self,
        output: &mut impl Write,
        commands: [[ToneCommand; LOCATION_COUNT]; EFFECT_COUNT],
        count: usize,
        peaks: &mut [f32],
    ) -> io::Result<()> {
        let channels = self.channels;
        if peaks.len() != channels {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "peak meter channel count does not match the bus",
            ));
        }
        let length = count.checked_mul(channels).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "audio block is too large")
        })?;
        let mixer = &self.mixer;
        let mut mixed = vec![0.0_f32; length];
        let mut samples = vec![0.0_f32; count];
        let priorities = active_priorities(commands, mixer, channels);
        for (index, (voices, effect_commands)) in
            self.oscillators.iter_mut().zip(commands).enumerate()
        {
            let grain = if index == ROAD_INDEX { self.grain } else { 0.0 };
            for (location, (oscillator, command)) in
                voices.iter_mut().zip(effect_commands).enumerate()
            {
                if mixer.gains[index][location][..channels]
                    .iter()
                    .all(|gain| *gain == 0.0)
                {
                    continue;
                }
                oscillator.render_with_grain(command, grain, &mut samples);
                mix_position(
                    &mut mixed,
                    &samples,
                    channels,
                    &mixer.gains[index][location],
                    &priorities,
                    mixer.priorities[index],
                    mixer.ducking,
                );
            }
        }
        let limit = (self.ceiling * PCM_MAX).floor();
        for (index, sample) in mixed.into_iter().enumerate() {
            let value = (sample
                * self.profile_gain
                * self.global_gain
                * self.channel_trims[index % channels]
                * PCM_MAX)
                .round()
                .clamp(-limit, limit) as i16;
            let peak = &mut peaks[index % channels];
            *peak = peak.max(f32::from(value).abs() / PCM_MAX);
            output.write_all(&value.to_le_bytes())?;
        }
        Ok(())
    }
}

impl Replay {
    /// Builds an independently stateful bus from validated settings.
    pub(crate) fn compile_bus(&self) -> Result<MixBus, &'static str> {
        self.validate()?;
        Ok(MixBus::new(self, self.compile_mixer()?))
    }
}

fn mix_position(
    mixed: &mut [f32],
    samples: &[f32],
    channels: usize,
    gains: &[f32; MAX_CHANNELS],
    priorities: &[Option<u8>; MAX_CHANNELS],
    effect_priority: u8,
    ducking: Option<Ducking>,
) {
    for (channel, priority) in priorities.iter().enumerate().take(channels) {
        let mut gain = gains[channel];
        if priority.is_some_and(|priority| priority > effect_priority) {
            gain *= ducking.map_or(1.0, |ducking| ducking.attenuation);
        }
        if gain > 0.0 {
            mix_channel(mixed, samples, channels, channel, gain);
        }
    }
}

fn active_priorities(
    commands: [[ToneCommand; LOCATION_COUNT]; EFFECT_COUNT],
    mixer: &MixMatrix,
    channels: usize,
) -> [Option<u8>; MAX_CHANNELS] {
    let mut highest = [None; MAX_CHANNELS];
    let Some(ducking) = mixer.ducking else {
        return highest;
    };
    for (channel, slot) in highest.iter_mut().enumerate().take(channels) {
        *slot = channel_priority(&commands, mixer, channel, ducking.threshold);
    }
    highest
}

fn channel_priority(
    commands: &[[ToneCommand; LOCATION_COUNT]; EFFECT_COUNT],
    mixer: &MixMatrix,
    channel: usize,
    threshold: f64,
) -> Option<u8> {
    let mut highest = None;
    for (index, effect_commands) in commands.iter().enumerate() {
        for (location, command) in effect_commands.iter().enumerate() {
            let level = command.level * f64::from(mixer.gains[index][location][channel]);
            if level > threshold && level > 0.0 {
                highest = Some(highest.map_or(mixer.priorities[index], |previous: u8| {
                    previous.max(mixer.priorities[index])
                }));
            }
        }
    }
    highest
}

fn mix_channel(mixed: &mut [f32], samples: &[f32], channels: usize, channel: usize, gain: f32) {
    for (frame, sample) in mixed.chunks_mut(channels).zip(samples) {
        frame[channel] += sample * gain;
    }
}

#[derive(Clone, Copy)]
enum WavLayout {
    Pcm,
    Extensible(u32),
}

fn wav_layout(channels: u16) -> Option<WavLayout> {
    match channels {
        DEFAULT_CHANNELS | CHANNELS_STEREO => Some(WavLayout::Pcm),
        CHANNELS_QUAD => Some(WavLayout::Extensible(WAV_MASK_QUAD)),
        CHANNELS_SURROUND_51 => Some(WavLayout::Extensible(WAV_MASK_SURROUND_51)),
        CHANNELS_SURROUND_71 => Some(WavLayout::Extensible(WAV_MASK_SURROUND_71)),
        _ => None,
    }
}

fn write_header(output: &mut impl Write, duration_ms: u64, channels: u16) -> io::Result<()> {
    let layout = wav_layout(channels).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "unsupported WAV channel count")
    })?;
    let (header_len, format_len, format_tag) = match layout {
        WavLayout::Pcm => (WAV_HEADER_LEN, WAV_PCM_FORMAT_BYTES, WAV_FORMAT_PCM),
        WavLayout::Extensible(_) => (
            WAV_EXTENSIBLE_HEADER_LEN,
            WAV_EXTENSIBLE_FORMAT_BYTES,
            WAV_FORMAT_EXTENSIBLE,
        ),
    };
    let data_len = (duration_ms * u64::from(SAMPLE_RATE) / MS_PER_SECOND) as u32
        * SAMPLE_BYTES
        * u32::from(channels);
    output.write_all(b"RIFF")?;
    output.write_all(&(header_len - 8 + data_len).to_le_bytes())?;
    output.write_all(b"WAVEfmt ")?;
    output.write_all(&format_len.to_le_bytes())?;
    output.write_all(&format_tag.to_le_bytes())?;
    output.write_all(&channels.to_le_bytes())?;
    output.write_all(&SAMPLE_RATE.to_le_bytes())?;
    output.write_all(&(SAMPLE_RATE * SAMPLE_BYTES * u32::from(channels)).to_le_bytes())?;
    output.write_all(&((SAMPLE_BYTES as u16) * channels).to_le_bytes())?;
    output.write_all(&WAV_BITS.to_le_bytes())?;
    if let WavLayout::Extensible(mask) = layout {
        output.write_all(&WAV_EXTENSION_BYTES.to_le_bytes())?;
        output.write_all(&WAV_BITS.to_le_bytes())?;
        output.write_all(&mask.to_le_bytes())?;
        output.write_all(&WAV_PCM_GUID)?;
    }
    output.write_all(b"data")?;
    output.write_all(&data_len.to_le_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impact_requires_history_and_routes_one_channel_with_bounded_hold() {
        let input = r#"{"end_ms":160,"channels":2,"routes":[{"effect":"impact","channel":1}],"frames":[{"time_ms":0,"local_x_velocity":0,"local_y_velocity":0,"local_z_velocity":0},{"time_ms":20,"local_x_velocity":3,"local_y_velocity":0,"local_z_velocity":0}]}"#;
        let mut replay: Replay = serde_json::from_str(input).unwrap();
        let mut wav = Vec::new();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut wav, None, Some(&mut trace)).unwrap();
        assert_eq!(peaks[0], 0.0);
        assert!(peaks[1] > 0.0);
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| records.iter().find(|row| row["time_ms"] == time).unwrap();
        assert_eq!(at(0)["impact"]["raw"], 0.0);
        assert_eq!(at(20)["impact"]["raw"], 0.5);
        assert_eq!(at(90)["impact"]["post_envelope"], 0.5);
        assert_eq!(at(100)["impact"]["post_envelope"], 0.0);
        assert!(at(120)["impact"]["raw"].is_null());

        replay.routes = None;
        assert!(!Effect::DEFAULTS.contains(&Effect::Impact));
        replay.impact.threshold_mps = replay.impact.full_scale_mps;
        assert!(replay.validate().is_err());
    }

    #[test]
    fn wing_load_reports_levels_and_unavailable_rates() {
        let input = r#"{"end_ms":60,"channels":1,"routes":[{"effect":"wing_load","channel":0}],"frames":[{"time_ms":0,"pitch_rate":37.5,"roll_rate":0},{"time_ms":20,"pitch_rate":0,"roll_rate":0},{"time_ms":40}]}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let mut wav = Vec::new();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut wav, None, Some(&mut trace)).unwrap();
        assert!(peaks[0] > 0.0);
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| records.iter().find(|row| row["time_ms"] == time).unwrap();
        assert_eq!(at(0)["wing_load"]["raw"], 1.0);
        assert_eq!(at(0)["wing_load"]["command_level"], 1.0);
        assert_eq!(at(20)["wing_load"]["raw"], 0.0);
        assert!(at(40)["wing_load"]["raw"].is_null());
        assert!(at(40)["wing_load"]["command_level"] == 0.0);

        let mut replay: Replay =
            serde_json::from_str(r#"{"end_ms":10,"frames":[{"time_ms":0}]}"#).unwrap();
        assert!(!Effect::DEFAULTS.contains(&Effect::WingLoad));
        replay.wing_load.sensitivity = 101.0;
        assert!(replay.validate().is_err());
        replay.wing_load.sensitivity = 50.0;
        replay.wing_load.frequency_hz = 0.0;
        assert!(replay.validate().is_err());
    }

    #[test]
    fn touchdown_pulses_on_contact_increase_with_bounded_hold() {
        let input = r#"{"end_ms":140,"channels":1,"routes":[{"effect":"touchdown","channel":0}],"frames":[{"time_ms":0,"ground_contacts":2},{"time_ms":20,"ground_contacts":4},{"time_ms":110,"ground_contacts":4}]}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let mut wav = Vec::new();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut wav, None, Some(&mut trace)).unwrap();
        assert!(peaks[0] > 0.0);
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| records.iter().find(|row| row["time_ms"] == time).unwrap();
        // The first sample arms silently.
        assert_eq!(at(0)["touchdown"]["raw"], 0.0);
        assert_eq!(at(0)["touchdown"]["post_envelope"], 0.0);
        // The increase pulses at gain 1.0 and holds for 80 ms.
        assert_eq!(at(20)["touchdown"]["raw"], 1.0);
        assert_eq!(at(20)["touchdown"]["post_envelope"], 1.0);
        assert_eq!(at(90)["touchdown"]["post_envelope"], 1.0);
        assert_eq!(at(100)["touchdown"]["post_envelope"], 0.0);
        // A later equal count stays quiet.
        assert_eq!(at(110)["touchdown"]["raw"], 0.0);
        assert_eq!(at(110)["touchdown"]["post_envelope"], 0.0);

        let mut replay: Replay =
            serde_json::from_str(r#"{"end_ms":10,"frames":[{"time_ms":0}]}"#).unwrap();
        assert!(!Effect::DEFAULTS.contains(&Effect::Touchdown));
        replay.touchdown.frequency_hz = f64::NAN;
        assert!(replay.validate().is_err());
    }

    #[test]
    fn jump_holds_front_and_rear_independently() {
        let input = r#"{"end_ms":200,"channels":2,"routes":[{"effect":"jump","location":"front","channel":0},{"effect":"jump","location":"rear","channel":1}],"frames":[{"time_ms":0,"landing_force_front":5.0,"landing_force_rear":2.5},{"time_ms":50,"landing_force_front":0,"landing_force_rear":0},{"time_ms":100,"landing_force_front":0,"landing_force_rear":0},{"time_ms":130,"landing_force_front":0,"landing_force_rear":0},{"time_ms":160,"landing_force_front":0,"landing_force_rear":0},{"time_ms":180,"landing_force_front":0,"landing_force_rear":0}]}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let mut wav = Vec::new();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut wav, None, Some(&mut trace)).unwrap();
        assert!(peaks[0] > 0.0 && peaks[1] > 0.0);
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| records.iter().find(|row| row["time_ms"] == time).unwrap();
        // Full-scale front holds 170 ms at 1.0; half-scale rear holds 125 ms
        // at 0.5; the aggregate is the stronger axle.
        assert_eq!(at(0)["jump_front"]["raw"], 1.0);
        assert_eq!(at(0)["jump_rear"]["raw"], 0.5);
        assert_eq!(at(0)["jump"]["command_level"], 1.0);
        assert_eq!(at(120)["jump_rear"]["post_envelope"], 0.5);
        assert_eq!(at(130)["jump_rear"]["post_envelope"], 0.0);
        assert_eq!(at(130)["jump_front"]["post_envelope"], 1.0);
        assert_eq!(at(180)["jump_front"]["post_envelope"], 0.0);

        let mut replay: Replay =
            serde_json::from_str(r#"{"end_ms":10,"frames":[{"time_ms":0}]}"#).unwrap();
        assert!(!Effect::DEFAULTS.contains(&Effect::Jump));
        replay.jump.full_scale_force = 0.0;
        assert!(replay.validate().is_err());
        replay.jump.full_scale_force = 5.0;
        replay.routes = Some(vec![Route {
            effect: Effect::Jump,
            location: Location::Left,
            channel: 0,
            gain: 1.0,
            mute: false,
            solo: false,
        }]);
        assert!(replay.validate().is_err());
        replay.routes = Some(vec![
            Route {
                effect: Effect::Jump,
                location: Location::Front,
                channel: 0,
                gain: 1.0,
                mute: false,
                solo: false,
            },
            Route {
                effect: Effect::Jump,
                location: Location::Rear,
                channel: 0,
                gain: 1.0,
                mute: false,
                solo: false,
            },
        ]);
        assert!(replay.validate().is_ok());
    }

    #[test]
    fn jump_front_route_does_not_leak_to_the_other_channel() {
        let input = r#"{"end_ms":60,"channels":2,"routes":[{"effect":"jump","location":"front","channel":0}],"frames":[{"time_ms":0,"landing_force_front":5.0,"landing_force_rear":2.5}]}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let mut wav = Vec::new();
        render(&replay, &mut wav).unwrap();
        const BYTES_PER_STEREO_FRAME: usize = 4;
        let (frames, remainder) =
            wav[WAV_HEADER_LEN as usize..].as_chunks::<BYTES_PER_STEREO_FRAME>();
        assert!(remainder.is_empty());
        assert!(frames.iter().any(|frame| frame[..2] != [0, 0]));
        assert!(frames.iter().all(|frame| frame[2..] == [0, 0]));
    }

    #[test]
    fn gear_grinding_reports_levels_and_unavailable_inputs() {
        let input = r#"{"end_ms":40,"channels":1,"routes":[{"effect":"gear_grinding","channel":0}],"frames":[{"time_ms":0,"gear_grinding":1,"rpm":6400,"max_rpm":8000},{"time_ms":20,"gear_grinding":0,"rpm":6400,"max_rpm":8000},{"time_ms":30}]}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let mut wav = Vec::new();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut wav, None, Some(&mut trace)).unwrap();
        assert!(peaks[0] > 0.0);
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| records.iter().find(|row| row["time_ms"] == time).unwrap();
        assert_eq!(at(0)["gear_grinding"]["raw"], 1.0);
        assert_eq!(at(20)["gear_grinding"]["raw"], 0.0);
        assert!(at(30)["gear_grinding"]["raw"].is_null());

        let mut replay: Replay =
            serde_json::from_str(r#"{"end_ms":10,"frames":[{"time_ms":0}]}"#).unwrap();
        assert!(!Effect::DEFAULTS.contains(&Effect::GearGrinding));
        replay.gear_grinding.frequency_hz = 0.0;
        assert!(replay.validate().is_err());
        replay.gear_grinding.frequency_hz = 44.0;
        replay.routes = Some(vec![Route {
            effect: Effect::GearGrinding,
            location: Location::Left,
            channel: 0,
            gain: 1.0,
            mute: false,
            solo: false,
        }]);
        assert!(replay.validate().is_err());
    }

    #[test]
    fn missed_gear_requires_neutral_low_clutch_and_engagement() {
        let input = r#"{"end_ms":50,"channels":1,"routes":[{"effect":"missed_gear","channel":0}],"frames":[{"time_ms":0,"gear":1,"clutch":10,"gear_engaged":true,"rpm":4000,"max_rpm":8000},{"time_ms":10,"gear":2,"clutch":10,"gear_engaged":true,"rpm":4000,"max_rpm":8000},{"time_ms":20,"gear":1,"clutch":50,"gear_engaged":true,"rpm":4000,"max_rpm":8000},{"time_ms":30,"gear":1,"clutch":10,"gear_engaged":false,"rpm":4000,"max_rpm":8000},{"time_ms":40}]}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let mut wav = Vec::new();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut wav, None, Some(&mut trace)).unwrap();
        assert!(peaks[0] > 0.0);
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| records.iter().find(|row| row["time_ms"] == time).unwrap();
        // 4000 / (8000 + 1) is just under half scale.
        let raw = at(0)["missed_gear"]["raw"].as_f64().unwrap();
        assert!((raw - 0.5).abs() < 0.001);
        assert_eq!(at(10)["missed_gear"]["raw"], 0.0);
        assert_eq!(at(20)["missed_gear"]["raw"], 0.0);
        assert_eq!(at(30)["missed_gear"]["raw"], 0.0);
        assert!(at(40)["missed_gear"]["raw"].is_null());

        let mut replay: Replay =
            serde_json::from_str(r#"{"end_ms":10,"frames":[{"time_ms":0}]}"#).unwrap();
        assert!(!Effect::DEFAULTS.contains(&Effect::MissedGear));
        replay.missed_gear.frequency_hz = f64::NAN;
        assert!(replay.validate().is_err());
    }

    #[test]
    fn wheel_rumble_corner_route_isolates_channels() {
        let input = r#"{"end_ms":40,"channels":2,"routes":[{"effect":"wheel_rumble","location":"front_right","channel":0}],"frames":[{"time_ms":0,"speed_kmh":80,"wheel_rumble":[0,0.8,0,0]}]}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let mut wav = Vec::new();
        render(&replay, &mut wav).unwrap();
        const BYTES_PER_STEREO_FRAME: usize = 4;
        let (frames, remainder) =
            wav[WAV_HEADER_LEN as usize..].as_chunks::<BYTES_PER_STEREO_FRAME>();
        assert!(remainder.is_empty());
        assert!(frames.iter().any(|frame| frame[..2] != [0, 0]));
        assert!(frames.iter().all(|frame| frame[2..] == [0, 0]));
    }

    #[test]
    fn wheel_rumble_localization_mixes_and_aggregates() {
        let input = r#"{"end_ms":20,"channels":1,"routes":[{"effect":"wheel_rumble","channel":0}],"frames":[{"time_ms":0,"speed_kmh":80,"wheel_rumble":[0,0.8,0,0]}]}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let mut wav = Vec::new();
        let mut trace = Vec::new();
        render_with_trace(&replay, &mut wav, None, Some(&mut trace)).unwrap();
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| records.iter().find(|row| row["time_ms"] == time).unwrap();
        // Localization 50: every other corner sees half of the front-right
        // wheel; the aggregate keeps the strongest wheel.
        assert_eq!(at(0)["wheel_rumble"]["raw"], 0.8);
        assert_eq!(at(0)["wheel_rumble_corners"][0]["raw"], 0.4);
        assert_eq!(at(0)["wheel_rumble_corners"][1]["raw"], 0.8);
        assert_eq!(at(0)["wheel_rumble_corners"][2]["raw"], 0.4);
        assert_eq!(at(0)["wheel_rumble_corners"][3]["raw"], 0.4);
    }

    #[test]
    fn wheel_rumble_grass_ramp_continues_between_frames() {
        let mut frames = String::new();
        for time in (0..=1500).step_by(50) {
            if time > 0 {
                frames.push(',');
            }
            frames.push_str(&format!(
                r#"{{"time_ms":{time},"speed_kmh":80,"wheel_rumble":[1,0,0,0],"wheels_on_kerbs":[false,false,false,false]}}"#
            ));
        }
        let input = format!(
            r#"{{"end_ms":1510,"channels":1,"routes":[{{"effect":"wheel_rumble","channel":0}}],"frames":[{frames}]}}"#
        );
        let replay: Replay = serde_json::from_str(&input).unwrap();
        let mut wav = Vec::new();
        let mut trace = Vec::new();
        render_with_trace(&replay, &mut wav, None, Some(&mut trace)).unwrap();
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| records.iter().find(|row| row["time_ms"] == time).unwrap();
        // First grass frame factor 0.75; after the full span it bottoms at 25%.
        assert!((at(0)["wheel_rumble"]["raw"].as_f64().unwrap() - 0.75).abs() < 0.001);
        assert!((at(1500)["wheel_rumble"]["raw"].as_f64().unwrap() - 0.25).abs() < 0.001);
    }

    #[test]
    fn wheel_rumble_kerb_strip_does_not_ramp_down() {
        let mut frames = String::new();
        for time in (0..=1500).step_by(50) {
            if time > 0 {
                frames.push(',');
            }
            frames.push_str(&format!(
                r#"{{"time_ms":{time},"speed_kmh":80,"wheel_rumble":[1,0,0,0],"wheels_on_kerbs":[true,true,true,true]}}"#
            ));
        }
        let input = format!(
            r#"{{"end_ms":1510,"channels":1,"routes":[{{"effect":"wheel_rumble","channel":0}}],"frames":[{frames}]}}"#
        );
        let replay: Replay = serde_json::from_str(&input).unwrap();
        let mut wav = Vec::new();
        let mut trace = Vec::new();
        render_with_trace(&replay, &mut wav, None, Some(&mut trace)).unwrap();
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| records.iter().find(|row| row["time_ms"] == time).unwrap();
        assert_eq!(at(0)["wheel_rumble"]["raw"], 1.0);
        assert_eq!(at(1500)["wheel_rumble"]["raw"], 1.0);
    }

    #[test]
    fn wheel_rumble_missing_inputs_are_unavailable_and_silent() {
        let input = r#"{"end_ms":20,"channels":1,"routes":[{"effect":"wheel_rumble","channel":0}],"frames":[{"time_ms":0,"speed_kmh":80}]}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let mut wav = Vec::new();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut wav, None, Some(&mut trace)).unwrap();
        assert_eq!(peaks[0], 0.0);
        assert!(wav[WAV_HEADER_LEN as usize..].iter().all(|byte| *byte == 0));
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| records.iter().find(|row| row["time_ms"] == time).unwrap();
        assert!(at(0)["wheel_rumble"]["raw"].is_null());
        assert!(at(0)["wheel_rumble_corners"][0]["raw"].is_null());
    }

    #[test]
    fn wheel_rumble_settings_and_locations_are_validated() {
        let mut replay: Replay =
            serde_json::from_str(r#"{"end_ms":10,"frames":[{"time_ms":0}]}"#).unwrap();
        assert!(!Effect::DEFAULTS.contains(&Effect::WheelRumble));
        replay.wheel_rumble.frequency_hz = 0.0;
        assert!(replay.validate().is_err());
        replay.wheel_rumble.frequency_hz = 44.0;
        replay.wheel_rumble.localization = 101.0;
        assert!(replay.validate().is_err());
        replay.wheel_rumble.localization = 50.0;
        replay.wheel_rumble.ramp_down_to = -1.0;
        assert!(replay.validate().is_err());
        replay.wheel_rumble.ramp_down_to = 25.0;
        replay.wheel_rumble.max_effect_speed = 0.0;
        assert!(replay.validate().is_err());
        replay.wheel_rumble.max_effect_speed = 80.0;
        replay.routes = Some(vec![Route {
            effect: Effect::WheelRumble,
            location: Location::Left,
            channel: 0,
            gain: 1.0,
            mute: false,
            solo: false,
        }]);
        assert!(replay.validate().is_err());
    }

    fn speed_curving_records(replay: &Replay, wav: &mut Vec<u8>) -> Vec<serde_json::Value> {
        let mut trace = Vec::new();
        render_with_trace(replay, wav, None, Some(&mut trace)).unwrap();
        std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[test]
    fn speed_curving_reports_band_and_curvature_levels() {
        let input = r#"{"end_ms":20,"channels":1,"routes":[{"effect":"speed_curving","channel":0}],"frames":[{"time_ms":0,"speed_kmh":50,"yaw_rate":0}],"speed_curving":{"low_speed":0,"high_speed":100,"auto_max_speed":false,"max_speed_percent":100,"only_in_turns":false,"curvature":50,"frequency_hz":55}}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let mut wav = Vec::new();
        let records = speed_curving_records(&replay, &mut wav);
        let at = |time| records.iter().find(|row| row["time_ms"] == time).unwrap();
        // Band 50/100 with zero yaw keeps the plain band level.
        assert_eq!(at(0)["speed_curving"]["raw"], 0.5);
        assert_eq!(at(0)["speed_curving"]["frequency_hz"], 55.0);
        assert!(wav[WAV_HEADER_LEN as usize..].iter().any(|byte| *byte != 0));
    }

    #[test]
    fn speed_curving_right_location_inverts_yaw_response() {
        let input = r#"{"end_ms":20,"channels":2,"routes":[{"effect":"speed_curving","location":"left","channel":0},{"effect":"speed_curving","location":"right","channel":1}],"frames":[{"time_ms":0,"speed_kmh":100,"yaw_rate":51}],"speed_curving":{"low_speed":0,"high_speed":100,"auto_max_speed":false,"max_speed_percent":100,"only_in_turns":false,"curvature":50,"frequency_hz":55}}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let mut wav = Vec::new();
        let records = speed_curving_records(&replay, &mut wav);
        let at = |time| records.iter().find(|row| row["time_ms"] == time).unwrap();
        // Band 1 with yaw +51: the normal instance cancels (bias +1) while
        // the right instance negates yaw and doubles (bias -1, clamped).
        assert_eq!(at(0)["speed_curving"]["raw"], 0.0);
        assert_eq!(at(0)["speed_curving_right"]["raw"], 1.0);
        const BYTES_PER_STEREO_FRAME: usize = 4;
        let (frames, remainder) =
            wav[WAV_HEADER_LEN as usize..].as_chunks::<BYTES_PER_STEREO_FRAME>();
        assert!(remainder.is_empty());
        assert!(frames.iter().all(|frame| frame[..2] == [0, 0]));
        assert!(frames.iter().any(|frame| frame[2..] != [0, 0]));
    }

    #[test]
    fn speed_curving_missing_yaw_is_unavailable_and_silent() {
        let input = r#"{"end_ms":20,"channels":1,"routes":[{"effect":"speed_curving","channel":0}],"frames":[{"time_ms":0,"speed_kmh":50}]}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let mut wav = Vec::new();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut wav, None, Some(&mut trace)).unwrap();
        assert_eq!(peaks[0], 0.0);
        assert!(wav[WAV_HEADER_LEN as usize..].iter().all(|byte| *byte == 0));
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| records.iter().find(|row| row["time_ms"] == time).unwrap();
        assert!(at(0)["speed_curving"]["raw"].is_null());
        assert!(at(0)["speed_curving_right"]["raw"].is_null());
    }

    #[test]
    fn speed_curving_settings_and_locations_are_validated() {
        let mut replay: Replay =
            serde_json::from_str(r#"{"end_ms":10,"frames":[{"time_ms":0}]}"#).unwrap();
        assert!(!Effect::DEFAULTS.contains(&Effect::SpeedCurving));
        replay.speed_curving.frequency_hz = 0.0;
        assert!(replay.validate().is_err());
        replay.speed_curving.frequency_hz = 55.0;
        replay.speed_curving.curvature = 101.0;
        assert!(replay.validate().is_err());
        replay.speed_curving.curvature = 50.0;
        replay.speed_curving.max_speed_percent = -1.0;
        assert!(replay.validate().is_err());
        replay.speed_curving.max_speed_percent = 90.0;
        replay.speed_curving.low_speed = -1.0;
        assert!(replay.validate().is_err());
        replay.speed_curving.low_speed = 5.0;
        // Left and right are the reference placements; front is not.
        replay.routes = Some(vec![Route {
            effect: Effect::SpeedCurving,
            location: Location::Left,
            channel: 0,
            gain: 1.0,
            mute: false,
            solo: false,
        }]);
        assert!(replay.validate().is_ok());
        replay.routes = Some(vec![Route {
            effect: Effect::SpeedCurving,
            location: Location::Front,
            channel: 0,
            gain: 1.0,
            mute: false,
            solo: false,
        }]);
        assert!(replay.validate().is_err());
    }

    const SAMPLE: &str = r#"{
      "end_ms": 200,
      "verified_abs_flag": true,
      "frames": [{"time_ms": 0, "speed_kmh": 40, "rpm": 4000,
        "max_rpm": 8000, "abs": 1.0}]
    }"#;

    #[test]
    fn replay_is_repeatable_and_goes_silent_when_frame_expires() {
        let replay: Replay = serde_json::from_str(SAMPLE).unwrap();
        let mut first = Vec::new();
        let mut second = Vec::new();
        let peaks = render(&replay, &mut first).unwrap();
        render(&replay, &mut second).unwrap();
        assert_eq!(first, second);
        assert!(peaks[0] > 0.0 && peaks[0] <= 1.0);
        assert_eq!(&first[..4], b"RIFF");
        assert_eq!(
            first.len(),
            WAV_HEADER_LEN as usize + SAMPLE_RATE as usize * SAMPLE_BYTES as usize / 5
        );
        let expiry = WAV_HEADER_LEN as usize + SAMPLE_RATE as usize * SAMPLE_BYTES as usize / 10;
        assert!(first[WAV_HEADER_LEN as usize..expiry]
            .iter()
            .any(|byte| *byte != 0));
        assert!(first[expiry..].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn channel_trims_apply_per_channel_before_final_ceiling() {
        let input = r#"{"end_ms":50,"channels":2,"ceiling":0.6,"channel_trims":[0.5,2],"routes":[{"effect":"engine","channel":0},{"effect":"engine","channel":1}],"frames":[{"time_ms":0,"rpm":4000,"max_rpm":8000}]}"#;
        let mut replay: Replay = serde_json::from_str(input).unwrap();
        let mut output = Vec::new();
        let peaks = render(&replay, &mut output).unwrap();
        assert!((peaks[0] - 0.25).abs() < 0.001);
        assert!((peaks[1] - 0.6).abs() < 0.001);
        replay.channel_trims = Some(vec![1.0]);
        assert!(replay.validate().is_err());
        replay.channel_trims = Some(vec![1.0, -0.1]);
        assert!(replay.validate().is_err());
        replay.channel_trims = Some(vec![1.0, f32::NAN]);
        assert!(replay.validate().is_err());
    }

    #[test]
    fn mix_bus_pcm_is_independent_of_block_partition() {
        let replay: Replay = serde_json::from_str(r#"{"end_ms":50,"channels":2,"road_grain":0.6,"seed":42,"routes":[{"effect":"engine","channel":0},{"effect":"road","channel":1}],"frames":[{"time_ms":0}]}"#).unwrap();
        let mut whole = replay.compile_bus().unwrap();
        let mut divided = replay.compile_bus().unwrap();
        let mut commands = [[ToneCommand::default(); LOCATION_COUNT]; EFFECT_COUNT];
        commands[ENGINE_INDEX][ALL_LOCATION] = ToneCommand {
            frequency_hz: 44.0,
            level: 0.8,
        };
        commands[ROAD_INDEX][ALL_LOCATION] = ToneCommand {
            frequency_hz: 47.0,
            level: 0.7,
        };
        let mut whole_bytes = Vec::new();
        let mut split_bytes = Vec::new();
        let mut whole_peaks = [0.0; 2];
        let mut split_peaks = [0.0; 2];
        whole
            .render_frames(&mut whole_bytes, commands, 960, &mut whole_peaks)
            .unwrap();
        for count in [10, 173, 640, 137] {
            divided
                .render_frames(&mut split_bytes, commands, count, &mut split_peaks)
                .unwrap();
        }
        assert_eq!(whole_bytes, split_bytes);
        assert_eq!(whole_peaks, split_peaks);
        assert!(whole_peaks.iter().all(|peak| *peak > 0.0));
    }

    #[test]
    fn mix_buses_keep_formats_routes_and_ceilings_independent() {
        let left: Replay = serde_json::from_str(r#"{"end_ms":50,"channels":2,"ceiling":0.2,"routes":[{"effect":"engine","channel":0}],"frames":[{"time_ms":0}]}"#).unwrap();
        let right: Replay = serde_json::from_str(r#"{"end_ms":50,"channels":4,"ceiling":0.4,"routes":[{"effect":"engine","channel":3}],"frames":[{"time_ms":0}]}"#).unwrap();
        let mut left_bus = left.compile_bus().unwrap();
        let mut right_bus = right.compile_bus().unwrap();
        let mut reference = right.compile_bus().unwrap();
        let mut commands = [[ToneCommand::default(); LOCATION_COUNT]; EFFECT_COUNT];
        commands[ENGINE_INDEX][ALL_LOCATION] = ToneCommand {
            frequency_hz: 44.0,
            level: 1.0,
        };
        let mut left_audio = Vec::new();
        let mut right_audio = Vec::new();
        let mut reference_audio = Vec::new();
        let mut left_peaks = [0.0; 2];
        let mut right_peaks = [0.0; 4];
        left_bus
            .render_frames(&mut left_audio, commands, 960, &mut left_peaks)
            .unwrap();
        right_bus
            .render_frames(&mut right_audio, commands, 960, &mut right_peaks)
            .unwrap();
        reference
            .render_frames(&mut reference_audio, commands, 960, &mut [0.0; 4])
            .unwrap();
        assert_eq!(right_audio, reference_audio);
        assert!(left_peaks[0] > 0.0 && left_peaks[0] <= 0.2);
        assert_eq!(left_peaks[1], 0.0);
        assert_eq!(&right_peaks[..3], &[0.0; 3]);
        assert!(right_peaks[3] > 0.0 && right_peaks[3] <= 0.4);
        let (stereo, _) = left_audio.as_chunks::<4>();
        let (quad, _) = right_audio.as_chunks::<8>();
        assert!(stereo.iter().all(|frame| frame[2..] == [0, 0]));
        assert!(quad.iter().all(|frame| frame[..6] == [0; 6]));
        assert!(left_bus
            .render_frames(&mut Vec::new(), commands, 1, &mut [0.0; 1])
            .is_err());
    }

    #[test]
    fn replay_rejects_bad_time_order_before_writing() {
        let replay: Replay =
            serde_json::from_str(r#"{"end_ms":100,"frames":[{"time_ms":0},{"time_ms":0}]}"#)
                .unwrap();
        let mut bytes = Vec::new();
        assert!(render(&replay, &mut bytes).is_err());
        assert!(bytes.is_empty());
    }

    #[test]
    fn trace_reports_trigger_levels_hold_and_unavailable_input() {
        let input = r#"{"end_ms":130,"verified_abs_flag":true,"channels":2,"routes":[{"effect":"abs","channel":1}],"frames":[{"time_ms":0,"speed_kmh":10,"abs":1},{"time_ms":20,"speed_kmh":10,"abs":0}]}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let mut audio = Vec::new();
        let mut trace = Vec::new();
        render_with_trace(&replay, &mut audio, None, Some(&mut trace)).unwrap();
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| {
            records
                .iter()
                .find(|record| record["time_ms"] == time)
                .unwrap()
        };
        assert_eq!(at(0)["schema_version"], 1);
        assert_eq!(at(0)["abs_source"], "game_flag");
        assert_eq!(at(0)["abs"]["raw"], 1.0);
        assert_eq!(at(0)["routes"][0]["channel"], 1);
        assert_eq!(at(20)["abs"]["raw"], 0.0);
        assert_eq!(at(20)["abs"]["shaped"], 0.0);
        assert_eq!(at(20)["abs"]["post_envelope"], 1.0);
        assert_eq!(at(90)["abs"]["post_envelope"], 0.0);
        assert_eq!(at(120)["fresh"], false);
        assert_eq!(at(120)["abs_source"], "unavailable");
        assert!(at(120)["abs"]["raw"].is_null());
        let mut plain = Vec::new();
        render(&replay, &mut plain).unwrap();
        assert_eq!(audio, plain);
    }

    #[test]
    fn verified_mapper_with_missing_flag_never_falls_back_to_inference() {
        let input = r#"{"end_ms":200,"verified_abs_flag":true,"frames":[{"time_ms":0,"speed_kmh":100,"local_y_velocity":100,"local_z_velocity":0,"brake":0.5,"wheel_slip":[0.5,0,0,0]},{"time_ms":80,"speed_kmh":100,"local_y_velocity":100,"local_z_velocity":0,"brake":0.5,"wheel_slip":[0.9,0,0,0]}]}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let caps = replay.frames[1].capabilities(replay.verified_abs_flag, None);
        assert!(caps.verified_abs_flag);
        assert!(!caps.abs_flag);
        assert!(caps.wheel_slip);
        let mut engine = ReferenceEngine::new(AbsSource::Auto);
        let first = replay.frames[0].telemetry();
        engine.update(
            Duration::ZERO,
            &first,
            replay.frames[0].capabilities(true, None),
            true,
        );
        let second = replay.frames[1].telemetry();
        let result = engine.update(Duration::from_millis(80), &second, caps, true);
        assert_eq!(
            result.abs_source,
            crate::shaker_effects::TriggerSource::Unavailable
        );
        assert_eq!(result.abs.level, 0.0);
    }

    #[test]
    fn present_zero_and_missing_inputs_have_distinct_capabilities() {
        let input = r#"{"end_ms":50,"frames":[{"time_ms":0,"speed_kmh":0,"rpm":0,"max_rpm":8000},{"time_ms":10}]}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let present = replay.frames[0].capabilities(false, None);
        let absent = replay.frames[1].capabilities(false, None);
        assert!(present.speed && present.engine_rpm);
        assert!(!absent.speed && !absent.engine_rpm);
    }

    #[test]
    fn sparse_slip_frames_produce_one_held_abs_event() {
        const MS_PER_SAMPLE: usize = SAMPLE_RATE as usize / MS_PER_SECOND as usize;
        const HIT_START_MS: usize = 80;
        const HIT_END_MS: usize = 160;
        let replay: Replay = serde_json::from_str(r#"{
            "end_ms":175,"abs_source":"inferred",
            "routes":[{"effect":"abs","channel":0}],
            "frames":[
                {"time_ms":0,"speed_kmh":100,"local_y_velocity":100,"local_z_velocity":0,"brake":0.5,"wheel_slip":[0.5,0,0,0]},
                {"time_ms":80,"speed_kmh":100,"local_y_velocity":100,"local_z_velocity":0,"brake":0.5,"wheel_slip":[0.9,0,0,0]}
            ]
        }"#).unwrap();
        let mut bytes = Vec::new();
        render(&replay, &mut bytes).unwrap();
        let pcm = &bytes[WAV_HEADER_LEN as usize..];
        let start = HIT_START_MS * MS_PER_SAMPLE * SAMPLE_BYTES as usize;
        let end = HIT_END_MS * MS_PER_SAMPLE * SAMPLE_BYTES as usize;
        assert!(pcm[..start].iter().all(|byte| *byte == 0));
        assert!(pcm[start..end].iter().any(|byte| *byte != 0));
        assert!(pcm[end..].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn gear_replay_routes_a_debounced_shift_and_traces_the_hold() {
        let input = r#"{"end_ms":120,"channels":2,"gear_mode":"always","routes":[{"effect":"gear","channel":1}],"frames":[{"time_ms":0,"gear":1},{"time_ms":10,"gear":2},{"time_ms":20,"gear":1},{"time_ms":30,"gear":2},{"time_ms":100,"gear":2}]}"#;
        let mut replay: Replay = serde_json::from_str(input).unwrap();
        let mut audio = Vec::new();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut audio, None, Some(&mut trace)).unwrap();
        assert_eq!(peaks[0], 0.0);
        assert!(peaks[1] > 0.0);
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| {
            records
                .iter()
                .find(|record| record["time_ms"] == time)
                .unwrap()
        };
        assert_eq!(at(0)["gear"]["raw"], 0.0);
        assert_eq!(at(10)["gear"]["raw"], 1.0);
        assert_eq!(at(20)["gear"]["raw"], 1.0);
        assert_eq!(at(30)["gear"]["raw"], 0.0);
        assert_eq!(at(30)["gear"]["post_envelope"], 1.0);
        assert_eq!(at(100)["gear"]["post_envelope"], 0.0);
        replay.routes.as_mut().unwrap()[0].mute = true;
        assert_eq!(render(&replay, &mut Vec::new()).unwrap(), [0.0, 0.0]);
    }

    #[test]
    fn replay_applies_effect_shaping_and_rejects_invalid_curves() {
        let mut replay: Replay = serde_json::from_str(SAMPLE).unwrap();
        replay.routes = Some(vec![Route {
            effect: Effect::Engine,
            location: Location::All,
            channel: 0,
            gain: 1.0,
            mute: false,
            solo: false,
        }]);
        let mut baseline = Vec::new();
        let plain_peak = render(&replay, &mut baseline).unwrap()[0];
        replay.shaping.engine.gamma = 2.0;
        let mut shaped = Vec::new();
        let shaped_peak = render(&replay, &mut shaped).unwrap()[0];
        assert!(shaped_peak < plain_peak);
        assert!((shaped_peak / plain_peak - 0.5).abs() < 0.001);
        replay.shaping.engine.threshold = 1.0;
        assert!(replay.validate().is_err());
    }

    #[test]
    fn replay_validates_and_applies_spline_before_rendering() {
        let input = r#"{"end_ms":50,"shaping":{"engine":{"curve":[[0,0],[0.5,0.2],[1,1]]}},"routes":[{"effect":"engine","channel":0}],"frames":[{"time_ms":0,"rpm":4000,"max_rpm":8000}]}"#;
        let mut replay: Replay = serde_json::from_str(input).unwrap();
        let mut bytes = Vec::new();
        let peak = render(&replay, &mut bytes).unwrap()[0];
        assert!((peak - 0.2).abs() < 0.001);
        replay.shaping.engine.curve = Some(vec![[0.0, 0.0], [0.5, 0.5], [0.5, 1.0]]);
        let mut invalid_output = Vec::new();
        assert!(render(&replay, &mut invalid_output).is_err());
        assert!(invalid_output.is_empty());
    }

    #[test]
    fn replay_accepts_post_shape_pitch_and_changes_frequency() {
        let input = r#"{"end_ms":50,"shaping":{"engine":{"gamma":2,"pitch_source":"post_shape"}},"routes":[{"effect":"engine","channel":0}],"frames":[{"time_ms":0,"rpm":4000,"max_rpm":8000}]}"#;
        let mut replay: Replay = serde_json::from_str(input).unwrap();
        let mut post = Vec::new();
        let post_peak = render(&replay, &mut post).unwrap()[0];
        replay.shaping.engine.pitch_source = ReplayPitchSource::PreShape;
        let mut pre = Vec::new();
        let pre_peak = render(&replay, &mut pre).unwrap()[0];
        assert_ne!(post, pre);
        assert!((post_peak - pre_peak).abs() < 0.001);
    }

    #[test]
    fn road_grain_is_seeded_and_validation_rejects_out_of_range_values() {
        let mut replay: Replay = serde_json::from_str(SAMPLE).unwrap();
        replay.road_grain = 0.8;
        let mut first = Vec::new();
        let mut second = Vec::new();
        render(&replay, &mut first).unwrap();
        render(&replay, &mut second).unwrap();
        assert_eq!(first, second);
        replay.seed += 1;
        let mut different = Vec::new();
        render(&replay, &mut different).unwrap();
        assert_ne!(first, different);
        replay.road_grain = 1.1;
        assert!(replay.validate().is_err());
    }

    #[test]
    fn stereo_route_isolates_right_channel_and_enforces_ceiling() {
        let mut replay: Replay = serde_json::from_str(SAMPLE).unwrap();
        replay.channels = 2;
        replay.ceiling = 0.25;
        replay.routes = Some(vec![Route {
            effect: Effect::Engine,
            location: Location::All,
            channel: 1,
            gain: 1.0,
            mute: false,
            solo: false,
        }]);
        let mut bytes = Vec::new();
        let peaks = render(&replay, &mut bytes).unwrap();
        assert_eq!(peaks[0], 0.0);
        assert!(peaks[1] > 0.0 && peaks[1] <= replay.ceiling);
        assert_eq!(u16::from_le_bytes(bytes[22..24].try_into().unwrap()), 2);
        let (frames, remainder) = bytes[WAV_HEADER_LEN as usize..].as_chunks::<4>();
        assert!(remainder.is_empty());
        assert!(frames.iter().all(|frame| frame[..2] == [0, 0]));
        assert!(frames.iter().any(|frame| frame[2..] != [0, 0]));
        replay.routes.as_mut().unwrap()[0].mute = true;
        let mut silent = Vec::new();
        assert_eq!(render(&replay, &mut silent).unwrap(), [0.0, 0.0]);
        assert!(silent[WAV_HEADER_LEN as usize..]
            .iter()
            .all(|byte| *byte == 0));
    }

    #[test]
    fn surround_wav_headers_and_last_channel_routing_are_correct() {
        for (channels, mask) in [
            (CHANNELS_QUAD, WAV_MASK_QUAD),
            (CHANNELS_SURROUND_51, WAV_MASK_SURROUND_51),
            (CHANNELS_SURROUND_71, WAV_MASK_SURROUND_71),
        ] {
            let mut replay: Replay = serde_json::from_str(SAMPLE).unwrap();
            replay.channels = channels;
            replay.routes = Some(vec![Route {
                effect: Effect::Engine,
                location: Location::All,
                channel: channels - 1,
                gain: 1.0,
                mute: false,
                solo: false,
            }]);
            let mut bytes = Vec::new();
            let peaks = render(&replay, &mut bytes).unwrap();
            let header_len = WAV_EXTENSIBLE_HEADER_LEN as usize;
            assert_eq!(
                u16::from_le_bytes(bytes[20..22].try_into().unwrap()),
                WAV_FORMAT_EXTENSIBLE
            );
            assert_eq!(
                u16::from_le_bytes(bytes[22..24].try_into().unwrap()),
                channels
            );
            assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), mask);
            assert_eq!(&bytes[44..60], &WAV_PCM_GUID);
            assert_eq!(&bytes[60..64], b"data");
            assert_eq!(
                u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize + 8,
                bytes.len()
            );
            assert!(peaks[..usize::from(channels) - 1]
                .iter()
                .all(|peak| *peak == 0.0));
            assert!(peaks[usize::from(channels) - 1] > 0.0);
            let frame_bytes = usize::from(channels) * SAMPLE_BYTES as usize;
            assert!(bytes[header_len..]
                .chunks_exact(frame_bytes)
                .all(|frame| frame[..frame_bytes - SAMPLE_BYTES as usize]
                    .iter()
                    .all(|byte| *byte == 0)));
        }
        let mut replay: Replay = serde_json::from_str(SAMPLE).unwrap();
        replay.channels = 3;
        assert!(replay.validate().is_err());
    }

    #[test]
    fn longitudinal_g_routes_front_and_rear_without_affecting_lateral() {
        let input = r#"{"end_ms":160,"channels":2,"longitudinal_g":{"full_scale_g":2,"frequency_hz":40},"routes":[{"effect":"longitudinal_g","location":"front","channel":0},{"effect":"longitudinal_g","location":"rear","channel":1}],"frames":[{"time_ms":0,"longitudinal_g":-1},{"time_ms":20,"longitudinal_g":1}]}"#;
        let mut replay: Replay = serde_json::from_str(input).unwrap();
        let mut audio = Vec::new();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut audio, None, Some(&mut trace)).unwrap();
        assert!(peaks.iter().all(|peak| (*peak - 0.5).abs() < 0.001));
        let pcm = &audio[WAV_HEADER_LEN as usize..];
        let frame_bytes = 2 * SAMPLE_BYTES as usize;
        let transition = 20 * SAMPLE_RATE as usize / MS_PER_SECOND as usize * frame_bytes;
        assert!(pcm[..transition]
            .chunks_exact(frame_bytes)
            .all(|frame| frame[..2] == [0, 0]));
        assert!(pcm[transition..transition * 2]
            .chunks_exact(frame_bytes)
            .all(|frame| frame[2..] == [0, 0]));
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| {
            records
                .iter()
                .find(|record| record["time_ms"] == time)
                .unwrap()
        };
        assert_eq!(at(0)["longitudinal_g_front"]["raw"], 0.0);
        assert_eq!(at(0)["longitudinal_g_rear"]["raw"], 0.5);
        assert_eq!(at(20)["longitudinal_g_front"]["raw"], 0.5);
        assert_eq!(at(20)["longitudinal_g_rear"]["raw"], 0.0);
        assert!(at(0)["lateral_g"]["raw"].is_null());
        assert!(at(120)["longitudinal_g"]["raw"].is_null());
        let stale_offset = WAV_HEADER_LEN as usize
            + 120 * SAMPLE_RATE as usize / MS_PER_SECOND as usize * SAMPLE_BYTES as usize * 2;
        assert!(audio[stale_offset..].iter().all(|byte| *byte == 0));
        assert!(!default_routes(2)
            .iter()
            .any(|route| route.effect == Effect::LongitudinalG));
        replay.routes.as_mut().unwrap()[0].location = Location::Left;
        assert!(replay.validate().is_err());
    }

    #[test]
    fn lateral_g_routes_signs_and_distinguishes_stale_and_missing() {
        let input = r#"{"end_ms":160,"channels":2,"lateral_g":{"full_scale_g":2,"frequency_hz":40},"shaping":{"lateral_g":{"gamma":2}},"routes":[{"effect":"lateral_g","location":"left","channel":0},{"effect":"lateral_g","location":"right","channel":1}],"frames":[{"time_ms":0,"lateral_g":0},{"time_ms":10,"lateral_g":-1},{"time_ms":20,"lateral_g":1}]}"#;
        let mut replay: Replay = serde_json::from_str(input).unwrap();
        let mut audio = Vec::new();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut audio, None, Some(&mut trace)).unwrap();
        assert!(peaks.iter().all(|peak| (*peak - 0.25).abs() < 0.001));
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| {
            records
                .iter()
                .find(|record| record["time_ms"] == time)
                .unwrap()
        };
        assert_eq!(at(0)["lateral_g"]["raw"], 0.0);
        assert_eq!(at(10)["lateral_g_left"]["raw"], 0.5);
        assert_eq!(at(10)["lateral_g_left"]["shaped"], 0.25);
        assert_eq!(at(10)["lateral_g_right"]["raw"], 0.0);
        assert_eq!(at(20)["lateral_g_right"]["raw"], 0.5);
        assert!(at(120)["lateral_g"]["raw"].is_null());
        let stale_offset = WAV_HEADER_LEN as usize
            + 120 * SAMPLE_RATE as usize / MS_PER_SECOND as usize * SAMPLE_BYTES as usize * 2;
        assert!(audio[stale_offset..].iter().all(|byte| *byte == 0));
        replay.frames[1].lateral_g = None;
        let mut missing_trace = Vec::new();
        render_with_trace(&replay, &mut Vec::new(), None, Some(&mut missing_trace)).unwrap();
        let missing: serde_json::Value =
            serde_json::from_slice(missing_trace.split(|byte| *byte == b'\n').nth(1).unwrap())
                .unwrap();
        assert!(missing["lateral_g"]["raw"].is_null());
        assert!(!default_routes(2)
            .iter()
            .any(|route| route.effect == Effect::LateralG));
        replay.lateral_g.full_scale_g = 0.0;
        let mut invalid_audio = Vec::new();
        assert!(render(&replay, &mut invalid_audio).is_err());
        assert!(invalid_audio.is_empty());
    }

    #[test]
    fn speed_replay_band_is_opt_in_and_stops_on_stale_input() {
        let input = r#"{"end_ms":160,"channels":2,"speed":{"min_kmh":20,"max_kmh":120,"frequency_hz":40},"shaping":{"speed":{"gamma":2}},"routes":[{"effect":"speed","channel":1}],"frames":[{"time_ms":0,"speed_kmh":0},{"time_ms":20,"speed_kmh":70}]}"#;
        let mut replay: Replay = serde_json::from_str(input).unwrap();
        let mut audio = Vec::new();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut audio, None, Some(&mut trace)).unwrap();
        assert_eq!(peaks[0], 0.0);
        assert!((peaks[1] - 0.25).abs() < 0.001);
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| {
            records
                .iter()
                .find(|record| record["time_ms"] == time)
                .unwrap()
        };
        assert_eq!(at(0)["speed"]["raw"], 0.0);
        assert_eq!(at(20)["speed"]["raw"], 0.5);
        assert_eq!(at(20)["speed"]["shaped"], 0.25);
        assert_eq!(at(20)["speed"]["frequency_hz"], 40.0);
        assert!(at(120)["speed"]["raw"].is_null());
        let stale_offset = WAV_HEADER_LEN as usize
            + 120 * SAMPLE_RATE as usize / MS_PER_SECOND as usize * SAMPLE_BYTES as usize * 2;
        assert!(audio[stale_offset..].iter().all(|byte| *byte == 0));
        replay.routes.as_mut().unwrap()[0].mute = true;
        assert_eq!(render(&replay, &mut Vec::new()).unwrap(), [0.0, 0.0]);
        assert!(!default_routes(2)
            .iter()
            .any(|route| route.effect == Effect::Speed));
        replay.speed.max_kmh = replay.speed.min_kmh;
        let mut invalid_audio = Vec::new();
        assert!(render(&replay, &mut invalid_audio).is_err());
        assert!(invalid_audio.is_empty());
    }

    #[test]
    fn traction_control_replay_requires_explicit_flag_and_routes_held_event() {
        let input = r#"{"end_ms":160,"channels":2,"shaping":{"traction_control":{"gamma":2}},"routes":[{"effect":"traction_control","channel":1}],"frames":[{"time_ms":0,"speed_kmh":5,"tc_active":0},{"time_ms":10,"speed_kmh":5,"tc_active":1},{"time_ms":30,"speed_kmh":5,"tc_active":0},{"time_ms":120,"speed_kmh":5}]}"#;
        let mut replay: Replay = serde_json::from_str(input).unwrap();
        let mut audio = Vec::new();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut audio, None, Some(&mut trace)).unwrap();
        assert_eq!(peaks[0], 0.0);
        assert!(peaks[1] > 0.0);
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| {
            records
                .iter()
                .find(|record| record["time_ms"] == time)
                .unwrap()
        };
        assert_eq!(at(0)["traction_control"]["raw"], 0.0);
        assert_eq!(at(10)["traction_control"]["raw"], 0.75);
        assert_eq!(at(10)["traction_control"]["shaped"], 0.5625);
        assert_eq!(at(30)["traction_control"]["raw"], 0.0);
        assert_eq!(at(30)["traction_control"]["post_envelope"], 0.5625);
        assert_eq!(at(100)["traction_control"]["post_envelope"], 0.0);
        assert!(at(120)["traction_control"]["raw"].is_null());
        let (frames, remainder) = audio[WAV_HEADER_LEN as usize..].as_chunks::<4>();
        assert!(remainder.is_empty());
        assert!(frames.iter().all(|frame| frame[..2] == [0, 0]));
        replay.routes.as_mut().unwrap()[0].mute = true;
        assert_eq!(render(&replay, &mut Vec::new()).unwrap(), [0.0, 0.0]);
        replay.routes = None;
        assert!(!default_routes(2)
            .iter()
            .any(|route| route.effect == Effect::TractionControl));
        let quiet: Replay = serde_json::from_str(r#"{"end_ms":50,"routes":[{"effect":"traction_control","channel":0}],"frames":[{"time_ms":0,"speed_kmh":5}]}"#).unwrap();
        assert_eq!(render(&quiet, &mut Vec::new()).unwrap(), [0.0]);
        let stale: Replay = serde_json::from_str(r#"{"end_ms":150,"routes":[{"effect":"traction_control","channel":0}],"frames":[{"time_ms":0,"speed_kmh":5,"tc_active":1}]}"#).unwrap();
        let mut stale_audio = Vec::new();
        let mut stale_trace = Vec::new();
        render_with_trace(&stale, &mut stale_audio, None, Some(&mut stale_trace)).unwrap();
        let stale_record: serde_json::Value = std::str::from_utf8(&stale_trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .find(|record| record["time_ms"] == 100)
            .unwrap();
        assert!(stale_record["traction_control"]["raw"].is_null());
        let stale_offset = WAV_HEADER_LEN as usize
            + 100 * SAMPLE_RATE as usize / MS_PER_SECOND as usize * SAMPLE_BYTES as usize;
        assert!(stale_audio[stale_offset..].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn traction_loss_routes_sides_and_clears_unavailable_input() {
        const FIRST_CHANGE_MS: usize = 40;
        const EXPIRY_MS: usize = 140;
        const BYTES_PER_STEREO_FRAME: usize = 4;
        let input = r#"{"end_ms":160,"channels":2,"routes":[{"effect":"traction_loss","location":"left","channel":0},{"effect":"traction_loss","location":"right","channel":1}],"frames":[{"time_ms":0,"speed_kmh":50,"local_x_velocity":-2,"local_y_velocity":10,"airborne":false},{"time_ms":40,"speed_kmh":50,"local_x_velocity":2,"local_y_velocity":10,"airborne":false}]}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let mut audio = Vec::new();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut audio, None, Some(&mut trace)).unwrap();
        assert!(peaks[0] > 0.0 && peaks[1] > 0.0);
        let (frames, remainder) =
            audio[WAV_HEADER_LEN as usize..].as_chunks::<BYTES_PER_STEREO_FRAME>();
        assert!(remainder.is_empty());
        let first = FIRST_CHANGE_MS * SAMPLE_RATE as usize / MS_PER_SECOND as usize;
        let expiry = EXPIRY_MS * SAMPLE_RATE as usize / MS_PER_SECOND as usize;
        assert!(frames[..first].iter().any(|frame| frame[..2] != [0, 0]));
        assert!(frames[..first].iter().all(|frame| frame[2..] == [0, 0]));
        assert!(frames[first..expiry]
            .iter()
            .all(|frame| frame[..2] == [0, 0]));
        assert!(frames[first..expiry]
            .iter()
            .any(|frame| frame[2..] != [0, 0]));
        assert!(frames[expiry..].iter().all(|frame| *frame == [0, 0, 0, 0]));
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| {
            records
                .iter()
                .find(|record| record["time_ms"] == time)
                .unwrap()
        };
        assert!(
            at(0)["traction_loss_left"]["command_level"]
                .as_f64()
                .unwrap()
                > 0.0
        );
        assert_eq!(at(0)["traction_loss_right"]["command_level"], 0.0);
        assert!(
            at(40)["traction_loss_right"]["command_level"]
                .as_f64()
                .unwrap()
                > 0.0
        );
        assert_eq!(at(40)["traction_loss_left"]["command_level"], 0.0);
        assert!(at(140)["traction_loss"]["raw"].is_null());
        assert!(!default_routes(2)
            .iter()
            .any(|route| route.effect == Effect::TractionLoss));
    }

    #[test]
    fn traction_loss_airborne_capability_and_locations_are_checked() {
        let input = r#"{"end_ms":80,"routes":[{"effect":"traction_loss","location":"left","channel":0}],"frames":[{"time_ms":0,"speed_kmh":50,"local_x_velocity":-2,"local_y_velocity":10},{"time_ms":20,"speed_kmh":50,"local_x_velocity":-2,"local_y_velocity":10,"airborne":false},{"time_ms":40,"speed_kmh":50,"local_x_velocity":-2,"local_y_velocity":10,"airborne":true}]}"#;
        let mut replay: Replay = serde_json::from_str(input).unwrap();
        let mut trace = Vec::new();
        let mut wav = Vec::new();
        render_with_trace(&replay, &mut wav, None, Some(&mut trace)).unwrap();
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| records.iter().find(|r| r["time_ms"] == time).unwrap();
        assert!(at(0)["traction_loss"]["raw"].is_null());
        assert!(at(20)["traction_loss"]["raw"].as_f64().unwrap() > 0.0);
        assert_eq!(at(40)["traction_loss"]["raw"], 0.0);
        let bytes_per_ms = (SAMPLE_RATE * SAMPLE_BYTES / MS_PER_SECOND as u32) as usize;
        let pcm = &wav[WAV_HEADER_LEN as usize..];
        assert!(pcm[..20 * bytes_per_ms].iter().all(|byte| *byte == 0));
        assert!(pcm[20 * bytes_per_ms..40 * bytes_per_ms]
            .iter()
            .any(|byte| *byte != 0));
        assert!(pcm[40 * bytes_per_ms..].iter().all(|byte| *byte == 0));
        replay.routes.as_mut().unwrap()[0].location = Location::FrontLeft;
        assert!(replay.validate().is_err());
        replay.routes.as_mut().unwrap()[0].effect = Effect::Engine;
        replay.routes.as_mut().unwrap()[0].location = Location::Left;
        assert!(replay.validate().is_err());
    }

    #[test]
    fn combined_wheel_effect_routes_each_sign_to_its_corner() {
        let input = r#"{"end_ms":70,"channels":2,"routes":[{"effect":"wheel_spin_lock","location":"front_left","channel":0},{"effect":"wheel_spin_lock","location":"front_right","channel":1}],"frames":[{"time_ms":0,"speed_kmh":100,"local_y_velocity":20,"local_z_velocity":0,"gas":0.5,"brake":0.5,"wheel_slip":[-0.8,0.7,0,0]},{"time_ms":40,"speed_kmh":100,"local_y_velocity":20,"local_z_velocity":0,"brake":0.5,"wheel_slip":[-0.8,0.7,0,0]}]}"#;
        let replay: Replay = serde_json::from_str(input).unwrap();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut Vec::new(), None, Some(&mut trace)).unwrap();
        assert!(peaks[0] > 0.0 && peaks[1] > 0.0);
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert!(
            records[0]["wheel_spin_lock_corners"][0]["command_level"]
                .as_f64()
                .unwrap()
                > 0.0
        );
        assert!(
            records[0]["wheel_spin_lock_corners"][1]["command_level"]
                .as_f64()
                .unwrap()
                > 0.0
        );
        let missing = records
            .iter()
            .find(|record| record["time_ms"] == 40)
            .unwrap();
        assert!(missing["wheel_spin_lock"]["raw"].is_null());
    }

    #[test]
    fn wheel_slip_routes_are_opt_in_localized_and_capability_aware() {
        let input = r#"{"end_ms":160,"channels":2,"routes":[{"effect":"wheel_spin","location":"front_left","channel":0},{"effect":"wheel_lock","location":"front_right","channel":1}],"frames":[{"time_ms":0,"speed_kmh":100,"local_y_velocity":20,"local_z_velocity":0,"gas":0.5,"brake":0.5,"wheel_slip":[-0.8,0.7,0,0]},{"time_ms":40,"speed_kmh":100,"local_y_velocity":20,"local_z_velocity":0,"brake":0.5,"wheel_slip":[-0.8,0.7,0,0]}]}"#;
        let mut replay: Replay = serde_json::from_str(input).unwrap();
        let mut audio = Vec::new();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut audio, None, Some(&mut trace)).unwrap();
        assert!(peaks[0] > 0.0 && peaks[1] > 0.0);
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| {
            records
                .iter()
                .find(|record| record["time_ms"] == time)
                .unwrap()
        };
        assert!(
            at(0)["wheel_spin_corners"][0]["command_level"]
                .as_f64()
                .unwrap()
                > 0.0
        );
        assert_eq!(at(0)["wheel_spin_corners"][1]["command_level"], 0.0);
        assert!(
            at(0)["wheel_lock_corners"][1]["command_level"]
                .as_f64()
                .unwrap()
                > 0.0
        );
        assert_eq!(at(0)["wheel_lock_corners"][0]["command_level"], 0.0);
        assert!(at(40)["wheel_spin"]["raw"].is_null());
        assert!(at(140)["wheel_lock"]["raw"].is_null());
        let mut again = Vec::new();
        render(&replay, &mut again).unwrap();
        assert_eq!(audio, again);
        replay.routes = None;
        let defaults = default_routes(replay.channels);
        assert!(!defaults.iter().any(|route| matches!(
            route.effect,
            Effect::WheelSpin | Effect::WheelLock | Effect::WheelSpinLock
        )));
    }

    #[test]
    fn suspension_corner_routes_keep_impacts_on_their_own_channels() {
        const FRONT_LEFT: usize = 0;
        const FRONT_RIGHT: usize = 1;
        const REAR_LEFT: usize = 2;
        const REAR_RIGHT: usize = 3;
        let input = r#"{"end_ms":100,"channels":4,"routes":[{"effect":"suspension","location":"front_left","channel":0},{"effect":"suspension","location":"front_right","channel":1},{"effect":"suspension","location":"rear_left","channel":2},{"effect":"suspension","location":"rear_right","channel":3}],"frames":[{"time_ms":0,"speed_kmh":100,"suspension_velocity":[0.2,0.2,0.2,0.2]},{"time_ms":20,"speed_kmh":100,"suspension_velocity":[5,0.2,0.2,0.2]},{"time_ms":40,"speed_kmh":100,"suspension_velocity":[5,5,0.2,0.2]}]}"#;
        let mut replay: Replay = serde_json::from_str(input).unwrap();
        let mut audio = Vec::new();
        let mut trace = Vec::new();
        let peaks = render_with_trace(&replay, &mut audio, None, Some(&mut trace)).unwrap();
        assert!(peaks[FRONT_LEFT] > 0.0 && peaks[FRONT_RIGHT] > 0.0);
        assert_eq!(peaks[REAR_LEFT], 0.0);
        assert_eq!(peaks[REAR_RIGHT], 0.0);
        let records: Vec<serde_json::Value> = std::str::from_utf8(&trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let at = |time| {
            records
                .iter()
                .find(|record| record["time_ms"] == time)
                .unwrap()
        };
        assert!(
            at(20)["suspension_corners"][FRONT_LEFT]["command_level"]
                .as_f64()
                .unwrap()
                > 0.0
        );
        assert_eq!(
            at(20)["suspension_corners"][FRONT_RIGHT]["command_level"],
            0.0
        );
        assert!(
            at(40)["suspension_corners"][FRONT_RIGHT]["command_level"]
                .as_f64()
                .unwrap()
                > 0.0
        );
        replay.routes.as_mut().unwrap()[0].effect = Effect::Engine;
        assert!(replay.validate().is_err());
    }

    #[test]
    fn corner_ducking_uses_only_the_routed_corner_and_channel() {
        const FRAME_BYTES: usize = 4;
        const IMPACT_MS: usize = 20;
        const SAMPLES_PER_MS: usize = SAMPLE_RATE as usize / MS_PER_SECOND as usize;
        let input = r#"{"end_ms":80,"channels":2,"ducking":{"attenuation":0},"effects":[{"effect":"suspension","priority":10},{"effect":"engine","priority":0}],"routes":[{"effect":"suspension","location":"front_right","channel":1},{"effect":"engine","channel":0},{"effect":"engine","channel":1}],"frames":[{"time_ms":0,"speed_kmh":100,"rpm":4000,"max_rpm":8000,"suspension_velocity":[0.2,0.2,0.2,0.2]},{"time_ms":20,"speed_kmh":100,"rpm":4000,"max_rpm":8000,"suspension_velocity":[0.2,5,0.2,0.2]}]}"#;
        let mut replay: Replay = serde_json::from_str(input).unwrap();
        let mut actual = Vec::new();
        render(&replay, &mut actual).unwrap();
        replay.routes.as_mut().unwrap()[2].mute = true;
        let mut expected = Vec::new();
        render(&replay, &mut expected).unwrap();
        let start = WAV_HEADER_LEN as usize + IMPACT_MS * SAMPLES_PER_MS * FRAME_BYTES;
        assert_eq!(&actual[start..], &expected[start..]);
        replay.routes.as_mut().unwrap()[2].mute = false;
        replay.frames[1].suspension_velocity = Some([5.0, 0.2, 0.2, 0.2]);
        let mut unrouted_impact = Vec::new();
        render(&replay, &mut unrouted_impact).unwrap();
        replay.ducking = None;
        let mut no_ducking = Vec::new();
        render(&replay, &mut no_ducking).unwrap();
        assert_eq!(unrouted_impact, no_ducking);
    }

    #[test]
    fn learned_ranges_normalize_available_signals_and_keep_signs() {
        let replay: Replay = serde_json::from_str(r#"{"end_ms":50,"frames":[{"time_ms":0,"rpm":4000,"max_rpm":8000,"wheel_slip":[-0.5,0,0,0],"suspension_velocity":[-4,0,0,0]}]}"#).unwrap();
        let mut calibration = Calibration::new("sim".into(), "car".into());
        replay.learn(&mut calibration).unwrap();
        let mut frame = replay.frames[0].telemetry();
        apply_calibration(&mut frame, &replay.frames[0], &calibration);
        assert_eq!(frame.maxrpm(), 4000);
        assert_eq!(frame.tyre_slip(0), -1.0);
        assert_eq!(frame.susp_velocity(0), -SUSPENSION_CALIBRATED_MAX);
        assert_eq!(frame.tyre_slip(1), 0.0);
    }

    #[test]
    fn solo_and_master_gain_control_the_offline_mix() {
        let mut replay: Replay = serde_json::from_str(SAMPLE).unwrap();
        replay.routes = Some(vec![
            Route {
                effect: Effect::Engine,
                location: Location::All,
                channel: 0,
                gain: 1.0,
                mute: false,
                solo: false,
            },
            Route {
                effect: Effect::Suspension,
                location: Location::All,
                channel: 0,
                gain: 1.0,
                mute: false,
                solo: true,
            },
        ]);
        let mut silent = Vec::new();
        assert_eq!(render(&replay, &mut silent).unwrap(), [0.0]);
        replay.routes.as_mut().unwrap()[1].mute = true;
        replay.global_gain = 0.5;
        let mut audible = Vec::new();
        let peaks = render(&replay, &mut audible).unwrap();
        assert!(peaks[0] > 0.0 && peaks[0] <= 0.25 + 1.0 / PCM_MAX);
        replay.global_gain = f32::NAN;
        assert!(replay.validate().is_err());
    }

    #[test]
    fn effect_group_route_and_profile_gains_compose_and_mutes_override_solo() {
        let input = r#"{"end_ms":50,"profile_gain":0.5,"global_gain":0.5,"groups":[{"name":"motor","gain":0.5,"solo":true}],"effects":[{"effect":"engine","group":"motor","gain":0.5}],"routes":[{"effect":"engine","channel":0,"gain":0.5}],"frames":[{"time_ms":0,"rpm":4000,"max_rpm":8000}]}"#;
        let mut replay: Replay = serde_json::from_str(input).unwrap();
        let peak = render(&replay, &mut Vec::new()).unwrap()[0];
        let expected = 0.5_f32.powi(6);
        assert!((peak - expected).abs() <= 1.0 / PCM_MAX);
        replay.groups[0].mute = true;
        assert_eq!(render(&replay, &mut Vec::new()).unwrap()[0], 0.0);
        replay.effects[0].group = Some("missing".into());
        assert!(replay.validate().is_err());
        replay.effects[0].group = Some("motor".into());
        replay.effects.push(replay.effects[0].clone());
        assert!(replay.validate().is_err());
    }

    #[test]
    fn priority_ducking_is_limited_to_the_channel_with_an_active_higher_priority_effect() {
        let input = r#"{"end_ms":50,"channels":2,"verified_abs_flag":true,"ducking":{"attenuation":0},"effects":[{"effect":"abs","priority":10},{"effect":"engine","priority":0}],"routes":[{"effect":"abs","channel":0,"gain":0.25},{"effect":"engine","channel":0,"gain":0.25},{"effect":"engine","channel":1,"gain":0.25}],"frames":[{"time_ms":0,"speed_kmh":40,"abs":1,"rpm":4000,"max_rpm":8000}]}"#;
        let mut replay: Replay = serde_json::from_str(input).unwrap();
        let mut ducked = Vec::new();
        let peaks = render(&replay, &mut ducked).unwrap();
        assert!(peaks[0] > 0.0 && peaks[1] > 0.0);
        replay.routes.as_mut().unwrap()[1].mute = true;
        let mut expected = Vec::new();
        render(&replay, &mut expected).unwrap();
        assert_eq!(ducked, expected);
        replay.routes.as_mut().unwrap()[1].mute = false;
        replay.routes.as_mut().unwrap()[0].mute = true;
        let mut without_trigger = Vec::new();
        render(&replay, &mut without_trigger).unwrap();
        replay.ducking = None;
        let mut no_ducking = Vec::new();
        render(&replay, &mut no_ducking).unwrap();
        assert_eq!(without_trigger, no_ducking);
        replay.routes.as_mut().unwrap()[0].mute = false;
        replay.frames[0].abs = None;
        replay.ducking = Some(Ducking {
            attenuation: 0.0,
            threshold: 0.0,
        });
        let mut unavailable = Vec::new();
        render(&replay, &mut unavailable).unwrap();
        replay.ducking = None;
        let mut expected = Vec::new();
        render(&replay, &mut expected).unwrap();
        assert_eq!(unavailable, expected);
    }
}
