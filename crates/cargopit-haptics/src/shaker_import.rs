//! Inspect exported ShakeIt JSON and propose a deliberately silent candidate.
//!
//! Only supported effect gain and enabled settings are converted. The source
//! is retained; outputs, formulas, and unsupported settings require review.

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use serde::Serialize;
use serde_json::Value;

use crate::haptics_replay::{Effect, Replay};

const EFFECTS: &str = "EffectsContainers";
const CONTAINER_TYPE: &str = "ContainerType";
const FILTER: &str = "Filter";
const FILTER_TYPE: &str = "FilterType";
const OUTPUT: &str = "Output";
const OUTPUT_TYPE: &str = "OutputType";
const OUTPUT_MANAGER: &str = "OutputManager";
const CHANNEL_SETTINGS: &str = "ChannelsSettings";
const DEVICE_NAME: &str = "Name";
const DEVICE_ID: &str = "OutputId";
const EFFECT_MAPS: &str = "EffectToChannelsMapStore";
const GLOBAL_MAPS: &str = "GlobalChannelsSettings";
const MAP_STORE: &str = "MapsStore";
const MAP_RECORD_SEPARATOR: char = '|';
const MAP_FIELD_SEPARATOR: char = ';';
const MAP_MIN_FIELDS: usize = 3;
const MAP_MAX_FIELDS: usize = 6;
const FORMULA_SUFFIX: &str = "Formula";
const ENABLED: &str = "IsEnabled";
const MUTED: &str = "IsMuted";
const GAIN: &str = "Gain";
const USE_PROFILE_GAIN: &str = "UseProfileGain";
const GLOBAL_GAIN: &str = "GlobalGain";
const RPM_CONTAINER: &str = "RPMContainer";
const ABS_CONTAINER: &str = "ABSActiveEffectContainer";
const GEAR_CONTAINER: &str = "GearEffectContainer";
const SPEED_CONTAINER: &str = "SpeedContainer";
const ROAD_CONTAINER: &str = "RoadTextureContainer";
const TRACTION_CONTROL_CONTAINER: &str = "TCActiveEffectContainer";
const TRACTION_LOSS_CONTAINER: &str = "TractionLossContainer";
const IMPACT_CONTAINER: &str = "ImpactEffectContainer";
const WHEEL_LOCK_CONTAINER: &str = "WheelsLockContainer";
const WHEEL_SPIN_LOCK_CONTAINER: &str = "WheelsSpinAndLockContainer";
const WINGS_LOAD_CONTAINER: &str = "FlightsWingsLoadContainer";
const TOUCHDOWN_CONTAINER: &str = "TouchdownEffectContainer";
const JUMP_CONTAINER: &str = "JumpContainer";
const GEAR_GRINDING_CONTAINER: &str = "GearGrindingContainer";
const GEAR_MISSED_CONTAINER: &str = "GearMissedContainer";
const WHEELS_RUMBLE_CONTAINER: &str = "WheelsRumbleContainer";
const LATERAL_G_CONTAINER: &str = "LateralGforceContainer";
const ACCELERATION_G_CONTAINER: &str = "AccelerationGforceContainer";
const DECELERATION_G_CONTAINER: &str = "DecelerationGforceContainer";
const LOCALIZED_SPEED_CONTAINER: &str = "LocalizedSpeedContainer";
const GROUP_CONTAINER: &str = "GroupContainer";
const TONE_OUTPUT: &str = "ToneOutput";
const FREQUENCY_BASED_ON_PRE_FILTER: &str = "FrequencyBasedOnPreFilter";
const PERCENT_MAX: f64 = 100.0;
// These map only common gain/mute controls. Detection, output and routes
// remain provisional and are not enabled by an import.
const CANDIDATE_EFFECTS: &[(&str, Effect)] = &[
    (RPM_CONTAINER, Effect::Engine),
    (ABS_CONTAINER, Effect::Abs),
    (GEAR_CONTAINER, Effect::Gear),
    (ROAD_CONTAINER, Effect::Road),
    (SPEED_CONTAINER, Effect::Speed),
    (TRACTION_CONTROL_CONTAINER, Effect::TractionControl),
    (TRACTION_LOSS_CONTAINER, Effect::TractionLoss),
    (IMPACT_CONTAINER, Effect::Impact),
    (WHEEL_LOCK_CONTAINER, Effect::WheelLock),
    (WHEEL_SPIN_LOCK_CONTAINER, Effect::WheelSpinLock),
    (WINGS_LOAD_CONTAINER, Effect::WingLoad),
    (TOUCHDOWN_CONTAINER, Effect::Touchdown),
    (JUMP_CONTAINER, Effect::Jump),
    (GEAR_GRINDING_CONTAINER, Effect::GearGrinding),
    (GEAR_MISSED_CONTAINER, Effect::MissedGear),
    (WHEELS_RUMBLE_CONTAINER, Effect::WheelRumble),
    (LATERAL_G_CONTAINER, Effect::LateralG),
    (ACCELERATION_G_CONTAINER, Effect::LongitudinalG),
    (DECELERATION_G_CONTAINER, Effect::LongitudinalG),
    (LOCALIZED_SPEED_CONTAINER, Effect::SpeedCurving),
];
const GEAR_MODE: &str = "GearMode";
const GEAR_DISENGAGE: u64 = 0;
const GEAR_ENGAGE: u64 = 1;
const GEAR_ALWAYS: u64 = 2;
const AUTO_MAX_SPEED: &str = "AutoMaxSpeed";
const LOW_SPEED: &str = "LowSpeed";
const HIGH_SPEED: &str = "HighSpeed";
const MAX_SPEED_PERCENT: &str = "MaxSpeedPercent";
const CURVATURE: &str = "Curvature";
const ONLY_IN_TURNS: &str = "OnlyInTurns";

