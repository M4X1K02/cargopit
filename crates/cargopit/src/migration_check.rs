//! Read-only migration preflight for legacy profiles.
//!
//! This checks configured stream metadata only. It never authorizes migration:
//! representative sink-level PCM comparisons and post-trim verification are
//! still required, as are an activation format and apply/rollback support.

use cargopit_config::{
    config::{CargopitConfig, DeviceEntry, SimProfile},
    keys,
};
use cargopit_devices::{transport::ShakerRequest, DeviceKind};
use serde::Serialize;

use crate::{devices, sound_host};

const SUPPORTED_CHANNEL_COUNTS: [u8; 5] = [1, 2, 4, 6, 8];
const NO_NOISE: i64 = 0;
const SILENT_VOLUME: i64 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PreflightStatus {
    NoActiveShakers,
    Blocked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Blocker {
    MissingSink,
    UnknownEffect,
    NoiseNotDeterministic,
    StreamSettingsUnavailable,
    UnsupportedChannelCount,
    SilentStreamNeedsPreservation,
    MultipleSinkFormatsUnverified,
    DownstreamLevelsUnmeasured,
    MatchedCasesUnmeasured,
    PostTrimOutputUnverified,
    MigrationFormatUnavailable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RouteMetadata {
    pub sink: String,
    pub channels: u8,
    pub channel_mask: u32,
    pub volume_percent: i64,
    pub effect: String,
    pub tyre: Option<String>,
}

impl From<ShakerRequest> for RouteMetadata {
    fn from(request: ShakerRequest) -> Self {
        Self {
            sink: request.sink,
            channels: request.channels,
            channel_mask: request.mask,
            volume_percent: request.volume_percent,
            effect: request.effect_name,
            tyre: request.tyre_name,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeviceReport {
    pub index: usize,
    /// Disabled entries stay untouched and do not become active candidates.
    pub enabled: bool,
    pub route: Option<RouteMetadata>,
    pub blockers: Vec<Blocker>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProfileReport {
    pub index: usize,
    pub name: String,
    pub sim: String,
    pub car: String,
    pub status: PreflightStatus,
    pub devices: Vec<DeviceReport>,
    pub blockers: Vec<Blocker>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PreflightReport {
    pub profiles: Vec<ProfileReport>,
}

/// Inspect configuration without opening audio devices or modifying profiles.
/// No profile is eligible solely on the basis of this report.
pub fn inspect(config: &CargopitConfig) -> PreflightReport {
    PreflightReport {
        profiles: config
            .profiles
            .iter()
            .enumerate()
            .map(|(index, profile)| inspect_profile(index, profile))
            .collect(),
    }
}

fn inspect_profile(index: usize, profile: &SimProfile) -> ProfileReport {
    let mut devices: Vec<_> = profile
        .devices
        .iter()
        .enumerate()
        .filter(|(_, entry)| devices::entry_kind(entry) == DeviceKind::Sound)
        .map(|(index, entry)| inspect_device(index, entry))
        .collect();
    mark_inconsistent_formats(&mut devices);
    let active = devices.iter().any(|device| device.enabled);
    let blockers = if active {
        vec![
            Blocker::DownstreamLevelsUnmeasured,
            Blocker::MatchedCasesUnmeasured,
            Blocker::PostTrimOutputUnverified,
            Blocker::MigrationFormatUnavailable,
        ]
    } else {
        Vec::new()
    };
    ProfileReport {
        index,
        name: profile.name.clone(),
        sim: profile.sim.clone(),
        car: profile.car.clone(),
        status: if active {
            PreflightStatus::Blocked
        } else {
            PreflightStatus::NoActiveShakers
        },
        devices,
        blockers,
    }
}

fn inspect_device(index: usize, entry: &DeviceEntry) -> DeviceReport {
    if devices::device_skip(entry, false).is_some() {
        return DeviceReport {
            index,
            enabled: false,
            route: None,
            blockers: Vec::new(),
        };
    }
    let mut blockers = Vec::new();
    let sink = entry
        .get_str(keys::KEY_DEVID)
        .map(str::trim)
        .filter(|sink| !sink.is_empty());
    let effect = devices::device_effect(entry);
    if sink.is_none() {
        blockers.push(Blocker::MissingSink);
    }
    if effect.is_none() {
        blockers.push(Blocker::UnknownEffect);
    }
    if entry.get_i64(keys::KEY_NOISE).unwrap_or(NO_NOISE) != NO_NOISE {
        blockers.push(Blocker::NoiseNotDeterministic);
    }
    let route = match (sink, effect) {
        (Some(sink), Some(effect)) => request_metadata(entry, effect, sink, &mut blockers),
        _ => None,
    };
    DeviceReport {
        index,
        enabled: true,
        route,
        blockers,
    }
}

fn request_metadata(
    entry: &DeviceEntry,
    effect: i32,
    sink: &str,
    blockers: &mut Vec<Blocker>,
) -> Option<RouteMetadata> {
    let opened = sound_host::open_sound(entry, effect, sink, true);
    let Some(request) = opened.request.filter(|_| opened.voice.is_some()) else {
        blockers.push(Blocker::StreamSettingsUnavailable);
        return None;
    };
    if !SUPPORTED_CHANNEL_COUNTS.contains(&request.channels) {
        blockers.push(Blocker::UnsupportedChannelCount);
    }
    if request.volume_percent == SILENT_VOLUME {
        blockers.push(Blocker::SilentStreamNeedsPreservation);
    }
    Some(request.into())
}

fn mark_inconsistent_formats(devices: &mut [DeviceReport]) {
    let inconsistent: Vec<_> = devices
        .iter()
        .map(|device| {
            let Some(route) = &device.route else {
                return false;
            };
            devices
                .iter()
                .filter_map(|other| other.route.as_ref())
                .any(|other| other.sink == route.sink && other.channels != route.channels)
        })
        .collect();
    for (device, inconsistent) in devices.iter_mut().zip(inconsistent) {
        if inconsistent {
            device.blockers.push(Blocker::MultipleSinkFormatsUnverified);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(sink: &str, channels: i64) -> DeviceEntry {
        let mut entry = DeviceEntry::new();
        entry.set_str(keys::KEY_DEVICE, keys::CLASS_SOUND);
        entry.set_str(keys::KEY_EFFECT, "Engine");
        entry.set_str(keys::KEY_DEVID, sink);
        entry.set_int(keys::KEY_CHANNELS, channels);
        entry
    }

    #[test]
    fn reports_disabled_and_configured_streams_without_changing_configuration() {
        let mut disabled = sound("disabled-sink", 2);
        disabled.set_bool(keys::KEY_ENABLED, false);
        let mut stereo = sound("virtual", 2);
        stereo.set_int(keys::KEY_PAN, 1);
        stereo.set_int(keys::KEY_VOLUME, 50);
        let mut config = CargopitConfig::default();
        config.profiles[0].name = "profile".into();
        config.profiles[0].devices = vec![disabled, stereo];
        let original = config.clone();
        let report = inspect(&config);
        assert_eq!(config, original);
        let profile = &report.profiles[0];
        assert_eq!(profile.status, PreflightStatus::Blocked);
        assert!(!profile.devices[0].enabled);
        assert!(profile.devices[0].route.is_none());
        let route = profile.devices[1].route.as_ref().unwrap();
        assert_eq!(route.sink, "virtual");
        assert_eq!(route.channels, 2);
        assert_eq!(route.channel_mask, 2);
        assert_eq!(route.volume_percent, 50);
        assert!(profile.blockers.contains(&Blocker::MatchedCasesUnmeasured));
        assert!(profile
            .blockers
            .contains(&Blocker::DownstreamLevelsUnmeasured));
        assert!(profile
            .blockers
            .contains(&Blocker::PostTrimOutputUnverified));
        assert!(
            serde_json::to_value(report).unwrap()["profiles"][0]["devices"][0]["enabled"] == false
        );
    }

    #[test]
    fn detects_missing_and_incompatible_streams_without_faking_eligibility() {
        let mut unknown = sound("", 2);
        unknown.set_str(keys::KEY_EFFECT, "unknown-effect");
        unknown.set_int(keys::KEY_NOISE, 1);
        let mut silent = sound("shared", 3);
        silent.set_int(keys::KEY_VOLUME, 0);
        let stereo = sound("shared", 2);
        let mut config = CargopitConfig::default();
        config.profiles[0].devices = vec![unknown, silent, stereo];
        let report = inspect(&config);
        let profile = &report.profiles[0];
        let bad = &profile.devices[0];
        assert!(bad.blockers.contains(&Blocker::MissingSink));
        assert!(bad.blockers.contains(&Blocker::UnknownEffect));
        assert!(bad.blockers.contains(&Blocker::NoiseNotDeterministic));
        assert!(bad.route.is_none());
        assert!(profile.devices[1]
            .blockers
            .contains(&Blocker::UnsupportedChannelCount));
        assert!(profile.devices[1]
            .blockers
            .contains(&Blocker::SilentStreamNeedsPreservation));
        assert!(profile.devices[1]
            .blockers
            .contains(&Blocker::MultipleSinkFormatsUnverified));
        assert!(profile.devices[2]
            .blockers
            .contains(&Blocker::MultipleSinkFormatsUnverified));
        assert_eq!(profile.status, PreflightStatus::Blocked);
    }

    #[test]
    fn profiles_without_enabled_sound_are_not_candidates() {
        let mut config = CargopitConfig::default();
        let mut disabled = sound("virtual", 2);
        disabled.set_bool(keys::KEY_ENABLED, false);
        let mut usb = DeviceEntry::new();
        usb.set_str(keys::KEY_DEVICE, keys::CLASS_USB);
        config.profiles[0].devices = vec![disabled, usb];
        let report = inspect(&config);
        assert_eq!(report.profiles[0].status, PreflightStatus::NoActiveShakers);
        assert_eq!(report.profiles[0].devices.len(), 1);
        assert!(report.profiles[0].blockers.is_empty());
    }
}
