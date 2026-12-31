//! Temporary diagnostic: per-tick ABS detector values, legacy vs candidate.
//!
//! Runs the shared AbsBrakes detector three ways over the same resampled
//! frames: legacy device settings (threshold 0.22), the candidate default
//! (threshold 0.0 with the candidate's zero-velocity reset policy) and a
//! threshold-matched candidate. Prints one JSON object per tick.

use std::{env, error::Error, fs};

use cargopit_devices::{
    haptic::{HapticEffect, HapticSettings, TyreId, VibrationEffect},
    telemetry::Telemetry,
};
use cargopit_haptics::haptics_replay::Replay;

const TICK_MS: u64 = 16;
const FIRST_DT: f64 = 1.0 / 60.0;
const STEP_DT: f64 = 0.016;
const MAX_FRAME_AGE_MS: u64 = 100;

fn detector(threshold: f64) -> HapticEffect {
    HapticEffect::new(&HapticSettings {
        effect: VibrationEffect::AbsBrakes,
        tyre: TyreId::AllFour,
        threshold,
        ..HapticSettings::default()
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [replay_path, output] = args.as_slice() else {
        return Err("usage: abs_trigger_dump REPLAY_JSON OUTPUT_JSONL".into());
    };
    let replay: Replay = serde_json::from_str(&fs::read_to_string(replay_path)?)?;
    let mut leg = detector(0.22);
    let mut cand = detector(0.0);
    let mut candm = detector(0.22);
    let mut index = 0usize;
    let mut time = 0u64;
    let mut first = true;
    let output = fs::File::create(output)?;
    use std::io::Write;
    let mut writer = std::io::BufWriter::new(output);
    while time < replay.end_ms {
        while index + 1 < replay.frames.len() && replay.frames[index + 1].time_ms <= time {
            index += 1;
        }
        let source = &replay.frames[index];
        if time - source.time_ms >= MAX_FRAME_AGE_MS {
            break;
        }
        let telemetry: Telemetry = source.telemetry();
        let velocity = telemetry.velocity();
        let brake = telemetry.brake();
        let slip_max = (0..4)
            .map(|wheel| telemetry.tyre_slip(wheel).max(0.0))
            .fold(0.0f64, f64::max);
        let dt = if first { FIRST_DT } else { STEP_DT };
        first = false;
        let leg_play = leg.play(&telemetry, dt);
        // The candidate resets and stays silent at zero velocity without
        // advancing the filter; mirror that exactly.
        let (cand_play, candm_play) = if velocity == 0 {
            cand = detector(0.0);
            candm = detector(0.22);
            (0.0, 0.0)
        } else {
            (cand.play(&telemetry, dt), candm.play(&telemetry, dt))
        };
        writeln!(
            writer,
            r#"{{"t":{t},"brake":{brake},"vel":{velocity},"slip":{slip_max},"leg":{leg_play},"cand":{cand_play},"candm":{candm_play}}}"#,
            t = time,
        )?;
        time += TICK_MS;
    }
    Ok(())
}
