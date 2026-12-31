//! Offline rendering of one configured legacy shaker stream.
//!
//! Returned PCM is the raw stream before Pulse applies the channel mask and
//! volume. This is not a sink capture and cannot itself prove migration safety.

use std::io::{self, Write};

use cargopit_config::{config::DeviceEntry, keys};
use cargopit_devices::{
    sound::SharedShaker, telemetry::Telemetry, tick_interval_ms, transport::ShakerRequest,
    DeviceKind, VirtualClock,
};

use crate::{devices, scheduler, sound_host};

const SAMPLE_RATE: u64 = 48_000;
const MS_PER_SECOND: u64 = 1_000;
const NS_PER_MS: u64 = 1_000_000;
const CLOCK_ORIGIN_MS: u64 = 1_000;
const BYTES_PER_SAMPLE: usize = 2;
const MAX_FRAME_AGE_MS: u64 = 100;
const MAX_DURATION_MS: u64 = 600_000;
const MAX_BLOCK_MS: u64 = 100;

pub struct LegacyFrame<'a> {
    pub time_ms: u64,
    pub telemetry: &'a Telemetry,
    pub valid: bool,
}

pub struct LegacyStreamCapture {
    pub request: ShakerRequest,
    /// True if silence and a state reset were substituted for stale or invalid input.
    pub had_gaps: bool,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn validate(entry: &DeviceEntry, frames: &[LegacyFrame<'_>], end_ms: u64) -> io::Result<()> {
    if devices::entry_kind(entry) != DeviceKind::Sound
        || devices::device_skip(entry, false).is_some()
    {
        return Err(invalid("legacy stream requires an enabled sound device"));
    }
    if entry.get_i64(keys::KEY_NOISE).unwrap_or(0) != 0 {
        return Err(invalid(
            "legacy noise is not deterministic in offline rendering",
        ));
    }
    if end_ms == 0
        || end_ms > MAX_DURATION_MS
        || frames.first().is_none_or(|frame| frame.time_ms != 0)
    {
        return Err(invalid(
            "invalid legacy telemetry duration or first timestamp",
        ));
    }
    if frames.iter().any(|frame| frame.time_ms >= end_ms)
        || frames
            .windows(2)
            .any(|pair| pair[0].time_ms >= pair[1].time_ms)
    {
        return Err(invalid(
            "legacy telemetry timestamps must increase and precede the end",
        ));
    }
    Ok(())
}

fn open_voice(
    entry: &DeviceEntry,
    supports_haptics: bool,
) -> io::Result<(ShakerRequest, SharedShaker)> {
    let sink = entry
        .get_str(keys::KEY_DEVID)
        .map(str::trim)
        .filter(|sink| !sink.is_empty())
        .ok_or_else(|| invalid("legacy sound sink is missing"))?;
    let effect = devices::device_effect(entry)
        .ok_or_else(|| invalid("legacy sound effect is missing or unknown"))?;
    let opened = sound_host::open_sound(entry, effect, sink, supports_haptics);
    let request = opened
        .request
        .ok_or_else(|| invalid("legacy sound settings could not be opened"))?;
    let voice = opened
        .voice
        .ok_or_else(|| invalid("legacy sound voice is unavailable"))?;
    if request.channels == 0 || request.mask == 0 || !(0..=100).contains(&request.volume_percent) {
        return Err(invalid("legacy stream routing or volume is invalid"));
    }
    Ok((request, voice))
}

pub(crate) fn device_update_interval(entry: &DeviceEntry) -> u64 {
    let raw = entry
        .get_i64(keys::KEY_FPS)
        .unwrap_or(i64::from(keys::FPS_DEFAULT));
    let fps = raw.clamp(i64::from(keys::FPS_MIN), i64::from(keys::FPS_MAX)) as i32;
    tick_interval_ms(scheduler::clamp_fps(fps))
}

/// Render interleaved signed 16-bit little-endian 48 kHz legacy PCM. Input
/// frames describe source arrival times; the device updates at its configured
/// scheduler interval. The caller must handle the returned Pulse routing and
/// volume before comparing it to output measured at a sink.
pub fn render_legacy_stream(
    entry: &DeviceEntry,
    frames: &[LegacyFrame<'_>],
    end_ms: u64,
    supports_haptics: bool,
    output: &mut impl Write,
) -> io::Result<LegacyStreamCapture> {
    validate(entry, frames, end_ms)?;
    let (request, mut voice) = open_voice(entry, supports_haptics)?;
    let mut time = 0;
    let mut index = 0;
    let mut next_tick = 0;
    let mut had_gaps = false;
    let mut needs_reset = false;
    while time < end_ms {
        if index + 1 < frames.len() && frames[index + 1].time_ms <= time {
            index += 1;
        }
        let frame = &frames[index];
        let expiry = frame.time_ms + MAX_FRAME_AGE_MS;
        let fresh = frame.valid && time < expiry;
        if fresh && needs_reset {
            voice = open_voice(entry, supports_haptics)?.1;
            needs_reset = false;
        }
        if !fresh {
            had_gaps = true;
            needs_reset = true;
        }
        if time == next_tick {
            if fresh {
                let clock = VirtualClock::from_monotonic_ns((time + CLOCK_ORIGIN_MS) * NS_PER_MS);
                voice
                    .lock()
                    .map_err(|_| io::Error::other("legacy voice lock poisoned"))?
                    .update(frame.telemetry, &clock);
            }
            next_tick += device_update_interval(entry);
        }
        let next_frame = frames.get(index + 1).map_or(end_ms, |next| next.time_ms);
        let mut end = end_ms
            .min(next_frame)
            .min(next_tick)
            .min(time + MAX_BLOCK_MS);
        if fresh {
            end = end.min(expiry);
        }
        let count = ((end - time) * SAMPLE_RATE / MS_PER_SECOND) as usize;
        let bytes = count * usize::from(request.channels) * BYTES_PER_SAMPLE;
        if fresh {
            let pcm = voice
                .lock()
                .map_err(|_| io::Error::other("legacy voice lock poisoned"))?
                .render(bytes);
            output.write_all(&pcm)?;
        } else {
            output.write_all(&vec![0; bytes])?;
        }
        time = end;
    }
    Ok(LegacyStreamCapture { request, had_gaps })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> DeviceEntry {
        let mut entry = DeviceEntry::new();
        entry.set_str(keys::KEY_DEVICE, "Sound");
        entry.set_str(keys::KEY_EFFECT, "Engine");
        entry.set_str(keys::KEY_DEVID, "virtual-sink");
        entry.set_int(keys::KEY_CHANNELS, 2);
        entry.set_int(keys::KEY_PAN, 1);
        entry.set_int(keys::KEY_VOLUME, 50);
        entry.set_int(keys::KEY_FPS, 60);
        entry
    }

    fn telemetry(rpm: u32) -> Telemetry {
        let mut frame = Telemetry::new();
        frame.set_rpms(rpm);
        frame.set_maxrpm(8_000);
        frame
    }

    #[test]
    fn rendering_is_repeatable_and_keeps_stream_metadata() {
        let entry = engine();
        let frame = telemetry(4_000);
        let frames = [LegacyFrame {
            time_ms: 0,
            telemetry: &frame,
            valid: true,
        }];
        let mut first = Vec::new();
        let capture = render_legacy_stream(&entry, &frames, 50, true, &mut first).unwrap();
        let mut second = Vec::new();
        render_legacy_stream(&entry, &frames, 50, true, &mut second).unwrap();
        assert_eq!(first, second);
        assert!(first.iter().any(|byte| *byte != 0));
        assert_eq!(first.len(), 50 * 48 * 2 * BYTES_PER_SAMPLE);
        assert_eq!(capture.request.mask, 2);
        assert_eq!(capture.request.volume_percent, 50);
        assert_eq!(capture.request.sink, "virtual-sink");
        assert!(!capture.had_gaps);
    }

    #[test]
    fn stale_and_invalid_intervals_are_silent_and_flagged() {
        let entry = engine();
        let frame = telemetry(4_000);
        let frames = [
            LegacyFrame {
                time_ms: 0,
                telemetry: &frame,
                valid: true,
            },
            LegacyFrame {
                time_ms: 150,
                telemetry: &frame,
                valid: false,
            },
        ];
        let mut pcm = Vec::new();
        let capture = render_legacy_stream(&entry, &frames, 200, true, &mut pcm).unwrap();
        assert!(capture.had_gaps);
        assert!(pcm[..100 * 48 * 4].iter().any(|byte| *byte != 0));
        assert!(pcm[100 * 48 * 4..].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn device_updates_at_its_configured_scheduler_interval() {
        let mut entry = engine();
        entry.set_int(keys::KEY_FPS, 50);
        let silent = telemetry(0);
        let active = telemetry(4_000);
        let frames = [
            LegacyFrame {
                time_ms: 0,
                telemetry: &silent,
                valid: true,
            },
            LegacyFrame {
                time_ms: 5,
                telemetry: &active,
                valid: true,
            },
        ];
        let mut pcm = Vec::new();
        render_legacy_stream(&entry, &frames, 60, true, &mut pcm).unwrap();
        assert!(pcm[..20 * 48 * 4].iter().all(|byte| *byte == 0));
        assert!(pcm[20 * 48 * 4..].iter().any(|byte| *byte != 0));
    }

    #[test]
    fn emitted_pcm_matches_direct_legacy_voice_updates() {
        let mut entry = engine();
        entry.set_int(keys::KEY_FPS, 50);
        let first = telemetry(2_000);
        let second = telemetry(6_000);
        let frames = [
            LegacyFrame {
                time_ms: 0,
                telemetry: &first,
                valid: true,
            },
            LegacyFrame {
                time_ms: 20,
                telemetry: &second,
                valid: true,
            },
        ];
        let mut actual = Vec::new();
        render_legacy_stream(&entry, &frames, 40, true, &mut actual).unwrap();
        let (_, voice) = open_voice(&entry, true).unwrap();
        let mut voice = voice.lock().unwrap();
        let mut expected = Vec::new();
        for (time, frame) in [(0, &first), (20, &second)] {
            let clock = VirtualClock::from_monotonic_ns((time + CLOCK_ORIGIN_MS) * NS_PER_MS);
            voice.update(frame, &clock);
            expected.extend(voice.render(20 * 48 * 2 * BYTES_PER_SAMPLE));
        }
        assert_eq!(actual, expected);
    }

    #[test]
    fn rejects_missing_metadata_noise_and_bad_timestamps_before_writing() {
        let mut entry = engine();
        let frame = telemetry(4_000);
        let frames = [LegacyFrame {
            time_ms: 0,
            telemetry: &frame,
            valid: true,
        }];
        let mut pcm = Vec::new();
        entry.remove(keys::KEY_DEVID);
        assert!(render_legacy_stream(&entry, &frames, 50, true, &mut pcm).is_err());
        entry.set_str(keys::KEY_DEVID, "virtual-sink");
        entry.set_int(keys::KEY_NOISE, 1);
        assert!(render_legacy_stream(&entry, &frames, 50, true, &mut pcm).is_err());
        entry.set_int(keys::KEY_NOISE, 0);
        assert!(render_legacy_stream(&entry, &frames, 0, true, &mut pcm).is_err());
        assert!(pcm.is_empty());
    }
}
