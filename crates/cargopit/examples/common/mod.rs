use std::{error::Error, fs};

use cargopit_config::{
    config::{parse_cargopit, DeviceEntry},
    keys,
};
use cargopit_haptics::haptics_replay::Replay;

pub fn device(path: &str, profile: &str, device: &str) -> Result<DeviceEntry, Box<dyn Error>> {
    let profile = profile.parse::<usize>()?;
    let device = device.parse::<usize>()?;
    let config = parse_cargopit(&fs::read_to_string(path)?)?;
    config
        .profiles
        .get(profile)
        .and_then(|profile| profile.devices.get(device))
        .cloned()
        .ok_or_else(|| "profile or device index is invalid".into())
}

pub fn sink(entry: &DeviceEntry) -> Result<&str, Box<dyn Error>> {
    entry
        .get_str(keys::KEY_DEVID)
        .ok_or_else(|| "missing sink".into())
}

pub fn replay(path: &str) -> Result<Replay, Box<dyn Error>> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
