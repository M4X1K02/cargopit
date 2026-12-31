//! Matched offline single-stream rendering for migration investigation.
//!
//! Both streams use the same replay frames and configured Pulse stream gain and
//! mask. The Pulse stage is a mathematical model, not a sink capture; this API
//! neither selects cases nor establishes profile migration eligibility.

use std::io;

use cargopit_config::{config::DeviceEntry, names};
use cargopit_devices::transport::{shaker_software_factors, ShakerRequest};
use cargopit_haptics::{
    haptics_migration::{
        fit_channel_trims_with_ceilings, verify_rendered, verify_rendered_ceilings, CeilingCase,
        CeilingChannel, ChannelCase, ChannelMeasurement, GateFailure, ValidationCase,
    },
    haptics_pulse_model::apply_stream_volume,
    haptics_replay::{self, Effect, Frame, Location, Replay, ReplayAbsSource},
};

use crate::{
    devices,
    haptics_legacy::{device_update_interval, render_legacy_stream, LegacyFrame},
};

const MAX_FRAME_AGE_MS: u64 = 100;
const SAMPLE_RATE: u32 = 48_000;
const BITS_PER_SAMPLE: u16 = 16;
const PCM_FORMAT: u16 = 1;
const EXTENSIBLE_FORMAT: u16 = 0xfffe;
const WAV_RIFF_PREFIX: usize = 12;
const WAV_CHUNK_PREFIX: usize = 8;
const WAV_FMT_MINIMUM: usize = 16;
const WAV_BYTES_PER_SAMPLE: usize = 2;

/// Same-format interleaved streams after modeled Pulse software gain/mask.
/// Values are normalized floating-point samples, not captured sink PCM.
pub struct PairedStream {
    pub request: ShakerRequest,
    pub legacy: Vec<f64>,
    pub candidate: Vec<f64>,
}

/// Same-format signed 16-bit streams before Pulse applies volume and masks.
pub struct RawPairedStream {
    pub request: ShakerRequest,
    pub legacy: Vec<u8>,
    pub candidate: Vec<u8>,
}

/// A fit and verification against modeled stream PCM, not a sink capture or
/// authorization to migrate. Measurements use physical channel indices.
pub struct ModeledComparison {
    pub trims: Vec<f32>,
    pub active_channels: Vec<usize>,
    pub measurements: Vec<ChannelMeasurement>,
}

#[derive(Debug)]
pub enum PairError {
    Input(io::Error),
    Gate(GateFailure),
}

impl From<io::Error> for PairError {
    fn from(error: io::Error) -> Self {
        Self::Input(error)
    }
}

impl From<GateFailure> for PairError {
    fn from(error: GateFailure) -> Self {
        Self::Gate(error)
    }
}

impl std::fmt::Display for PairError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Input(error) => write!(formatter, "{error}"),
            Self::Gate(error) => write!(formatter, "level gate: {error:?}"),
        }
    }
}

impl std::error::Error for PairError {}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn effect_for(entry: &DeviceEntry) -> io::Result<Effect> {
    match devices::device_effect(entry) {
        Some(names::EFFECT_ENGINE) => Ok(Effect::Engine),
        Some(names::EFFECT_GEAR) => Ok(Effect::Gear),
        Some(names::EFFECT_ABS) => Ok(Effect::Abs),
        Some(names::EFFECT_SUSPENSION) => Ok(Effect::Suspension),
        Some(names::EFFECT_TYRE_SLIP) => Ok(Effect::WheelSpin),
        Some(names::EFFECT_TYRE_LOCK) => Ok(Effect::WheelLock),
        _ => Err(invalid("legacy effect cannot be paired")),
    }
}

fn finite(value: Option<f64>) -> bool {
    value.is_some_and(f64::is_finite)
}

fn finite_wheels(value: Option<[f64; simapi_sys::WHEEL_COUNT]>) -> bool {
    value.is_some_and(|values| values.into_iter().all(f64::is_finite))
}

fn frame_has_inputs(frame: &Frame, effect: Effect, replay: &Replay) -> bool {
    match effect {
        Effect::Engine => frame.rpm.is_some() && frame.max_rpm.is_some_and(|value| value > 0),
        Effect::Gear => frame.gear.is_some(),
        Effect::Suspension => frame.speed_kmh.is_some() && finite_wheels(frame.suspension_velocity),
        Effect::WheelSpin | Effect::WheelLock | Effect::Abs => {
            let pedal = match effect {
                Effect::WheelSpin => frame.gas,
                _ => frame.brake,
            };
            let requires_flag = matches!(replay.abs_source, ReplayAbsSource::GameFlag)
                || (matches!(replay.abs_source, ReplayAbsSource::Auto) && replay.verified_abs_flag);
            frame.speed_kmh.is_some()
                && finite(pedal)
                && finite(frame.local_y_velocity)
                && finite(frame.local_z_velocity)
                && finite_wheels(frame.wheel_slip)
                && frame.wheel_speed.is_none()
                && frame
                    .wheel_slip
                    .is_some_and(|slip| slip.into_iter().any(|value| value != 0.0))
                && (effect != Effect::Abs || !requires_flag || finite(frame.abs))
        }
        _ => false,
    }
}