#[derive(Clone, Debug, Serialize)]
pub struct ImportDiagnostic {
    pub path: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct InspectedEffect {
    pub path: String,
    pub container_type: Option<String>,
    pub source_enabled: Option<bool>,
    pub source_muted: Option<bool>,
    pub filter_type: Option<String>,
    pub output_type: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct InspectedFormula {
    pub path: String,
    pub source: Value,
    pub enabled: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct InspectedOutput {
    pub path: String,
    pub source_id: String,
    pub source_name: Option<String>,
    pub source_enabled: Option<bool>,
    pub mapped_sink: Option<String>,
    pub effect_maps: Option<Value>,
    pub global_maps: Option<Value>,
    /// Explicit serialized channel maps, decoded for review, never activated.
    pub decoded_maps: Vec<InspectedChannelMap>,
    pub routes_enabled: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct InspectedChannelMap {
    pub path: String,
    pub channels: Vec<InspectedChannel>,
}

#[derive(Clone, Debug, Serialize)]
pub struct InspectedChannel {
    pub index: u32,
    pub enabled: bool,
    pub gain_percent: f64,
    pub name: Option<String>,
    pub frequency: Option<u32>,
    pub only_when_pressed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ImportReport {
    /// Original JSON is retained, including all unknown fields and settings.
    pub original: Value,
    /// External ShakeIt global gain supplied by the operator, if any.
    pub inherited_global_gain_percent: Option<f64>,
    pub effects: Vec<InspectedEffect>,
    pub formulas: Vec<InspectedFormula>,
    pub outputs: Vec<InspectedOutput>,
    pub diagnostics: Vec<ImportDiagnostic>,
    /// Replay settings are deliberately unrouted and require review.
    pub candidate_settings: Value,
}

fn text(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_owned)
}

fn nested_type(value: Option<&Value>, type_key: &str) -> Option<String> {
    text(
        value
            .and_then(Value::as_object)
            .and_then(|v| v.get(type_key)),
    )
}

fn diagnostic(report: &mut ImportReport, path: String, message: &str) {
    report.diagnostics.push(ImportDiagnostic {
        path,
        message: message.to_owned(),
    });
}

fn inspect_effects(report: &mut ImportReport, root: &Value) -> io::Result<()> {
    let effects = root.get(EFFECTS).and_then(Value::as_array).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "profile requires an EffectsContainers array",
        )
    })?;
    let mut pending = vec![(format!("$.{EFFECTS}"), effects)];
    while let Some((parent, effects)) = pending.pop() {
        for (index, effect) in effects.iter().enumerate() {
            let path = format!("{parent}[{index}]");
            let Some(object) = effect.as_object() else {
                diagnostic(
                    report,
                    path,
                    "effect entry is not an object and was not converted",
                );
                continue;
            };
            report.effects.push(InspectedEffect {
                path: path.clone(),
                container_type: text(object.get(CONTAINER_TYPE)),
                source_enabled: object.get(ENABLED).and_then(Value::as_bool),
                source_muted: object.get(MUTED).and_then(Value::as_bool),
                filter_type: nested_type(object.get(FILTER), FILTER_TYPE),
                output_type: nested_type(object.get(OUTPUT), OUTPUT_TYPE),
            });
            diagnostic(
                report,
                path.clone(),
                "filter, output, and other effect settings require review; effect conversion is reported separately",
            );
            for (key, value) in object {
                if key.ends_with(FORMULA_SUFFIX) {
                    let formula_path = format!("{path}.{key}");
                    report.formulas.push(InspectedFormula {
                        path: formula_path.clone(),
                        source: value.clone(),
                        enabled: false,
                    });
                    diagnostic(
                        report,
                        formula_path,
                        "formula retained but not evaluated or enabled",
                    );
                }
            }
            if let Some(children) = object.get(EFFECTS) {
                if let Some(children) = children.as_array() {
                    pending.push((format!("{path}.{EFFECTS}"), children));
                } else {
                    diagnostic(
                        report,
                        format!("{path}.{EFFECTS}"),
                        "nested effects are not an array and were not converted",
                    );
                }
            }
        }
    }
    Ok(())
}

fn percent(value: Option<&Value>) -> Option<f64> {
    value
        .and_then(Value::as_f64)
        .filter(|number| number.is_finite() && (0.0..=PERCENT_MAX).contains(number))
        .map(|number| number / PERCENT_MAX)
}

struct CandidateEntry<'a> {
    value: &'a Value,
    path: String,
    ancestors: Vec<(&'a Value, String)>,
}

fn collect_candidates(entries: &[Value]) -> Vec<CandidateEntry<'_>> {
    let mut result = Vec::new();
    let mut pending = vec![(format!("$.{EFFECTS}"), entries, Vec::new())];
    while let Some((parent, entries, ancestors)) = pending.pop() {
        for (index, value) in entries.iter().enumerate() {
            let path = format!("{parent}[{index}]");
            result.push(CandidateEntry {
                value,
                path: path.clone(),
                ancestors: ancestors.clone(),
            });
            if let Some(children) = value.get(EFFECTS).and_then(Value::as_array) {
                let mut child_ancestors = ancestors.clone();
                child_ancestors.push((value, path.clone()));
                pending.push((
                    format!("{path}.{EFFECTS}"),
                    children.as_slice(),
                    child_ancestors,
                ));
            }
        }
    }
    result
}

// ShakeIt omits IsMuted when false; an explicit non-boolean remains invalid.
fn muted(value: &Value) -> Option<bool> {
    match value.get(MUTED) {
        None => Some(false),
        Some(value) => value.as_bool(),
    }
}

fn candidate_group(
    report: &mut ImportReport,
    entry: &CandidateEntry<'_>,
    target: &str,
) -> Option<Value> {
    if entry.ancestors.is_empty() {
        return None;
    }
    let mut gain = 1.0;
    let mut mute = false;
    for (group, path) in &entry.ancestors {
        let valid_type = group.get(CONTAINER_TYPE).and_then(Value::as_str) == Some(GROUP_CONTAINER);
        let values = (
            percent(group.get(GAIN)),
            group.get(ENABLED).and_then(Value::as_bool),
            muted(group),
        );
        let (Some(group_gain), Some(enabled), Some(group_muted)) = values else {
            diagnostic(
                report,
                path.clone(),
                "group controls are missing or invalid; nested effect not converted",
            );
            return None;
        };
        if !valid_type {
            diagnostic(
                report,
                path.clone(),
                "conditional or unknown group is not converted",
            );
            return None;
        }
        gain *= group_gain;
        mute |= !enabled || group_muted;
    }
    Some(serde_json::json!({"name": format!("import-{target}"), "gain": gain, "mute": mute}))
}

