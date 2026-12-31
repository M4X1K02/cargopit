//! Fit and rerender caller-selected cases using the offline Pulse model.

use std::{env, error::Error};

use cargopit::haptics_pair::{fit_cases_with_new_events, render_pair, NewEventCase, PairCase};
use cargopit_devices::{transport::PULSE_RATE, MS_PER_SECOND};
use cargopit_haptics::haptics_migration::active_windows;

mod common;

const NEW_EVENT: &str = "--new-event";
const NEW_EVENT_ARG_COUNT: usize = 3;

struct CasePaths<'a> {
    matched: &'a [String],
    events: Vec<(&'a str, &'a str)>,
}

fn split_cases(args: &[String]) -> Result<CasePaths<'_>, &'static str> {
    let first_event = args
        .iter()
        .position(|arg| arg == NEW_EVENT)
        .unwrap_or(args.len());
    let (cases, events) = args.split_at(first_event);
    if cases.is_empty() || !events.len().is_multiple_of(NEW_EVENT_ARG_COUNT) {
        return Err(
            "provide matched cases followed by --new-event LEGACY_SYNTHETIC CANDIDATE_EVENT pairs",
        );
    }
    let mut pairs = Vec::new();
    for pair in events.as_chunks::<NEW_EVENT_ARG_COUNT>().0 {
        if pair[0] != NEW_EVENT || pair[1] == NEW_EVENT || pair[2] == NEW_EVENT {
            return Err("invalid --new-event pair");
        }
        pairs.push((pair[1].as_str(), pair[2].as_str()));
    }
    Ok(CasePaths {
        matched: cases,
        events: pairs,
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [config, profile, device, supports_haptics, threshold, window_ms, paths @ ..] =
        args.as_slice()
    else {
        return Err("usage: shaker_fit CONFIG PROFILE DEVICE SUPPORTS_HAPTICS RMS_THRESHOLD WINDOW_MS CASE_JSON... [--new-event LEGACY_SYNTHETIC CANDIDATE_EVENT]...".into());
    };
    let CasePaths {
        matched: paths,
        events: event_paths,
    } = split_cases(paths)?;
    let entry = common::device(config, profile, device)?;
    let sink = common::sink(&entry)?;
    let supports_haptics = supports_haptics.parse::<bool>()?;
    let threshold = threshold.parse::<f64>()?;
    let window_ms = window_ms.parse::<u64>()?;
    let window_frames = usize::try_from(
        u64::from(PULSE_RATE)
            .checked_mul(window_ms)
            .ok_or("window duration is too large")?
            / MS_PER_SECOND,
    )?;
    let mut replays = paths
        .iter()
        .map(|path| common::replay(path))
        .collect::<Result<Vec<_>, _>>()?;
    let masks = replays
        .iter()
        .map(|replay| {
            let pair = render_pair(&entry, replay, sink, supports_haptics)?;
            active_windows(
                &pair.legacy,
                usize::from(pair.request.channels),
                window_frames,
                threshold,
            )
            .ok_or_else(|| std::io::Error::other("invalid activity window or PCM"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut cases: Vec<_> = replays
        .iter_mut()
        .zip(&masks)
        .map(|(replay, active)| PairCase { replay, active })
        .collect();
    let synthetic = event_paths
        .iter()
        .map(|(path, _)| common::replay(path))
        .collect::<Result<Vec<_>, _>>()?;
    let mut event_replays = event_paths
        .iter()
        .map(|(_, path)| common::replay(path))
        .collect::<Result<Vec<_>, _>>()?;
    let mut events: Vec<_> = event_replays
        .iter_mut()
        .zip(&synthetic)
        .map(|(replay, synthetic_legacy)| NewEventCase {
            replay,
            synthetic_legacy,
        })
        .collect();
    let comparison =
        fit_cases_with_new_events(&entry, &mut cases, &mut events, sink, supports_haptics)?;
    let measurements: Vec<_> = comparison
        .measurements
        .iter()
        .map(|measurement| {
            serde_json::json!({
                "case": paths[measurement.case],
                "channel": measurement.channel,
                "rms_delta_db": measurement.rms_delta_db,
                "legacy_peak": measurement.legacy_peak,
                "candidate_peak": measurement.candidate_peak,
            })
        })
        .collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "stage": "offline_pulse_model_only",
            "migration_eligible": false,
            "rms_threshold": threshold,
            "window_ms": window_ms,
            "new_event_cases": event_paths.len(),
            "trims": comparison.trims,
            "measurements": measurements,
        }))?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_matched_cases_and_event_pairs_and_rejects_incomplete_input() {
        let args = ["drive", "--new-event", "baseline", "event"].map(str::to_owned);
        let paths = split_cases(&args).unwrap();
        assert_eq!(paths.matched, ["drive"]);
        assert_eq!(paths.events, [("baseline", "event")]);
        assert!(split_cases(&args[1..]).is_err());
        assert!(split_cases(&args[..3]).is_err());
    }
}