fn location_for(effect: Effect, request: &ShakerRequest) -> io::Result<Location> {
    if matches!(effect, Effect::Engine | Effect::Gear) {
        return Ok(Location::All);
    }
    let tyre = request
        .tyre_name
        .as_deref()
        .and_then(|name| names::lookup(names::TYRES, name));
    match (effect, tyre) {
        (_, Some(names::TYRE_ALL_FOUR)) => Ok(Location::All),
        (Effect::Abs, _) => Err(invalid("localized legacy ABS cannot be paired")),
        (_, Some(names::TYRE_FRONT_LEFT)) => Ok(Location::FrontLeft),
        (_, Some(names::TYRE_FRONT_RIGHT)) => Ok(Location::FrontRight),
        (_, Some(names::TYRE_REAR_LEFT)) => Ok(Location::RearLeft),
        (_, Some(names::TYRE_REAR_RIGHT)) => Ok(Location::RearRight),
        _ => Err(invalid("legacy tyre selection cannot be paired")),
    }
}

fn validate_replay(entry: &DeviceEntry, replay: &Replay) -> io::Result<Effect> {
    replay.validate().map_err(invalid)?;
    let effect = effect_for(entry)?;
    if replay
        .frames
        .iter()
        .any(|frame| !frame.valid || !frame_has_inputs(frame, effect, replay))
    {
        return Err(invalid(
            "pair requires valid, complete telemetry for every frame",
        ));
    }
    if replay
        .frames
        .windows(2)
        .any(|pair| pair[1].time_ms - pair[0].time_ms > MAX_FRAME_AGE_MS)
        || replay.end_ms - replay.frames.last().unwrap().time_ms > MAX_FRAME_AGE_MS
    {
        return Err(invalid("pair cannot contain stale telemetry gaps"));
    }
    Ok(effect)
}

fn validate_routes(
    replay: &Replay,
    effect: Effect,
    request: &ShakerRequest,
    sink: &str,
) -> io::Result<()> {
    if sink.trim().is_empty()
        || sink != request.sink
        || replay.channels != u16::from(request.channels)
    {
        return Err(invalid(
            "candidate sink or channel format differs from legacy",
        ));
    }
    let location = location_for(effect, request)?;
    let routes = replay
        .routes
        .as_ref()
        .filter(|routes| !routes.is_empty())
        .ok_or_else(|| invalid("candidate requires explicit routes"))?;
    if routes
        .iter()
        .any(|route| route.effect != effect || route.location != location)
    {
        return Err(invalid(
            "candidate routes do not match the legacy effect and tyre",
        ));
    }
    Ok(())
}

fn wav_pcm(wav: &[u8], channels: u16) -> io::Result<&[u8]> {
    if wav.len() < WAV_RIFF_PREFIX || &wav[..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err(invalid("invalid candidate WAV header"));
    }
    let mut offset = WAV_RIFF_PREFIX;
    let mut format_ok = false;
    while let Some(header) = wav.get(offset..offset + WAV_CHUNK_PREFIX) {
        let length = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
        let start = offset + WAV_CHUNK_PREFIX;
        let end = start
            .checked_add(length)
            .ok_or_else(|| invalid("WAV chunk overflow"))?;
        let chunk = wav
            .get(start..end)
            .ok_or_else(|| invalid("truncated WAV chunk"))?;
        if &header[..4] == b"fmt " && chunk.len() >= WAV_FMT_MINIMUM {
            let format = u16::from_le_bytes(chunk[0..2].try_into().unwrap());
            format_ok = matches!(format, PCM_FORMAT | EXTENSIBLE_FORMAT)
                && u16::from_le_bytes(chunk[2..4].try_into().unwrap()) == channels
                && u32::from_le_bytes(chunk[4..8].try_into().unwrap()) == SAMPLE_RATE
                && u16::from_le_bytes(chunk[14..16].try_into().unwrap()) == BITS_PER_SAMPLE;
        }
        if &header[..4] == b"data" {
            if !format_ok
                || !chunk
                    .len()
                    .is_multiple_of(usize::from(channels) * WAV_BYTES_PER_SAMPLE)
            {
                return Err(invalid("candidate WAV format or alignment differs"));
            }
            return Ok(chunk);
        }
        offset = end
            .checked_add(length % 2)
            .ok_or_else(|| invalid("WAV chunk overflow"))?;
    }
    Err(invalid("candidate WAV data missing"))
}

