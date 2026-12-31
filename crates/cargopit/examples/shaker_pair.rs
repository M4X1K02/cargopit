//! Export matched pre-Pulse streams for the isolated sink investigation.

use std::{env, error::Error, fs, path::Path};

use cargopit::haptics_pair::render_pair_raw;
use cargopit_devices::transport::{shaker_software_factors, PULSE_RATE};

mod common;

const BYTES_PER_SAMPLE: u8 = 2;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [config_path, profile_index, device_index, replay_path, supports_haptics, output] =
        args.as_slice()
    else {
        return Err(
            "usage: shaker_pair CONFIG PROFILE_INDEX DEVICE_INDEX REPLAY_JSON SUPPORTS_HAPTICS NEW_OUTPUT_DIR"
                .into(),
        );
    };
    let entry = common::device(config_path, profile_index, device_index)?;
    let sink = common::sink(&entry)?;
    let replay = common::replay(replay_path)?;
    let supports_haptics = supports_haptics.parse::<bool>()?;
    let pair = render_pair_raw(&entry, &replay, sink, supports_haptics)?;
    let factors = shaker_software_factors(&pair.request).ok_or("invalid channel count")?;
    let output = Path::new(output);
    fs::create_dir(output)?;
    fs::write(output.join("legacy.raw"), &pair.legacy)?;
    fs::write(output.join("candidate.raw"), &pair.candidate)?;
    let metadata = serde_json::json!({
        "sample_rate": PULSE_RATE,
        "bytes_per_sample": BYTES_PER_SAMPLE,
        "channels": pair.request.channels,
        "volume_percent": pair.request.volume_percent,
        "channel_mask": pair.request.mask,
        "active_channels": factors.iter().map(|factor| *factor > 0.0).collect::<Vec<_>>(),
        "configured_sink": pair.request.sink,
        "effect": pair.request.effect_name,
        "supports_haptics": supports_haptics,
        "pcm": "signed 16-bit little-endian before Pulse gain and mask",
    });
    fs::write(
        output.join("metadata.json"),
        serde_json::to_vec_pretty(&metadata)?,
    )?;
    Ok(())
}