fn candidate_effect(
    report: &mut ImportReport,
    entries: &[CandidateEntry<'_>],
    source_type: &str,
    target: &str,
) -> Option<(Value, Option<Value>, Option<Value>)> {
    let matches: Vec<_> = entries
        .iter()
        .filter(|entry| {
            entry.value.get(CONTAINER_TYPE).and_then(Value::as_str) == Some(source_type)
        })
        .collect();
    if matches.is_empty() {
        return None;
    }
    if matches.len() != 1 {
        diagnostic(
            report,
            format!("$.{EFFECTS}"),
            "duplicate supported effect type; no instance converted",
        );
        return None;
    }
    let entry = matches[0];
    let path = entry.path.clone();
    let (Some(gain), Some(enabled), Some(muted)) = (
        percent(entry.value.get(GAIN)),
        entry.value.get(ENABLED).and_then(Value::as_bool),
        muted(entry.value),
    ) else {
        diagnostic(
            report,
            path,
            "effect requires valid Gain, IsEnabled and IsMuted; not converted",
        );
        return None;
    };
    let group = candidate_group(report, entry, target);
    if !entry.ancestors.is_empty() && group.is_none() {
        return None;
    }
    diagnostic(
        report,
        path,
        "effect gain and enabled state converted; response, filters and routes remain unverified",
    );
    let mut effect = serde_json::json!({"effect": target, "gain": gain, "mute": !enabled || muted});
    if let Some(group) = &group {
        effect["group"] = group["name"].clone();
    }
    let shaping = if source_type == RPM_CONTAINER {
        candidate_engine_shaping(report, entry.value, &entry.path)
    } else {
        None
    };
    Some((effect, group, shaping))
}

// ToneOutput can select whether its frequency follows the value before or
// after its response filter. Other output settings still need conversion.
fn candidate_engine_shaping(report: &mut ImportReport, entry: &Value, path: &str) -> Option<Value> {
    let output = entry.get(OUTPUT)?;
    if output.get(OUTPUT_TYPE).and_then(Value::as_str) != Some(TONE_OUTPUT) {
        return None;
    }
    let value = output.get(FREQUENCY_BASED_ON_PRE_FILTER)?;
    let Some(pre_filter) = value.as_bool() else {
        diagnostic(
            report,
            format!("{path}.{OUTPUT}.{FREQUENCY_BASED_ON_PRE_FILTER}"),
            "pitch source is not a boolean and was not converted",
        );
        return None;
    };
    let source = if pre_filter {
        "pre_shape"
    } else {
        "post_shape"
    };
    Some(serde_json::json!({"pitch_source": source}))
}

fn candidate_gear_mode(
    report: &mut ImportReport,
    entry: &CandidateEntry<'_>,
) -> Option<&'static str> {
    let value = entry.value.get(GEAR_MODE)?;
    // ShakeIt's exported GearMode is an enum: 0=disengage, 1=engage, 2=both.
    let mode = match (value.as_u64(), value.as_str()) {
        (Some(GEAR_DISENGAGE), _) | (_, Some("WhenDesengagingGear")) => Some("disengage"),
        (Some(GEAR_ENGAGE), _) | (_, Some("WhenEngagingGear")) => Some("engage"),
        (Some(GEAR_ALWAYS), _) | (_, Some("Always")) => Some("always"),
        _ => None,
    };
    if mode.is_none() {
        diagnostic(
            report,
            format!("{}.{GEAR_MODE}", entry.path),
            "unknown gear mode retained without conversion",
        );
    }
    mode
}

fn candidate_speed_band(report: &mut ImportReport, entry: &CandidateEntry<'_>) -> Option<Value> {
    if entry.value.get(AUTO_MAX_SPEED).and_then(Value::as_bool) != Some(false) {
        diagnostic(
            report,
            format!("{}.{AUTO_MAX_SPEED}", entry.path),
            "automatic or unspecified maximum speed is not converted",
        );
        return None;
    }
    let low = entry.value.get(LOW_SPEED).and_then(Value::as_f64);
    let high = entry.value.get(HIGH_SPEED).and_then(Value::as_f64);
    let (Some(low), Some(high)) = (low, high) else {
        diagnostic(
            report,
            entry.path.clone(),
            "manual speed band is missing or invalid",
        );
        return None;
    };
    if !low.is_finite() || !high.is_finite() || low < 0.0 || high <= low {
        diagnostic(
            report,
            entry.path.clone(),
            "manual speed band is missing or invalid",
        );
        return None;
    }
    Some(serde_json::json!({"min_kmh": low, "max_kmh": high}))
}

fn candidate_speed_curving(report: &mut ImportReport, entry: &CandidateEntry<'_>) -> Option<Value> {
    let low = entry.value.get(LOW_SPEED).and_then(Value::as_f64);
    let high = entry.value.get(HIGH_SPEED).and_then(Value::as_f64);
    let percent = entry.value.get(MAX_SPEED_PERCENT).and_then(Value::as_f64);
    let curvature = entry.value.get(CURVATURE).and_then(Value::as_f64);
    let auto = entry.value.get(AUTO_MAX_SPEED).and_then(Value::as_bool);
    let only_in_turns = entry.value.get(ONLY_IN_TURNS).and_then(Value::as_bool);
    let (Some(low), Some(high), Some(percent), Some(curvature), Some(auto), Some(only_in_turns)) =
        (low, high, percent, curvature, auto, only_in_turns)
    else {
        diagnostic(
            report,
            entry.path.clone(),
            "localized speed settings are missing or invalid; defaults retained",
        );
        return None;
    };
    let band_valid = low.is_finite()
        && high.is_finite()
        && low >= 0.0
        && high >= 0.0
        && percent.is_finite()
        && (0.0..=100.0).contains(&percent)
        && curvature.is_finite()
        && (0.0..=100.0).contains(&curvature);
    if !band_valid {
        diagnostic(
            report,
            entry.path.clone(),
            "localized speed settings are missing or invalid; defaults retained",
        );
        return None;
    }
    Some(serde_json::json!({
        "low_speed": low,
        "high_speed": high,
        "auto_max_speed": auto,
        "max_speed_percent": percent,
        "only_in_turns": only_in_turns,
        "curvature": curvature,
    }))
}

fn make_candidate(
    report: &mut ImportReport,
    root: &Value,
    inherited_gain: Option<f64>,
) -> io::Result<Value> {
    let entries = root.get(EFFECTS).and_then(Value::as_array).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "profile requires an EffectsContainers array",
        )
    })?;
    let entries = collect_candidates(entries);
    let mut effects = Vec::new();
    let mut groups = Vec::new();
    let mut shaping = serde_json::Map::new();
    let mut gear_mode = None;
    let mut speed_band = None;
    let mut speed_curving = None;
    // Two containers may target the same effect (acceleration and
    // deceleration G-force both convert to longitudinal_g). When that
    // happens neither instance is converted, mirroring the per-type
    // duplicate rule.
    let mut claimed: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for &(source, effect) in CANDIDATE_EFFECTS {
        let target = serde_json::to_value(effect)
            .map_err(io::Error::other)?
            .as_str()
            .ok_or_else(|| io::Error::other("invalid effect name"))?
            .to_owned();
        let present = entries
            .iter()
            .any(|entry| entry.value.get(CONTAINER_TYPE).and_then(Value::as_str) == Some(source));
        if present {
            claimed.entry(target).or_default().push(source);
        }
    }
    let mut collided: BTreeSet<String> = BTreeSet::new();
    for (target, sources) in &claimed {
        if sources.len() > 1 {
            let message = format!(
                "containers {} all target {target}; no instance converted",
                sources.join(" and ")
            );
            diagnostic(report, format!("$.{EFFECTS}"), &message);
            collided.insert(target.clone());
        }
    }
    for &(source, effect) in CANDIDATE_EFFECTS {
        let encoded = serde_json::to_value(effect).map_err(io::Error::other)?;
        let target = encoded
            .as_str()
            .ok_or_else(|| io::Error::other("invalid effect name"))?;
        if collided.contains(target) {
            continue;
        }
        if let Some((effect, group, shape)) = candidate_effect(report, &entries, source, target) {
            effects.push(effect);
            if let Some(group) = group {
                groups.push(group);
            }
            if let Some(shape) = shape {
                shaping.insert(target.to_owned(), shape);
            }
            if let Some(entry) = entries.iter().find(|entry| {
                entry.value.get(CONTAINER_TYPE).and_then(Value::as_str) == Some(source)
            }) {
                if source == GEAR_CONTAINER {
                    gear_mode = candidate_gear_mode(report, entry);
                } else if source == SPEED_CONTAINER {
                    speed_band = candidate_speed_band(report, entry);
                } else if source == LOCALIZED_SPEED_CONTAINER {
                    speed_curving = candidate_speed_curving(report, entry);
                }
            }
        }
    }
    let mut candidate = serde_json::json!({"routes": [], "effects": effects, "groups": groups});
    if let Some(mode) = gear_mode {
        candidate["gear_mode"] = mode.into();
    }
    if let Some(band) = speed_band {
        candidate["speed"] = band;
    }
    if let Some(settings) = speed_curving {
        candidate["speed_curving"] = settings;
    }
    if !shaping.is_empty() {
        candidate["shaping"] = Value::Object(shaping);
    }
    match (root.get(USE_PROFILE_GAIN).and_then(Value::as_bool), percent(root.get(GLOBAL_GAIN)), inherited_gain) {
        (Some(true), Some(gain), _) => candidate["profile_gain"] = gain.into(),
        (Some(false), _, Some(gain)) => candidate["profile_gain"] = (gain / PERCENT_MAX).into(),
        _ => diagnostic(report, format!("$.{GLOBAL_GAIN}"), "effective global gain unavailable or invalid; candidate is unrouted and requires review"),
    }
    let mut validation = candidate.clone();
    validation["end_ms"] = 1.into();
    validation["frames"] = serde_json::json!([{"time_ms":0}]);
    let replay: Replay = serde_json::from_value(validation).map_err(io::Error::other)?;
    replay
        .validate()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidData, message))?;
    Ok(candidate)
}