/// Sample the latest fresh source frame at the legacy device's update ticks.
/// Low-rate devices need independent freshness and detector schedules, which
/// the replay format does not yet support; reject them instead of inventing
/// freshness or resetting the candidate between updates.
fn scheduled_replay(entry: &DeviceEntry, replay: &Replay) -> io::Result<Replay> {
    let interval = device_update_interval(entry);
    if interval >= MAX_FRAME_AGE_MS {
        return Err(invalid(
            "device update interval is too slow for matched replay",
        ));
    }
    let mut result = replay.clone();
    result.frames.clear();
    let mut index = 0;
    let mut time = 0;
    while time < replay.end_ms {
        while index + 1 < replay.frames.len() && replay.frames[index + 1].time_ms <= time {
            index += 1;
        }
        let source = &replay.frames[index];
        if !source.valid || time - source.time_ms >= MAX_FRAME_AGE_MS {
            return Err(invalid("device tick has stale or invalid telemetry"));
        }
        let mut frame = source.clone();
        frame.time_ms = time;
        result.frames.push(frame);
        time += interval;
    }
    Ok(result)
}

/// Render one explicitly routed effect through both engines on identical input
/// timestamps. `candidate_sink` must be the same configured sink identity.
pub fn render_pair_raw(
    entry: &DeviceEntry,
    replay: &Replay,
    candidate_sink: &str,
    supports_haptics: bool,
) -> io::Result<RawPairedStream> {
    let effect = validate_replay(entry, replay)?;
    let telemetry: Vec<_> = replay.frames.iter().map(Frame::telemetry).collect();
    let frames: Vec<_> = replay
        .frames
        .iter()
        .zip(&telemetry)
        .map(|(frame, telemetry)| LegacyFrame {
            time_ms: frame.time_ms,
            telemetry,
            valid: frame.valid,
        })
        .collect();
    let mut legacy_pcm = Vec::new();
    let capture = render_legacy_stream(
        entry,
        &frames,
        replay.end_ms,
        supports_haptics,
        &mut legacy_pcm,
    )?;
    if capture.had_gaps {
        return Err(invalid(
            "legacy rendering substituted an invalid or stale gap",
        ));
    }
    validate_routes(replay, effect, &capture.request, candidate_sink)?;
    let mut wav = Vec::new();
    haptics_replay::render(&scheduled_replay(entry, replay)?, &mut wav)?;
    let candidate_pcm = wav_pcm(&wav, replay.channels)?;
    if candidate_pcm.len() != legacy_pcm.len() {
        return Err(invalid("legacy and candidate sample counts differ"));
    }
    Ok(RawPairedStream {
        request: capture.request,
        legacy: legacy_pcm,
        candidate: candidate_pcm.to_vec(),
    })
}

/// Render a pair and apply the configured Pulse gain and mask in software.
pub fn render_pair(
    entry: &DeviceEntry,
    replay: &Replay,
    candidate_sink: &str,
    supports_haptics: bool,
) -> io::Result<PairedStream> {
    let raw = render_pair_raw(entry, replay, candidate_sink, supports_haptics)?;
    Ok(PairedStream {
        legacy: apply_stream_volume(&raw.request, &raw.legacy)?,
        candidate: apply_stream_volume(&raw.request, &raw.candidate)?,
        request: raw.request,
    })
}

fn split_channels(samples: &[f64], channels: usize) -> io::Result<Vec<Vec<f64>>> {
    if channels == 0 || !samples.len().is_multiple_of(channels) {
        return Err(invalid("modeled samples are not frame aligned"));
    }
    let mut result = vec![Vec::with_capacity(samples.len() / channels); channels];
    for frame in samples.chunks_exact(channels) {
        for (samples, value) in result.iter_mut().zip(frame) {
            samples.push(*value);
        }
    }
    Ok(result)
}

fn cases<'a>(
    legacy: &'a [Vec<f64>],
    candidate: &'a [Vec<f64>],
    active_channels: &[usize],
    active: &'a [bool],
) -> Vec<ChannelCase<'a>> {
    active_channels
        .iter()
        .map(|&channel| ChannelCase {
            legacy: &legacy[channel],
            candidate: &candidate[channel],
            active,
        })
        .collect()
}

fn physical_error(error: GateFailure, channels: &[usize]) -> GateFailure {
    let map = |channel: usize| channels.get(channel).copied().unwrap_or(channel);
    match error {
        GateFailure::InvalidSamples { case, channel } => GateFailure::InvalidSamples {
            case,
            channel: map(channel),
        },
        GateFailure::MissingBaseline { case, channel } => GateFailure::MissingBaseline {
            case,
            channel: map(channel),
        },
        GateFailure::SilentCandidate { case, channel } => GateFailure::SilentCandidate {
            case,
            channel: map(channel),
        },
        GateFailure::Infeasible { channel } => GateFailure::Infeasible {
            channel: map(channel),
        },
        GateFailure::RmsMismatch { case, channel } => GateFailure::RmsMismatch {
            case,
            channel: map(channel),
        },
        GateFailure::PeakIncrease { case, channel } => GateFailure::PeakIncrease {
            case,
            channel: map(channel),
        },
        other => other,
    }
}

fn same_request(first: &ShakerRequest, second: &ShakerRequest) -> bool {
    first.sink == second.sink
        && first.channels == second.channels
        && first.mask == second.mask
        && first.volume_percent == second.volume_percent
}

