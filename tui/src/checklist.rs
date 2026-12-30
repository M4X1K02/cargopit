//! Session checklist for the Rig home screen.

use crate::app::App;
use crate::consts;
use crate::diagnostics::Diagnostics;
use crate::handoff;
use crate::schema::DeviceClass;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChecklistRow {
    pub label: String,
    pub ok: bool,
    pub detail: String,
}

pub fn rows(app: &App, diag: &Diagnostics) -> Vec<ChecklistRow> {
    let mut rows = vec![
        flag_row(
            consts::CHECK_SIMD,
            app.status.simd_running,
            consts::BINARY_SIMD,
        ),
        flag_row(
            consts::CHECK_PLAY,
            app.status.cargopit_running,
            consts::BINARY_CARGOPIT,
        ),
        simapi_row(diag),
        devices_row(app, diag),
        sinks_row(app),
        groups_row(diag),
        flag_row(
            consts::CHECK_UDEV,
            diag.udev_present,
            consts::UDEV_RULES_PATH,
        ),
    ];
    if let Some(row) = bridge_row(app) {
        rows.push(row);
    }
    if let Some(row) = companion_row(app) {
        rows.push(row);
    }
    rows
}

fn flag_row(label: &str, ok: bool, detail: &str) -> ChecklistRow {
    ChecklistRow {
        label: label.to_string(),
        ok,
        detail: detail.to_string(),
    }
}

fn simapi_row(diag: &Diagnostics) -> ChecklistRow {
    ChecklistRow {
        label: consts::CHECK_SIMAPI.to_string(),
        ok: diag.simapi_live,
        detail: if diag.simapi_live {
            consts::LABEL_TELEMETRY_LIVE.to_string()
        } else if diag.simapi_exists {
            consts::CHECK_SIMAPI_MAPPED.to_string()
        } else {
            consts::SIMAPI_MISSING.to_string()
        },
    }
}

fn devices_row(app: &App, diag: &Diagnostics) -> ChecklistRow {
    let configured = app
        .current_profile()
        .map(|profile| profile.devices.len())
        .unwrap_or(0);
    ChecklistRow {
        label: consts::CHECK_DEVICES.to_string(),
        ok: crate::diagnostics::devices_healthy(configured, diag.missing),
        detail: format!(
            "{} {}  {} {}",
            consts::LABEL_CONNECTED,
            diag.connected,
            consts::LABEL_MISSING,
            diag.missing
        ),
    }
}

fn sinks_row(app: &App) -> ChecklistRow {
    let missing = missing_sound_sinks(app);
    ChecklistRow {
        label: consts::CHECK_SINKS.to_string(),
        ok: missing.is_empty(),
        detail: if missing.is_empty() {
            consts::CHECK_SINKS_OK.to_string()
        } else {
            missing.join(consts::CHECK_DETAIL_SEP)
        },
    }
}

fn groups_row(diag: &Diagnostics) -> ChecklistRow {
    let ok = diag.in_input && diag.in_dialout;
    ChecklistRow {
        label: consts::CHECK_GROUPS.to_string(),
        ok,
        detail: diag.groups.clone(),
    }
}

fn bridge_row(app: &App) -> Option<ChecklistRow> {
    let exe_name = needed_bridge_exe(app)?;
    let path = handoff::bridge_exe_path(exe_name);
    let running = handoff::bridge_process_running(exe_name, &app.process_listing);
    let ok = path.is_some() && (running || !app.telemetry_live);
    let detail = match path {
        Some(path) if running => format!("{} {}", consts::CHECK_BRIDGE_RUNNING, path.display()),
        Some(path) => path.display().to_string(),
        None => format!("{} {exe_name}", consts::CHECK_BRIDGE_MISSING),
    };
    Some(ChecklistRow {
        label: consts::CHECK_BRIDGE.to_string(),
        ok,
        detail,
    })
}

fn companion_row(app: &App) -> Option<ChecklistRow> {
    let devices = app.current_profile()?.devices.as_slice();
    if handoff::profile_has_moza(devices) {
        return Some(companion_status(
            consts::CHECK_BOXFLAT,
            consts::BINARY_BOXFLAT,
        ));
    }
    if handoff::profile_has_oversteer_wheel(devices) {
        return Some(companion_status(
            consts::CHECK_OVERSTEER,
            consts::BINARY_OVERSTEER,
        ));
    }
    None
}

fn companion_status(label: &str, binary: &str) -> ChecklistRow {
    let present = handoff::companion_binary(binary).is_some();
    ChecklistRow {
        label: label.to_string(),
        ok: present,
        detail: if present {
            binary.to_string()
        } else {
            format!("{} {binary}", consts::CHECK_COMPANION_MISSING)
        },
    }
}

pub fn needed_bridge_exe(app: &App) -> Option<&'static str> {
    if let Some(game) = app.running_games.first() {
        if let Some(sim) = handoff::simd_sim_for_title(&app.simd, &game.name) {
            return handoff::bridge_exe_for_sim(sim);
        }
        return handoff::bridge_exe_for_name(&game.name);
    }
    app.simd.sims.iter().find_map(handoff::bridge_exe_for_sim)
}

fn missing_sound_sinks(app: &App) -> Vec<String> {
    let Some(profile) = app.current_profile() else {
        return Vec::new();
    };
    profile
        .devices
        .iter()
        .filter(|device| device.enabled() && device.class() == DeviceClass::Sound)
        .filter_map(|device| {
            let devid = device.get_str(consts::KEY_DEVID).unwrap_or("");
            let presence = app.discovery.presence(
                device.class(),
                devid,
                device.get_str(consts::KEY_DEVPATH).unwrap_or(""),
            );
            if presence == consts::PRESENCE_MISSING {
                Some(devid.to_string())
            } else {
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::diagnostics::health_score;

    #[test]
    fn ready_health_requires_live_simapi() {
        let mapped_only = health_score(true, true, false, true);
        assert!(!mapped_only.all_met());
        let live = health_score(true, true, true, true);
        assert!(live.all_met());
    }
}