fn decode_channel(record: &str) -> Result<InspectedChannel, &'static str> {
    let fields: Vec<_> = record.split(MAP_FIELD_SEPARATOR).collect();
    if !(MAP_MIN_FIELDS..=MAP_MAX_FIELDS).contains(&fields.len()) {
        return Err("invalid channel field count");
    }
    let index = fields[0].parse().map_err(|_| "invalid channel index")?;
    let enabled = match fields[1] {
        "0" => false,
        "1" => true,
        _ => return Err("invalid channel enabled flag"),
    };
    let gain_percent: f64 = fields[2].parse().map_err(|_| "invalid channel gain")?;
    if !gain_percent.is_finite() || gain_percent < 0.0 {
        return Err("invalid channel gain");
    }
    let name = fields
        .get(3)
        .filter(|name| !name.is_empty())
        .map(|name| (*name).to_owned());
    let frequency = match fields.get(4).filter(|value| !value.is_empty()) {
        Some(value) => Some(
            value
                .parse::<u32>()
                .map_err(|_| "invalid channel frequency")?,
        ),
        None => None,
    }
    .filter(|value| *value > 0);
    let only_when_pressed = match fields.get(5).filter(|value| !value.is_empty()) {
        Some(value) if value.eq_ignore_ascii_case("true") => true,
        Some(value) if value.eq_ignore_ascii_case("false") => false,
        Some(_) => return Err("invalid channel button condition"),
        None => false,
    };
    Ok(InspectedChannel {
        index,
        enabled,
        gain_percent,
        name,
        frequency,
        only_when_pressed,
    })
}

fn decode_map(value: &Value) -> Result<Vec<InspectedChannel>, &'static str> {
    let source = value.as_str().ok_or("channel map is not a string")?;
    let mut channels = Vec::new();
    let mut indexes = BTreeSet::new();
    for record in source
        .split(MAP_RECORD_SEPARATOR)
        .filter(|record| !record.trim().is_empty())
    {
        let channel = decode_channel(record)?;
        if !indexes.insert(channel.index) {
            return Err("duplicate channel index");
        }
        channels.push(channel);
    }
    Ok(channels)
}

fn inspect_maps(report: &mut ImportReport, root: &Value, path: String) -> Vec<InspectedChannelMap> {
    let mut maps = Vec::new();
    let mut pending = vec![(path, root)];
    while let Some((path, value)) = pending.pop() {
        let Some(object) = value.as_object() else {
            diagnostic(
                report,
                path,
                "channel map structure is not an object and was retained without decoding",
            );
            continue;
        };
        for (key, value) in object {
            let child_path = format!("{path}[{key:?}]");
            if key == MAP_STORE {
                match decode_map(value) {
                    Ok(channels) => maps.push(InspectedChannelMap {
                        path: child_path,
                        channels,
                    }),
                    Err(reason) => diagnostic(
                        report,
                        child_path,
                        &format!("{reason}; map retained without decoding"),
                    ),
                }
            } else if value.is_object() {
                pending.push((child_path, value));
            }
        }
    }
    maps.sort_by(|left, right| left.path.cmp(&right.path));
    maps
}

fn inspect_outputs(report: &mut ImportReport, root: &Value, mappings: &BTreeMap<String, String>) {
    let Some(manager) = root.get(OUTPUT_MANAGER) else {
        diagnostic(
            report,
            format!("$.{OUTPUT_MANAGER}"),
            "no output settings supplied; no routes can be resolved",
        );
        return;
    };
    let Some(channels) = manager.get(CHANNEL_SETTINGS).and_then(Value::as_object) else {
        diagnostic(
            report,
            format!("$.{OUTPUT_MANAGER}.{CHANNEL_SETTINGS}"),
            "output channel settings unavailable or invalid; no routes can be resolved",
        );
        return;
    };
    let mut seen = BTreeSet::new();
    for (id, value) in channels {
        let path = format!("$.{OUTPUT_MANAGER}.{CHANNEL_SETTINGS}[{id:?}]");
        let Some(object) = value.as_object() else {
            diagnostic(
                report,
                path,
                "output entry is not an object and was not converted",
            );
            continue;
        };
        seen.insert(id.as_str());
        let mapped_sink = mappings
            .get(id)
            .filter(|sink| !sink.trim().is_empty())
            .cloned();
        if mapped_sink.is_none() {
            diagnostic(
                report,
                path.clone(),
                "Windows output has no explicit sink mapping; routes remain disabled",
            );
        } else {
            diagnostic(report, path.clone(), "sink mapping recorded; effect and channel maps require review, so routes remain disabled");
        }
        if object
            .get(DEVICE_ID)
            .and_then(Value::as_str)
            .is_some_and(|output_id| output_id != id)
        {
            diagnostic(
                report,
                path.clone(),
                "output ID differs from its settings key; mapping uses the settings key",
            );
        }
        let mut decoded_maps = Vec::new();
        for key in [EFFECT_MAPS, GLOBAL_MAPS] {
            if let Some(value) = object.get(key) {
                decoded_maps.extend(inspect_maps(report, value, format!("{path}.{key}")));
            }
        }
        report.outputs.push(InspectedOutput {
            path,
            source_id: id.clone(),
            source_name: text(object.get(DEVICE_NAME)),
            source_enabled: object.get(ENABLED).and_then(Value::as_bool),
            mapped_sink,
            effect_maps: object.get(EFFECT_MAPS).cloned(),
            global_maps: object.get(GLOBAL_MAPS).cloned(),
            decoded_maps,
            routes_enabled: false,
        });
    }
    for id in mappings.keys().filter(|id| !seen.contains(id.as_str())) {
        diagnostic(
            report,
            format!("mapping[{id:?}]"),
            "mapping does not match an output settings key",
        );
    }
}