struct NewEventPair {
    synthetic_legacy: PairedStream,
    event: PairedStream,
}

fn ceiling_cases<'a>(
    synthetic: &'a [Vec<Vec<f64>>],
    candidate: &'a [Vec<Vec<f64>>],
    channels: &[usize],
) -> Vec<Vec<CeilingChannel<'a>>> {
    synthetic
        .iter()
        .zip(candidate)
        .map(|(baseline, event)| {
            channels
                .iter()
                .map(|&channel| CeilingChannel {
                    synthetic_legacy: &baseline[channel],
                    candidate: &event[channel],
                })
                .collect()
        })
        .collect()
}

fn ceiling_error_offset(error: GateFailure, offset: usize) -> GateFailure {
    match error {
        GateFailure::InvalidSamples { case, channel } => GateFailure::InvalidSamples {
            case: offset + case,
            channel,
        },
        GateFailure::MissingBaseline { case, channel } => GateFailure::MissingBaseline {
            case: offset + case,
            channel,
        },
        GateFailure::PeakIncrease { case, channel } => GateFailure::PeakIncrease {
            case: offset + case,
            channel,
        },
        GateFailure::ChannelCountMismatch { case } => GateFailure::ChannelCountMismatch {
            case: offset + case,
        },
        other => other,
    }
}

fn fit_and_recheck_events_inner(
    first: Vec<PairedStream>,
    active: &[&[bool]],
    events: Vec<NewEventPair>,
    rerender: impl FnOnce(&[f32]) -> Result<(Vec<PairedStream>, Vec<PairedStream>), PairError>,
) -> Result<ModeledComparison, PairError> {
    let baseline = first
        .first()
        .ok_or_else(|| invalid("at least one matched case is required"))?;
    if first.len() != active.len()
        || first
            .iter()
            .any(|pair| !same_request(&baseline.request, &pair.request))
        || events.iter().any(|pair| {
            !same_request(&baseline.request, &pair.synthetic_legacy.request)
                || !same_request(&baseline.request, &pair.event.request)
        })
    {
        return Err(invalid(
            "cases must share one Pulse stream and matched cases require active windows",
        )
        .into());
    }
    let channels = usize::from(baseline.request.channels);
    let factors = shaker_software_factors(&baseline.request)
        .ok_or_else(|| invalid("invalid Pulse channel count"))?;
    let active_channels: Vec<_> = factors
        .iter()
        .enumerate()
        .filter_map(|(index, factor)| (*factor > 0.0).then_some(index))
        .collect();
    if active_channels.is_empty() {
        return Err(invalid("silent Pulse stream cannot provide a level baseline").into());
    }
    let legacy: Vec<_> = first
        .iter()
        .map(|pair| split_channels(&pair.legacy, channels))
        .collect::<io::Result<_>>()?;
    let candidate: Vec<_> = first
        .iter()
        .map(|pair| split_channels(&pair.candidate, channels))
        .collect::<io::Result<_>>()?;
    if legacy
        .iter()
        .zip(&candidate)
        .zip(active)
        .any(|((legacy, candidate), window)| {
            legacy[0].len() != window.len() || candidate[0].len() != window.len()
        })
    {
        return Err(invalid("active window must match the rendered sample frames").into());
    }
    let synthetic: Vec<_> = events
        .iter()
        .map(|pair| split_channels(&pair.synthetic_legacy.legacy, channels))
        .collect::<io::Result<_>>()?;
    let event_candidate: Vec<_> = events
        .iter()
        .map(|pair| split_channels(&pair.event.candidate, channels))
        .collect::<io::Result<_>>()?;
    let matched: Vec<_> = legacy
        .iter()
        .zip(&candidate)
        .zip(active)
        .map(|((legacy, candidate), window)| cases(legacy, candidate, &active_channels, window))
        .collect();
    let validation: Vec<_> = matched
        .iter()
        .map(|channels| ValidationCase { channels })
        .collect();
    let ceiling_channels = ceiling_cases(&synthetic, &event_candidate, &active_channels);
    let ceilings: Vec<_> = ceiling_channels
        .iter()
        .map(|channels| CeilingCase { channels })
        .collect();
    let fitted = fit_channel_trims_with_ceilings(&validation, &ceilings)
        .map_err(|error| PairError::Gate(physical_error(error, &active_channels)))?;
    let mut trims = vec![1.0; channels];
    for (&channel, gain) in active_channels.iter().zip(fitted) {
        let value = gain as f32;
        if !value.is_finite() || value < 0.0 {
            return Err(invalid("fitted trim cannot be represented").into());
        }
        trims[channel] = if f64::from(value) > gain {
            f32::from_bits(value.to_bits() - 1)
        } else {
            value
        };
    }
    let (second, rerendered_events) = rerender(&trims)?;
    if first.len() != second.len()
        || first.iter().zip(&second).any(|(before, after)| {
            !same_request(&before.request, &after.request) || before.legacy != after.legacy
        })
        || events.len() != rerendered_events.len()
        || events
            .iter()
            .zip(&rerendered_events)
            .any(|(before, after)| {
                !same_request(&before.event.request, &after.request)
                    || before.event.legacy != after.legacy
            })
    {
        return Err(invalid("legacy stream changed between fit and rerender").into());
    }
    let rerendered: Vec<_> = second
        .iter()
        .map(|pair| split_channels(&pair.candidate, channels))
        .collect::<io::Result<_>>()?;
    if rerendered
        .iter()
        .zip(active)
        .any(|(samples, window)| samples[0].len() != window.len())
    {
        return Err(invalid("rerendered sample count differs").into());
    }
    let checked: Vec<_> = legacy
        .iter()
        .zip(&rerendered)
        .zip(active)
        .map(|((legacy, candidate), window)| cases(legacy, candidate, &active_channels, window))
        .collect();
    let validation: Vec<_> = checked
        .iter()
        .map(|channels| ValidationCase { channels })
        .collect();
    let mut measurements = verify_rendered(&validation)
        .map_err(|error| PairError::Gate(physical_error(error, &active_channels)))?;
    let rerendered_events: Vec<_> = rerendered_events
        .iter()
        .map(|pair| split_channels(&pair.candidate, channels))
        .collect::<io::Result<_>>()?;
    let ceiling_channels = ceiling_cases(&synthetic, &rerendered_events, &active_channels);
    let ceilings: Vec<_> = ceiling_channels
        .iter()
        .map(|channels| CeilingCase { channels })
        .collect();
    verify_rendered_ceilings(&ceilings, active_channels.len()).map_err(|error| {
        PairError::Gate(physical_error(
            ceiling_error_offset(error, first.len()),
            &active_channels,
        ))
    })?;
    for measurement in &mut measurements {
        measurement.channel = active_channels[measurement.channel];
    }
    Ok(ModeledComparison {
        trims,
        active_channels,
        measurements,
    })
}

