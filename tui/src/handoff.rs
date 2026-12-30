//! Detect, report, and hand off companion tools. Cargopit does not own their UIs.

use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{anyhow, Result};

use crate::config::DeviceEntry;
use crate::consts;
use crate::paths;
use crate::process;
use crate::schema::DeviceClass;
use crate::simd_config::{SimdConfig, SimdSim};

pub fn companion_binary(name: &str) -> Option<PathBuf> {
    process::find_binary(name)
}

pub fn launch_companion(name: &str) -> Result<()> {
    let Some(path) = companion_binary(name) else {
        return Err(anyhow!("{} is not installed", name));
    };
    Command::new(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(|_| ())
        .map_err(|err| anyhow!("could not start {name}: {err}"))
}

pub fn copy_text(text: &str) -> bool {
    clipboard_commands()
        .iter()
        .any(|command| write_clipboard(command, text))
}

pub fn steam_launch_option(exe: &Path) -> String {
    format!(
        "{}={} {}",
        consts::BRIDGE_ENV,
        exe.display(),
        consts::STEAM_COMMAND
    )
}

pub fn bridge_exe_path(exe_name: &str) -> Option<PathBuf> {
    bridge_asset_dirs()
        .into_iter()
        .map(|dir| dir.join(exe_name))
        .find(|path| path.is_file())
}

pub fn bridge_process_running(exe_name: &str, listing: &str) -> bool {
    listing.contains(exe_name)
}

pub fn bridge_exe_for_sim(sim: &SimdSim) -> Option<&'static str> {
    if sim.telemetry_source() == consts::SIMD_TELEMETRY_UDP {
        return None;
    }
    bridge_exe_for_name(sim.name())
}

pub fn bridge_exe_for_name(name: &str) -> Option<&'static str> {
    let key = normalize_sim_name(name);
    consts::BRIDGE_EXE_BY_SIM
        .iter()
        .find(|(sim, _)| *sim == key)
        .map(|(_, exe)| *exe)
}

pub fn profile_has_moza(devices: &[DeviceEntry]) -> bool {
    devices.iter().any(is_moza_device)
}

pub fn profile_has_oversteer_wheel(devices: &[DeviceEntry]) -> bool {
    devices.iter().any(is_oversteer_device)
}

fn is_moza_device(device: &DeviceEntry) -> bool {
    if device.class() != DeviceClass::Serial {
        return false;
    }
    let subtype = device.get_str(consts::KEY_SUBTYPE).unwrap_or("");
    consts::MOZA_WHEEL_SUBTYPES.contains(&subtype)
}

fn is_oversteer_device(device: &DeviceEntry) -> bool {
    device.class() == DeviceClass::Usb
        && device.get_str(consts::KEY_SUBTYPE) == Some(consts::SUBTYPE_LOGITECH_G29)
}

fn normalize_sim_name(name: &str) -> String {
    name.chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .flat_map(|ch| ch.to_lowercase())
        .collect()
}

fn bridge_asset_dirs() -> Vec<PathBuf> {
    vec![
        paths::data_home()
            .join(consts::CONFIG_DIR_NAME)
            .join(consts::BRIDGE_DIR_NAME)
            .join(consts::BRIDGE_ASSETS_DIR),
        paths::source_root()
            .join(consts::BRIDGE_DIR_NAME)
            .join(consts::BRIDGE_ASSETS_DIR),
    ]
}

fn clipboard_commands() -> [&'static [&'static str]; 3] {
    [
        consts::CLIPBOARD_WL_COPY,
        consts::CLIPBOARD_XCLIP,
        consts::CLIPBOARD_XSEL,
    ]
}

fn write_clipboard(command: &[&str], text: &str) -> bool {
    let Some((bin, args)) = command.split_first() else {
        return false;
    };
    let Ok(mut child) = Command::new(bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let Some(mut stdin) = child.stdin.take() else {
        return false;
    };
    if stdin.write_all(text.as_bytes()).is_err() {
        return false;
    }
    drop(stdin);
    child.wait().is_ok_and(|status| status.success())
}

pub fn simd_sim_for_title<'a>(simd: &'a SimdConfig, title: &str) -> Option<&'a SimdSim> {
    let key = normalize_sim_name(title);
    simd.sims
        .iter()
        .find(|sim| normalize_sim_name(sim.name()) == key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::libconfig::Value;
    use crate::simd_config::SimdSim;

    #[test]
    fn steam_launch_option_uses_bridge_env() {
        let option = steam_launch_option(Path::new("/opt/acbridge.exe"));
        assert!(option.starts_with(consts::BRIDGE_ENV));
        assert!(option.contains("/opt/acbridge.exe"));
        assert!(option.ends_with(consts::STEAM_COMMAND));
    }

    #[test]
    fn ac_and_acc_share_acbridge() {
        assert_eq!(
            bridge_exe_for_name("AssettoCorsa"),
            Some(consts::BRIDGE_EXE_AC)
        );
        assert_eq!(
            bridge_exe_for_name("Assetto Corsa Competizione"),
            Some(consts::BRIDGE_EXE_AC)
        );
        assert_eq!(
            bridge_exe_for_name("Automobilista2"),
            Some(consts::BRIDGE_EXE_PCARS2)
        );
        assert_eq!(bridge_exe_for_name("DirtRally2"), None);
    }

    #[test]
    fn udp_sim_does_not_need_a_bridge() {
        let sim = SimdSim {
            settings: vec![
                (
                    consts::SIMD_FIELD_NAME.to_string(),
                    Value::String("AssettoCorsa".into()),
                ),
                (
                    consts::SIMD_FIELD_TELEMETRY.to_string(),
                    Value::String(consts::SIMD_TELEMETRY_UDP.into()),
                ),
            ],
        };
        assert_eq!(bridge_exe_for_sim(&sim), None);
    }
}