/// Inspect a ShakeIt profile and record optional mappings by exact Windows output
/// settings key. The candidate converts a limited set of effect controls but
/// contains no active routes; formulas and output mappings remain disabled.
pub fn inspect_profile(
    original: Value,
    mappings: &BTreeMap<String, String>,
) -> io::Result<ImportReport> {
    inspect_profile_with_inherited_gain(original, mappings, None)
}

/// Optionally supply the source application's global gain when the profile
/// inherits it. The value is a percentage, as in ShakeIt's settings.
pub fn inspect_profile_with_inherited_gain(
    original: Value,
    mappings: &BTreeMap<String, String>,
    inherited_gain: Option<f64>,
) -> io::Result<ImportReport> {
    if !original.is_object() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "profile must be a JSON object",
        ));
    }
    if inherited_gain.is_some_and(|gain| !gain.is_finite() || !(0.0..=PERCENT_MAX).contains(&gain))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "inherited global gain must be a finite percentage in [0,100]",
        ));
    }
    let mut report = ImportReport {
        original: original.clone(),
        inherited_global_gain_percent: inherited_gain,
        effects: Vec::new(),
        formulas: Vec::new(),
        outputs: Vec::new(),
        diagnostics: Vec::new(),
        candidate_settings: Value::Null,
    };
    inspect_effects(&mut report, &original)?;
    inspect_outputs(&mut report, &original, mappings);
    report.candidate_settings = make_candidate(&mut report, &original, inherited_gain)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn converts_additional_effect_controls_from_synthetic_fixture_without_routes() {
        let input: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/shakeit-import-synthetic.json"
        ))
        .unwrap();
        let report = inspect_profile(input.clone(), &BTreeMap::new()).unwrap();
        assert_eq!(report.original, input);
        assert_eq!(report.candidate_settings["routes"], json!([]));
        assert_eq!(report.candidate_settings["gear_mode"], "engage");
        assert_eq!(
            report.candidate_settings["speed"],
            json!({"min_kmh":15.0,"max_kmh":150.0})
        );
        assert_eq!(
            report.candidate_settings["effects"],
            json!([
                {"effect":"gear","gain":0.4,"mute":false},
                {"effect":"road","gain":0.7,"mute":true},
                {"effect":"speed","gain":0.5,"mute":false},
                {"effect":"traction_control","gain":0.6,"mute":true},
                {"effect":"traction_loss","gain":0.9,"mute":false},
                {"effect":"impact","gain":0.8,"mute":false},
                {"effect":"wheel_lock","gain":0.3,"mute":false},
                {"effect":"wheel_spin_lock","gain":0.25,"mute":false}
            ])
        );
        assert!(report.outputs.iter().all(|output| !output.routes_enabled));
        let mut candidate = report.candidate_settings;
        candidate["end_ms"] = json!(50);
        candidate["frames"] = json!([{"time_ms":0,"speed_kmh":60,"gear":1}]);
        let replay: Replay = serde_json::from_value(candidate).unwrap();
        assert_eq!(
            crate::haptics_replay::render(&replay, &mut Vec::new()).unwrap(),
            [0.0]
        );
    }

    #[test]
    fn converts_explicit_gear_modes_and_only_manual_valid_speed_bands() {
        for (source, expected) in [
            (json!(0), "disengage"),
            (json!(1), "engage"),
            (json!(2), "always"),
            (json!("WhenEngagingGear"), "engage"),
        ] {
            let input = json!({"EffectsContainers":[{"ContainerType":"GearEffectContainer", "IsEnabled":true, "Gain":100, "GearMode":source}]});
            let report = inspect_profile(input, &BTreeMap::new()).unwrap();
            assert_eq!(report.candidate_settings["gear_mode"], expected);
        }
        for mode in [json!(3), json!(-1), json!("unsupported"), json!(true)] {
            let input = json!({"EffectsContainers":[{"ContainerType":"GearEffectContainer", "IsEnabled":true, "Gain":100, "GearMode":mode}]});
            let report = inspect_profile(input, &BTreeMap::new()).unwrap();
            assert!(report.candidate_settings.get("gear_mode").is_none());
            assert!(report
                .diagnostics
                .iter()
                .any(|entry| entry.path.ends_with(GEAR_MODE)));
        }
        for (auto, low, high) in [
            (json!(true), json!(5), json!(120)),
            (json!(null), json!(5), json!(120)),
            (json!(false), json!(120), json!(5)),
            (json!(false), json!(-1), json!(5)),
            (json!(false), json!("5"), json!(120)),
        ] {
            let input = json!({"EffectsContainers":[{"ContainerType":"SpeedContainer", "IsEnabled":true, "Gain":100, "AutoMaxSpeed":auto, "LowSpeed":low, "HighSpeed":high}]});
            let report = inspect_profile(input, &BTreeMap::new()).unwrap();
            assert!(report.candidate_settings.get("speed").is_none());
            assert_eq!(report.candidate_settings["routes"], json!([]));
            assert!(report
                .diagnostics
                .iter()
                .any(|entry| entry.message.contains("speed")));
        }
        let duplicate = json!({"EffectsContainers":[
            {"ContainerType":"SpeedContainer", "IsEnabled":true, "Gain":100, "AutoMaxSpeed":false, "LowSpeed":5, "HighSpeed":120},
            {"ContainerType":"SpeedContainer", "IsEnabled":true, "Gain":100, "AutoMaxSpeed":false, "LowSpeed":10, "HighSpeed":200}
        ]});
        let report = inspect_profile(duplicate, &BTreeMap::new()).unwrap();
        assert!(report.candidate_settings.get("speed").is_none());
        assert_eq!(report.candidate_settings["effects"], json!([]));
    }

    #[test]
    fn converts_explicit_supported_effect_controls_to_silent_candidate() {
        let input = json!({"UseProfileGain":true,"GlobalGain":40,"EffectsContainers":[
            {"ContainerType":"RPMContainer","Gain":20,"IsEnabled":true,"IsMuted":false,"Filter":{"Unknown":1}},
            {"ContainerType":"ABSActiveEffectContainer","Gain":100,"IsEnabled":false,"IsMuted":false},
            {"ContainerType":"Unknown","Gain":80,"FrontLeftFormula":{"Expression":"42"}},
            {"ContainerType":"GroupContainer","EffectsContainers":[{"ContainerType":"GearShiftContainer","Gain":70,"IsEnabled":true,"IsMuted":false}]}
        ]});
        let report = inspect_profile(input.clone(), &BTreeMap::new()).unwrap();
        assert_eq!(report.original, input);
        assert_eq!(report.candidate_settings["routes"], json!([]));
        assert_eq!(report.candidate_settings["profile_gain"], 0.4);
        assert_eq!(
            report.candidate_settings["effects"],
            json!([
                {"effect":"engine","gain":0.2,"mute":false},
                {"effect":"abs","gain":1.0,"mute":true}
            ])
        );
        assert!(!report.formulas[0].enabled);
        let mut replay = report.candidate_settings.clone();
        replay["end_ms"] = json!(50);
        replay["frames"] = json!([{"time_ms":0,"rpm":4000,"max_rpm":8000,"abs":1,"speed_kmh":50}]);
        let replay: Replay = serde_json::from_value(replay).unwrap();
        assert_eq!(
            crate::haptics_replay::render(&replay, &mut Vec::new()).unwrap(),
            [0.0]
        );
    }

    #[test]
    fn converts_unconditional_group_gain_and_mute_with_omitted_false_flags() {
        let input = json!({"EffectsContainers":[
            {"ContainerType":"GroupContainer","Gain":50,"IsEnabled":true,"EffectsContainers":[
                {"ContainerType":"GroupContainer","Gain":40,"IsEnabled":true,"IsMuted":true,"EffectsContainers":[
                    {"ContainerType":"RPMContainer","Gain":20,"IsEnabled":true}
                ]}
            ]}
        ]});
        let report = inspect_profile(input, &BTreeMap::new()).unwrap();
        assert_eq!(
            report.candidate_settings["effects"],
            json!([{"effect":"engine","gain":0.2,"mute":false,"group":"import-engine"}])
        );
        assert!(
            (report.candidate_settings["groups"][0]["gain"]
                .as_f64()
                .unwrap()
                - 0.2)
                .abs()
                < 1e-9
        );
        assert_eq!(report.candidate_settings["groups"][0]["mute"], true);
        assert_eq!(report.candidate_settings["routes"], json!([]));
        let mut replay = report.candidate_settings.clone();
        replay["end_ms"] = json!(50);
        replay["frames"] = json!([{"time_ms":0,"rpm":4000,"max_rpm":8000}]);
        replay["routes"] = json!([{"effect":"engine","channel":0}]);
        let muted: Replay = serde_json::from_value(replay.clone()).unwrap();
        assert_eq!(
            crate::haptics_replay::render(&muted, &mut Vec::new()).unwrap(),
            [0.0]
        );
        replay["groups"][0]["mute"] = json!(false);
        let unmuted: Replay = serde_json::from_value(replay).unwrap();
        let peak = crate::haptics_replay::render(&unmuted, &mut Vec::new()).unwrap()[0];
        assert!((peak - 0.02).abs() < 0.001);
    }

    #[test]
    fn rejects_conditional_invalid_and_duplicate_nested_effects() {
        let conditional = json!({"EffectsContainers":[
            {"ContainerType":"BrakePressedGroupContainer","Gain":100,"IsEnabled":true,"EffectsContainers":[
                {"ContainerType":"RPMContainer","Gain":20,"IsEnabled":true}
            ]}
        ]});
        let report = inspect_profile(conditional, &BTreeMap::new()).unwrap();
        assert_eq!(report.candidate_settings["effects"], json!([]));
        assert!(report
            .diagnostics
            .iter()
            .any(|entry| entry.message.contains("conditional")));
        let invalid = json!({"EffectsContainers":[
            {"ContainerType":"GroupContainer","Gain":50,"IsEnabled":true,"IsMuted":"false","EffectsContainers":[
                {"ContainerType":"RPMContainer","Gain":20,"IsEnabled":true}
            ]}
        ]});
        let report = inspect_profile(invalid, &BTreeMap::new()).unwrap();
        assert_eq!(report.candidate_settings["effects"], json!([]));
        let duplicate = json!({"EffectsContainers":[
            {"ContainerType":"RPMContainer","Gain":20,"IsEnabled":true},
            {"ContainerType":"GroupContainer","Gain":100,"IsEnabled":true,"EffectsContainers":[
                {"ContainerType":"RPMContainer","Gain":20,"IsEnabled":true}
            ]}
        ]});
        let report = inspect_profile(duplicate, &BTreeMap::new()).unwrap();
        assert_eq!(report.candidate_settings["effects"], json!([]));
        assert!(report
            .diagnostics
            .iter()
            .any(|entry| entry.message.contains("duplicate")));
    }

    #[test]
    fn ambiguous_and_invalid_supported_effects_stay_unconverted() {
        let input = json!({"UseProfileGain":false,"GlobalGain":80,"EffectsContainers":[
            {"ContainerType":"RPMContainer","Gain":20,"IsEnabled":true,"IsMuted":false},
            {"ContainerType":"RPMContainer","Gain":80,"IsEnabled":true,"IsMuted":false},
            {"ContainerType":"ABSActiveEffectContainer","Gain":101,"IsEnabled":true,"IsMuted":false}
        ]});
        let report = inspect_profile(input, &BTreeMap::new()).unwrap();
        assert_eq!(report.candidate_settings["effects"], json!([]));
        assert!(report.candidate_settings.get("profile_gain").is_none());
        assert!(report
            .diagnostics
            .iter()
            .any(|entry| entry.message.contains("duplicate")));
        assert!(report
            .diagnostics
            .iter()
            .any(|entry| entry.message.contains("valid Gain")));
        assert!(report
            .diagnostics
            .iter()
            .any(|entry| entry.message.contains("global gain unavailable")));
    }

    #[test]
    fn zero_gain_and_muted_state_are_preserved() {
        let input = json!({"UseProfileGain":true,"GlobalGain":0,"EffectsContainers":[
            {"ContainerType":"RPMContainer","Gain":0,"IsEnabled":true,"IsMuted":true},
            {"ContainerType":"ABSActiveEffectContainer","Gain":100,"IsEnabled":true,"IsMuted":false}
        ]});
        let report = inspect_profile(input, &BTreeMap::new()).unwrap();
        assert_eq!(report.candidate_settings["profile_gain"], 0.0);
        assert_eq!(report.candidate_settings["effects"][0]["gain"], 0.0);
        assert_eq!(report.candidate_settings["effects"][0]["mute"], true);
        assert_eq!(report.candidate_settings["effects"][1]["mute"], false);
    }

    #[test]
    fn converts_new_effect_containers_as_unrouted_candidates() {
        let input = json!({"EffectsContainers":[
            {"ContainerType":"FlightsWingsLoadContainer","Gain":60,"IsEnabled":true,"IsMuted":false},
            {"ContainerType":"TouchdownEffectContainer","Gain":60,"IsEnabled":true,"IsMuted":false},
            {"ContainerType":"JumpContainer","Gain":60,"IsEnabled":true,"IsMuted":false},
            {"ContainerType":"GearGrindingContainer","Gain":60,"IsEnabled":false,"IsMuted":false},
            {"ContainerType":"GearMissedContainer","Gain":60,"IsEnabled":true,"IsMuted":true},
            {"ContainerType":"WheelsRumbleContainer","Gain":60,"IsEnabled":true,"IsMuted":false},
            {"ContainerType":"InterhapticsWheelsRumbleContainer","Gain":60,"IsEnabled":true,"IsMuted":false}
        ]});
        let report = inspect_profile(input, &BTreeMap::new()).unwrap();
        let effects = report.candidate_settings["effects"].as_array().unwrap();
        let names: Vec<&str> = effects
            .iter()
            .map(|effect| effect["effect"].as_str().unwrap())
            .collect();
        // The Interhaptics rumble variant has no tone output and stays unconverted.
        assert_eq!(
            names,
            [
                "wing_load",
                "touchdown",
                "jump",
                "gear_grinding",
                "missed_gear",
                "wheel_rumble"
            ]
        );
        assert!(effects.iter().all(|effect| effect["gain"] == 0.6));
        assert_eq!(effects[3]["mute"], true);
        assert_eq!(effects[4]["mute"], true);
        assert_eq!(report.candidate_settings["routes"], json!([]));
    }

    #[test]
    fn converts_gforce_containers_and_reports_target_collisions() {
        // Each G-force container converts on its own.
        for (container, expected) in [
            ("LateralGforceContainer", "lateral_g"),
            ("AccelerationGforceContainer", "longitudinal_g"),
            ("DecelerationGforceContainer", "longitudinal_g"),
        ] {
            let input = json!({"EffectsContainers":[
                {"ContainerType":container,"Gain":70,"IsEnabled":true,"IsMuted":false}
            ]});
            let report = inspect_profile(input, &BTreeMap::new()).unwrap();
            assert_eq!(
                report.candidate_settings["effects"],
                json!([{"effect":expected,"gain":0.7,"mute":false}]),
                "{container}"
            );
        }
        // Distinct targets convert together.
        let input = json!({"EffectsContainers":[
            {"ContainerType":"LateralGforceContainer","Gain":70,"IsEnabled":true,"IsMuted":false},
            {"ContainerType":"AccelerationGforceContainer","Gain":70,"IsEnabled":true,"IsMuted":false}
        ]});
        let report = inspect_profile(input, &BTreeMap::new()).unwrap();
        let names: Vec<&str> = report.candidate_settings["effects"]
            .as_array()
            .unwrap()
            .iter()
            .map(|effect| effect["effect"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["lateral_g", "longitudinal_g"]);
        // Acceleration and deceleration both target longitudinal_g: neither converts.
        let input = json!({"EffectsContainers":[
            {"ContainerType":"AccelerationGforceContainer","Gain":70,"IsEnabled":true,"IsMuted":false},
            {"ContainerType":"DecelerationGforceContainer","Gain":70,"IsEnabled":true,"IsMuted":false}
        ]});
        let report = inspect_profile(input, &BTreeMap::new()).unwrap();
        assert_eq!(report.candidate_settings["effects"], json!([]));
        assert!(report
            .diagnostics
            .iter()
            .any(|entry| entry.message.contains("longitudinal_g")
                && entry.message.contains("no instance converted")));
    }

    #[test]
    fn converts_localized_speed_container_with_settings() {
        let input = json!({"EffectsContainers":[{
            "ContainerType":"LocalizedSpeedContainer","Gain":70,"IsEnabled":true,"IsMuted":false,
            "LowSpeed":5,"HighSpeed":120,"AutoMaxSpeed":true,"MaxSpeedPercent":90.0,
            "OnlyInTurns":false,"Curvature":50
        }]});
        let report = inspect_profile(input, &BTreeMap::new()).unwrap();
        assert_eq!(
            report.candidate_settings["effects"],
            json!([{"effect":"speed_curving","gain":0.7,"mute":false}])
        );
        assert_eq!(
            report.candidate_settings["speed_curving"],
            json!({
                "low_speed":5.0,"high_speed":120.0,"auto_max_speed":true,
                "max_speed_percent":90.0,"only_in_turns":false,"curvature":50.0
            })
        );
        // Invalid settings keep the effect but retain defaults with a diagnostic.
        let input = json!({"EffectsContainers":[{
            "ContainerType":"LocalizedSpeedContainer","Gain":70,"IsEnabled":true,"IsMuted":false,
            "LowSpeed":5,"HighSpeed":120,"AutoMaxSpeed":true,"MaxSpeedPercent":150.0,
            "OnlyInTurns":false,"Curvature":50
        }]});
        let report = inspect_profile(input, &BTreeMap::new()).unwrap();
        assert_eq!(
            report.candidate_settings["effects"],
            json!([{"effect":"speed_curving","gain":0.7,"mute":false}])
        );
        assert!(report.candidate_settings.get("speed_curving").is_none());
        assert!(report
            .diagnostics
            .iter()
            .any(|entry| entry.message.contains("localized speed settings")));
    }

    #[test]
    fn inherited_gain_is_used_only_when_profile_explicitly_inherits() {
        let mappings = BTreeMap::new();
        let input = json!({"UseProfileGain":false,"GlobalGain":90,"EffectsContainers":[]});
        let report = inspect_profile_with_inherited_gain(input, &mappings, Some(35.0)).unwrap();
        assert_eq!(report.inherited_global_gain_percent, Some(35.0));
        assert_eq!(report.candidate_settings["profile_gain"], 0.35);
        assert_eq!(report.candidate_settings["routes"], json!([]));
        let explicit = json!({"UseProfileGain":true,"GlobalGain":80,"EffectsContainers":[]});
        let report = inspect_profile_with_inherited_gain(explicit, &mappings, Some(35.0)).unwrap();
        assert_eq!(report.candidate_settings["profile_gain"], 0.8);
        let unspecified = json!({"GlobalGain":90,"EffectsContainers":[]});
        let report =
            inspect_profile_with_inherited_gain(unspecified, &mappings, Some(35.0)).unwrap();
        assert!(report.candidate_settings.get("profile_gain").is_none());
        for gain in [-1.0, 101.0, f64::NAN, f64::INFINITY] {
            let input = json!({"UseProfileGain":false,"EffectsContainers":[]});
            assert!(inspect_profile_with_inherited_gain(input, &mappings, Some(gain)).is_err());
        }
    }

    #[test]
    fn converts_explicit_engine_pitch_source_but_keeps_routes_disabled() {
        for (flag, expected) in [(true, "pre_shape"), (false, "post_shape")] {
            let input = json!({"EffectsContainers":[
                {"ContainerType":"RPMContainer","Gain":20,"IsEnabled":true,
                 "Output":{"OutputType":"ToneOutput","FrequencyBasedOnPreFilter":flag}}
            ]});
            let report = inspect_profile(input, &BTreeMap::new()).unwrap();
            assert_eq!(
                report.candidate_settings["shaping"]["engine"]["pitch_source"],
                expected
            );
            assert_eq!(report.candidate_settings["routes"], json!([]));
            let mut replay = report.candidate_settings;
            replay["end_ms"] = json!(50);
            replay["frames"] = json!([{"time_ms":0,"rpm":4000,"max_rpm":8000}]);
            replay["shaping"]["engine"]["gamma"] = json!(2);
            let replay: Replay = serde_json::from_value(replay).unwrap();
            replay.validate().unwrap();
        }
    }

    #[test]
    fn does_not_convert_unknown_or_invalid_pitch_sources() {
        for output in [
            json!({"OutputType":"ToneOutput","FrequencyBasedOnPreFilter":"false"}),
            json!({"OutputType":"Other","FrequencyBasedOnPreFilter":false}),
            json!({"OutputType":"ToneOutput"}),
        ] {
            let invalid_flag = output["FrequencyBasedOnPreFilter"].is_string();
            let input = json!({"EffectsContainers":[
                {"ContainerType":"RPMContainer","Gain":20,"IsEnabled":true,"Output":output}
            ]});
            let report = inspect_profile(input, &BTreeMap::new()).unwrap();
            assert!(report.candidate_settings.get("shaping").is_none());
            assert_eq!(report.candidate_settings["routes"], json!([]));
            if invalid_flag {
                assert!(report
                    .diagnostics
                    .iter()
                    .any(|entry| entry.path.ends_with(FREQUENCY_BASED_ON_PRE_FILTER)));
            }
        }
    }

    #[test]
    fn preserves_unknown_entries_formulas_and_disabled_routes() {
        let input = json!({
            "Name":"Example", "FutureField":{"value":5},
            "EffectsContainers":[
                {"ContainerType":"UnknownEffect","IsEnabled":true,"Filter":{"FilterType":"UnknownFilter"},"Output":{"OutputType":"ToneOutput"},"FrontLeftFormula":{"Interpreter":1,"Expression":"return 20;"},"UnknownParameter":17},
                {"ContainerType":"GroupContainer","EffectsContainers":[{"ContainerType":"RPMContainer"}]}
            ],
            "OutputManager":{"ChannelsSettings":{
                "win-a":{"Name":"Speakers","OutputId":"win-a","IsEnabled":true,"EffectToChannelsMapStore":{"RPMContainer":{"All":{"MapsStore":"0;1;100;|1;0;100;"}}}},
                "win-b":{"Name":"Other","OutputId":"win-b"}
            }}
        });
        let mappings = BTreeMap::from([
            ("win-a".to_owned(), "sink-a".to_owned()),
            ("unused".to_owned(), "sink-unused".to_owned()),
        ]);
        let report = inspect_profile(input.clone(), &mappings).unwrap();
        assert_eq!(report.original, input);
        assert_eq!(report.effects.len(), 3);
        assert_eq!(report.formulas.len(), 1);
        assert!(!report.formulas[0].enabled);
        assert_eq!(report.formulas[0].source["Expression"], "return 20;");
        assert_eq!(report.outputs.len(), 2);
        assert_eq!(report.outputs[0].mapped_sink.as_deref(), Some("sink-a"));
        assert_eq!(report.outputs[1].mapped_sink, None);
        assert!(report.outputs.iter().all(|output| !output.routes_enabled));
        assert!(report.outputs[0].effect_maps.is_some());
        let channels = &report.outputs[0].decoded_maps[0].channels;
        assert_eq!(channels.len(), 2);
        assert_eq!(channels[0].index, 0);
        assert!(channels[0].enabled);
        assert_eq!(channels[0].gain_percent, 100.0);
        assert!(!channels[1].enabled);
        assert!(report
            .diagnostics
            .iter()
            .any(|entry| entry.path.contains("unused")));
        assert!(report
            .diagnostics
            .iter()
            .any(|entry| entry.path.contains("win-b")));
    }

    #[test]
    fn decodes_explicit_maps_for_review_without_activating_routes() {
        let input = json!({"EffectsContainers":[],"OutputManager":{"ChannelsSettings":{
            "win-a":{"EffectToChannelsMapStore":{"RPMContainer":{"All":{
                "MapsStore":"0;1;75.5;Front left;45;True|1;0;0;;0;false"
            }}},"GlobalChannelsSettings":{"Custom":{"MapsStore":"0;1;100;|1;1;50;"}}}
        }}});
        let mappings = BTreeMap::from([("win-a".to_owned(), "sink-a".to_owned())]);
        let report = inspect_profile(input, &mappings).unwrap();
        let output = &report.outputs[0];
        assert!(!output.routes_enabled);
        assert_eq!(report.candidate_settings["routes"], json!([]));
        assert_eq!(output.decoded_maps.len(), 2);
        let channels = &output.decoded_maps[0].channels;
        assert_eq!(channels[0].name.as_deref(), Some("Front left"));
        assert_eq!(channels[0].frequency, Some(45));
        assert!(channels[0].only_when_pressed);
        assert_eq!(channels[1].frequency, None);
        assert!(!channels[1].only_when_pressed);
    }

    #[test]
    fn malformed_channel_maps_are_retained_and_diagnosed_without_partial_decoding() {
        for invalid in [
            "0;1;100;|0;0;50;",
            "0;2;100;",
            "0;1;NaN;",
            "0;1;100;;x",
            "0;1;100;;;maybe",
            "0;1;100;;;;extra",
        ] {
            let input = json!({"EffectsContainers":[],"OutputManager":{"ChannelsSettings":{
                "win-a":{"GlobalChannelsSettings":{"Custom":{"MapsStore":invalid}}}
            }}});
            let report = inspect_profile(input.clone(), &BTreeMap::new()).unwrap();
            assert_eq!(report.original, input);
            assert!(report.outputs[0].decoded_maps.is_empty(), "{invalid}");
            assert!(
                report
                    .diagnostics
                    .iter()
                    .any(|entry| entry.path.contains("MapsStore")),
                "{invalid}"
            );
            assert_eq!(report.candidate_settings["routes"], json!([]));
        }
    }

    #[test]
    fn invalid_roots_fail_and_malformed_nested_entries_are_reported() {
        assert!(inspect_profile(json!([]), &BTreeMap::new()).is_err());
        assert!(inspect_profile(json!({"EffectsContainers":{}}), &BTreeMap::new()).is_err());
        let input = json!({"EffectsContainers":[false,{"ContainerType":"GroupContainer","EffectsContainers":{}}],"OutputManager":{"ChannelsSettings":{"bad":false}}});
        let report = inspect_profile(input.clone(), &BTreeMap::new()).unwrap();
        assert_eq!(report.original, input);
        assert_eq!(report.effects.len(), 1);
        assert_eq!(report.outputs.len(), 0);
        assert!(report.diagnostics.len() >= 4);
    }
}