#[cfg(test)]
fn fit_and_recheck_inner(
    first: Vec<PairedStream>,
    active: &[&[bool]],
    rerender: impl FnOnce(&[f32]) -> Result<Vec<PairedStream>, PairError>,
) -> Result<ModeledComparison, PairError> {
    fit_and_recheck_events_inner(first, active, Vec::new(), |trims| {
        Ok((rerender(trims)?, Vec::new()))
    })
}

/// One caller-selected representative case and its per-frame RMS window.
pub struct PairCase<'a> {
    pub replay: &'a mut Replay,
    pub active: &'a [bool],
}

/// A candidate event and a same-effect synthetic legacy test supplying its
/// per-channel peak ceiling. Both use the same configured legacy entry.
pub struct NewEventCase<'a> {
    pub replay: &'a mut Replay,
    pub synthetic_legacy: &'a Replay,
}

/// Compare matched cases and optional new events. The caller must establish
/// event correspondence and representative coverage; this is modeled output.
pub fn fit_cases_with_new_events(
    entry: &DeviceEntry,
    cases: &mut [PairCase<'_>],
    events: &mut [NewEventCase<'_>],
    candidate_sink: &str,
    supports_haptics: bool,
) -> Result<ModeledComparison, PairError> {
    if cases.is_empty() {
        return Err(invalid("at least one matched case is required").into());
    }
    let unity = |replay: &Replay| {
        replay
            .channel_trims
            .as_ref()
            .is_none_or(|trims| trims.iter().all(|trim| *trim == 1.0))
    };
    if cases.iter().any(|case| !unity(case.replay))
        || events
            .iter()
            .any(|case| !unity(case.replay) || !unity(case.synthetic_legacy))
    {
        return Err(invalid("pair fitting requires unity initial channel trims").into());
    }
    let first = cases
        .iter()
        .map(|case| render_pair(entry, case.replay, candidate_sink, supports_haptics))
        .collect::<io::Result<Vec<_>>>()?;
    let first_events = events
        .iter()
        .map(|case| {
            Ok(NewEventPair {
                synthetic_legacy: render_pair(
                    entry,
                    case.synthetic_legacy,
                    candidate_sink,
                    supports_haptics,
                )?,
                event: render_pair(entry, case.replay, candidate_sink, supports_haptics)?,
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    let active: Vec<_> = cases.iter().map(|case| case.active).collect();
    fit_and_recheck_events_inner(first, &active, first_events, |trims| {
        let render = |replay: &mut Replay| {
            let original = replay.channel_trims.replace(trims.to_vec());
            let result = render_pair(entry, replay, candidate_sink, supports_haptics);
            replay.channel_trims = original;
            result.map_err(PairError::from)
        };
        let matched = cases
            .iter_mut()
            .map(|case| render(case.replay))
            .collect::<Result<Vec<_>, _>>()?;
        let events = events
            .iter_mut()
            .map(|case| render(case.replay))
            .collect::<Result<Vec<_>, _>>()?;
        Ok((matched, events))
    })
}

/// Fit and recheck caller-selected matched cases without new-event ceilings.
pub fn fit_cases_and_recheck(
    entry: &DeviceEntry,
    cases: &mut [PairCase<'_>],
    candidate_sink: &str,
    supports_haptics: bool,
) -> Result<ModeledComparison, PairError> {
    fit_cases_with_new_events(entry, cases, &mut [], candidate_sink, supports_haptics)
}

/// Fit a single caller-selected case. Original replay trims are restored.
pub fn fit_and_recheck(
    entry: &DeviceEntry,
    replay: &mut Replay,
    candidate_sink: &str,
    supports_haptics: bool,
    active: &[bool],
) -> Result<ModeledComparison, PairError> {
    fit_cases_and_recheck(
        entry,
        &mut [PairCase { replay, active }],
        candidate_sink,
        supports_haptics,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use cargopit_config::keys;

    fn engine() -> DeviceEntry {
        let mut entry = DeviceEntry::new();
        entry.set_str(keys::KEY_DEVICE, "Sound");
        entry.set_str(keys::KEY_EFFECT, "Engine");
        entry.set_str(keys::KEY_DEVID, "virtual-sink");
        entry.set_int(keys::KEY_CHANNELS, 2);
        entry.set_int(keys::KEY_PAN, 1);
        entry.set_int(keys::KEY_VOLUME, 50);
        entry
    }

    fn replay() -> Replay {
        serde_json::from_str(r#"{"end_ms":80,"channels":2,"routes":[{"effect":"engine","channel":1}],"frames":[{"time_ms":0,"rpm":4000,"max_rpm":8000},{"time_ms":40,"rpm":6000,"max_rpm":8000}]}"#).unwrap()
    }

    #[test]
    fn renders_both_engines_on_matching_timestamps_with_the_same_pulse_mask() {
        let pair = render_pair(&engine(), &replay(), "virtual-sink", true).unwrap();
        let raw = render_pair_raw(&engine(), &replay(), "virtual-sink", true).unwrap();
        assert_eq!(
            pair.legacy,
            apply_stream_volume(&raw.request, &raw.legacy).unwrap()
        );
        assert_eq!(
            pair.candidate,
            apply_stream_volume(&raw.request, &raw.candidate).unwrap()
        );
        assert_eq!(pair.legacy.len(), 80 * 48 * 2);
        assert_eq!(pair.legacy.len(), pair.candidate.len());
        assert_eq!(pair.request.sink, "virtual-sink");
        for pcm in [&pair.legacy, &pair.candidate] {
            let (frames, remainder) = pcm.as_chunks::<2>();
            assert!(remainder.is_empty());
            assert!(frames.iter().all(|frame| frame[0] == 0.0));
            assert!(frames.iter().any(|frame| frame[1] != 0.0));
            assert!(frames.iter().all(|frame| frame[1].abs() <= 0.126));
        }
        let again = render_pair(&engine(), &replay(), "virtual-sink", true).unwrap();
        assert_eq!(pair.legacy, again.legacy);
        assert_eq!(pair.candidate, again.candidate);
    }

    #[test]
    fn candidate_receives_latest_frame_at_each_legacy_device_tick() {
        let replay = replay();
        let scheduled = scheduled_replay(&engine(), &replay).unwrap();
        let samples: Vec<_> = scheduled
            .frames
            .iter()
            .map(|frame| (frame.time_ms, frame.rpm.unwrap()))
            .collect();
        assert_eq!(
            samples,
            [(0, 4000), (16, 4000), (32, 4000), (48, 6000), (64, 6000)]
        );
        assert_eq!(replay.frames.len(), 2);
    }

    #[test]
    fn rejects_slow_device_cadence_that_cannot_preserve_freshness() {
        let mut entry = engine();
        entry.set_int(keys::KEY_FPS, 1);
        assert!(render_pair_raw(&entry, &replay(), "virtual-sink", true).is_err());
    }

    #[test]
    fn rejects_missing_frames_ambiguous_routes_and_unmatched_sink_or_format() {
        let entry = engine();
        assert!(render_pair(&entry, &replay(), "other", true).is_err());
        let mut missing = replay();
        missing.frames[0].rpm = None;
        assert!(render_pair(&entry, &missing, "virtual-sink", true).is_err());
        let mut stale = replay();
        stale.end_ms = 200;
        assert!(render_pair(&entry, &stale, "virtual-sink", true).is_err());
        let mut route = replay();
        route.routes.as_mut().unwrap()[0].effect = Effect::Road;
        assert!(render_pair(&entry, &route, "virtual-sink", true).is_err());
        let mut format = replay();
        format.channels = 4;
        assert!(render_pair(&entry, &format, "virtual-sink", true).is_err());
        let mut absent = replay();
        absent.routes = None;
        assert!(render_pair(&entry, &absent, "virtual-sink", true).is_err());
    }

    #[test]
    fn refuses_wheel_fallback_without_complete_legacy_wheel_telemetry() {
        let mut entry = engine();
        entry.set_str(keys::KEY_EFFECT, "TyreSlip");
        entry.set_str(keys::KEY_TYRE, "FrontLeft");
        let replay: Replay = serde_json::from_str(r#"{"end_ms":50,"channels":2,"routes":[{"effect":"wheel_spin","location":"front_left","channel":1}],"frames":[{"time_ms":0,"speed_kmh":30,"gas":0.5,"local_y_velocity":8,"local_z_velocity":0,"wheel_slip":[0,0,0,0]}]}"#).unwrap();
        assert!(render_pair(&entry, &replay, "virtual-sink", true).is_err());
    }

    fn synthetic_pair(candidate: f64) -> PairedStream {
        let mut pair = render_pair(&engine(), &replay(), "virtual-sink", true).unwrap();
        pair.legacy = vec![0.0, 0.5, 0.0, -0.5];
        pair.candidate = vec![0.0, candidate, 0.0, -candidate];
        pair
    }

    #[test]
    fn checks_actual_rerender_after_fitting_and_preserves_f64_peaks() {
        let active = [true, true];
        let passed = fit_and_recheck_inner(vec![synthetic_pair(1.0)], &[&active], |trims| {
            assert_eq!(trims[0], 1.0);
            assert!((0.44..0.5).contains(&trims[1]));
            Ok(vec![synthetic_pair(0.5)])
        })
        .unwrap();
        assert_eq!(passed.active_channels, vec![1]);
        assert_eq!(passed.measurements[0].channel, 1);
        assert_eq!(passed.trims[0], 1.0);
        assert!((0.44..0.5).contains(&passed.trims[1]));

        // This difference disappears if modeled samples are converted to f32.
        let error = fit_and_recheck_inner(vec![synthetic_pair(1.0)], &[&active], |_| {
            Ok(vec![synthetic_pair(0.5 + 2.0_f64.powi(-30))])
        })
        .err()
        .unwrap();
        assert!(matches!(
            error,
            PairError::Gate(GateFailure::PeakIncrease {
                case: 0,
                channel: 1
            })
        ));
        let error = fit_and_recheck_inner(vec![synthetic_pair(1.0)], &[&active], |_| {
            Ok(vec![synthetic_pair(0.3)])
        })
        .err()
        .unwrap();
        assert!(matches!(
            error,
            PairError::Gate(GateFailure::RmsMismatch {
                case: 0,
                channel: 1
            })
        ));
    }

    #[test]
    fn interior_fit_survives_quantized_rerender_at_peak_boundary() {
        let active = [true, true];
        let result = fit_and_recheck_inner(vec![synthetic_pair(1.0)], &[&active], |trims| {
            let scale = f64::from(i16::MAX);
            let quantized = (f64::from(trims[1]) * scale).round() / scale;
            Ok(vec![synthetic_pair(quantized)])
        })
        .unwrap();
        assert!(result.measurements[0].candidate_peak <= result.measurements[0].legacy_peak);
        assert!(result.measurements[0].rms_delta_db.abs() < 1.0);
    }

    #[test]
    fn fits_one_trim_across_cases_and_checks_each_rerender() {
        let windows: &[&[bool]] = &[&[true, true], &[true, true]];
        let result = fit_and_recheck_inner(
            vec![synthetic_pair(1.0), synthetic_pair(1.0)],
            windows,
            |trims| {
                assert_eq!(trims[0], 1.0);
                assert!((0.44..0.5).contains(&trims[1]));
                Ok(vec![synthetic_pair(0.5), synthetic_pair(0.5)])
            },
        )
        .unwrap();
        assert_eq!(result.measurements.len(), 2);
        assert_eq!(result.measurements[1].case, 1);
        assert_eq!(result.measurements[1].channel, 1);

        let error = fit_and_recheck_inner(
            vec![synthetic_pair(1.0), synthetic_pair(1.0)],
            windows,
            |_| Ok(vec![synthetic_pair(0.5), synthetic_pair(0.3)]),
        )
        .err()
        .unwrap();
        assert!(matches!(
            error,
            PairError::Gate(GateFailure::RmsMismatch {
                case: 1,
                channel: 1
            })
        ));

        let error = fit_and_recheck_inner(
            vec![synthetic_pair(1.0), synthetic_pair(0.5)],
            windows,
            |_| unreachable!(),
        )
        .err()
        .unwrap();
        assert!(matches!(
            error,
            PairError::Gate(GateFailure::Infeasible { channel: 1 })
        ));
    }

    #[test]
    fn new_events_use_synthetic_legacy_in_fit_and_actual_rerender() {
        let event = || {
            let mut synthetic = synthetic_pair(1.0);
            synthetic.legacy = vec![0.0, 0.4, 0.0, -0.4];
            NewEventPair {
                synthetic_legacy: synthetic,
                event: synthetic_pair(0.8),
            }
        };
        let result = fit_and_recheck_events_inner(
            vec![synthetic_pair(1.0)],
            &[&[true, true]],
            vec![event()],
            |trims| {
                assert_eq!(trims[0], 1.0);
                assert!((0.44..0.5).contains(&trims[1]));
                Ok((vec![synthetic_pair(0.5)], vec![synthetic_pair(0.4)]))
            },
        )
        .unwrap();
        assert_eq!(result.trims[0], 1.0);
        assert!((0.44..0.5).contains(&result.trims[1]));
        let error = fit_and_recheck_events_inner(
            vec![synthetic_pair(1.0)],
            &[&[true, true]],
            vec![event()],
            |_| {
                Ok((
                    vec![synthetic_pair(0.5)],
                    vec![synthetic_pair(0.4 + 2.0_f64.powi(-30))],
                ))
            },
        )
        .err()
        .unwrap();
        assert!(matches!(
            error,
            PairError::Gate(GateFailure::PeakIncrease {
                case: 1,
                channel: 1
            })
        ));
        let mut missing = event();
        missing.synthetic_legacy.legacy.fill(0.0);
        let error = fit_and_recheck_events_inner(
            vec![synthetic_pair(1.0)],
            &[&[true, true]],
            vec![missing],
            |_| unreachable!(),
        )
        .err()
        .unwrap();
        assert!(matches!(
            error,
            PairError::Gate(GateFailure::MissingBaseline {
                case: 1,
                channel: 1
            })
        ));
        let error = fit_and_recheck_events_inner(
            vec![synthetic_pair(1.0)],
            &[&[true, true]],
            vec![event()],
            |_| {
                let mut changed = synthetic_pair(0.4);
                changed.legacy[1] = 0.3;
                Ok((vec![synthetic_pair(0.5)], vec![changed]))
            },
        )
        .err()
        .unwrap();
        assert!(matches!(error, PairError::Input(_)));
        let mut mismatched = event();
        mismatched.synthetic_legacy.request.sink = "different-sink".into();
        assert!(fit_and_recheck_events_inner(
            vec![synthetic_pair(1.0)],
            &[&[true, true]],
            vec![mismatched],
            |_| unreachable!(),
        )
        .is_err());
    }

    #[test]
    fn event_pair_restores_replays_and_requires_a_matched_case() {
        let synthetic = replay();
        let mut replay = replay();
        replay.channel_trims = Some(vec![1.0, 1.0]);
        let mut events = [NewEventCase {
            replay: &mut replay,
            synthetic_legacy: &synthetic,
        }];
        assert!(
            fit_cases_with_new_events(&engine(), &mut [], &mut events, "virtual-sink", true)
                .is_err()
        );
        assert_eq!(replay.channel_trims, Some(vec![1.0, 1.0]));
    }

    #[test]
    fn new_events_can_be_fitted_with_rendered_engine_streams() {
        let mut matched = replay();
        let mut event = replay();
        let synthetic = replay();
        let active = vec![true; 80 * 48];
        let mut cases = [PairCase {
            replay: &mut matched,
            active: &active,
        }];
        let mut events = [NewEventCase {
            replay: &mut event,
            synthetic_legacy: &synthetic,
        }];
        let result =
            fit_cases_with_new_events(&engine(), &mut cases, &mut events, "virtual-sink", true);
        assert!(result.is_ok(), "{:?}", result.err());
        assert_eq!(matched.channel_trims, None);
        assert_eq!(event.channel_trims, None);
    }

    #[test]
    fn multi_case_restores_every_replay_after_failure() {
        let mut first = replay();
        let mut second = replay();
        first.channel_trims = Some(vec![1.0, 1.0]);
        let window = vec![false; 80 * 48];
        let mut input = [
            PairCase {
                replay: &mut first,
                active: &window,
            },
            PairCase {
                replay: &mut second,
                active: &window,
            },
        ];
        assert!(fit_cases_and_recheck(&engine(), &mut input, "virtual-sink", true).is_err());
        assert_eq!(first.channel_trims, Some(vec![1.0, 1.0]));
        assert_eq!(second.channel_trims, None);
    }

    #[test]
    fn blocks_missing_baseline_and_restores_original_replay_trims() {
        let mut replay = replay();
        replay.channel_trims = Some(vec![1.0, 1.0]);
        let error = fit_and_recheck(
            &engine(),
            &mut replay,
            "virtual-sink",
            true,
            &vec![false; 80 * 48],
        )
        .err()
        .unwrap();
        assert!(matches!(
            error,
            PairError::Gate(GateFailure::MissingBaseline {
                case: 0,
                channel: 1
            })
        ));
        assert_eq!(replay.channel_trims, Some(vec![1.0, 1.0]));

        let error = fit_and_recheck_inner(
            vec![synthetic_pair(0.0)],
            &[&[true, true]],
            |_| unreachable!(),
        )
        .err()
        .unwrap();
        assert!(matches!(
            error,
            PairError::Gate(GateFailure::SilentCandidate {
                case: 0,
                channel: 1
            })
        ));
    }
}
