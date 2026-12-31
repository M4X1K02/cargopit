//! Opens a configured profile and dispatches telemetry to its device adapters.
//! Each opened entry owns its device record, protocol state, and port handles.

mod lua;
mod moza;
mod pedals;
mod ports;
mod revburner;
mod serial_devices;
mod simled;
mod sound_device;
mod usb_wheels;

#[cfg(test)]
mod tests;

use pedals::{csl_duration, csl_vibration_phrase};
use ports::*;

use std::cell::{Cell, RefCell};
use std::fs::OpenOptions as FileOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::clock::{SystemClock, VirtualClock};
use crate::haptic::{
    HapticEffect, HapticPlay, HapticSettings, HapticTrace, Modulation, TyreId, VibrationEffect,
};
use crate::lua_host::{lua_detail, LuaHost, LuaLedLevel, LuaLedLog, LuaLedMode};
use crate::serial::{self, MozaKsWheel, MozaNewWheel};
use crate::sound::SharedShaker;
use crate::telemetry::Telemetry;
use crate::transport::{PulseSession, RealHid, RealSerial, ShakerRequest, ShareWarning};
use crate::usb::{self, TachPulses};
use crate::{tick_interval_ms, DeviceKind, SimDevice, DEFAULT_DEVICE_FPS};
use cargopit_config::config::{CargopitConfig, DeviceEntry};
use cargopit_config::keys::{self, CLASS_SERIAL, CLASS_SOUND, CLASS_USB};
use cargopit_config::names;
use cargopit_config::paths;
use cargopit_config::tach;
use cargopit_config::tach::ERR_TACH_XML_EMPTY;
use cargopit_config::Value;

use crate::notices as messages;
use crate::notices::Level;
use crate::sound_host;

pub const REVBURNER_VENDOR_ID: u16 = 0x04d8;
pub const REVBURNER_PRODUCT_ID: u16 = 0x0102;

struct Considered {
    setup_notices: Vec<InitNotice>,
    notices: Vec<InitNotice>,
    opened: Option<OpenedDevice>,
}

struct OpenedDevice {
    device: SimDevice,
    effect: Option<i32>,
    adapter: Box<dyn DeviceAdapter>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ShutdownOrder {
    Tachometer,
    G29,
    CammusC5,
    Moza,
    SerialHaptic,
    SimLed,
}

const SHUTDOWN_ORDER: &[ShutdownOrder] = &[
    ShutdownOrder::Tachometer,
    ShutdownOrder::G29,
    ShutdownOrder::CammusC5,
    ShutdownOrder::Moza,
    ShutdownOrder::SerialHaptic,
    ShutdownOrder::SimLed,
];

trait DeviceAdapter {
    fn tick(&mut self, frame: &Telemetry, now_ns: u64) -> Vec<InitNotice>;

    fn shutdown_order(&self) -> Option<ShutdownOrder> {
        None
    }
    fn release(&mut self, _now_ns: u64) -> Vec<InitNotice> {
        Vec::new()
    }
    fn close(&mut self, _notices: &mut Vec<InitNotice>) {}
    fn close_script(&mut self, _notices: &mut Vec<InitNotice>) {}
    fn close_sysfs(&mut self) {}
    fn usb_wheel_or_pedal(&self) -> bool {
        false
    }

    fn hid_port(&self) -> Option<&HidPort> {
        None
    }
    fn serial_port(&self) -> Option<&SerialPort> {
        None
    }
    fn captured_sysfs(&self) -> Option<&[Vec<u8>]> {
        None
    }
    fn sound_request(&self) -> Option<&ShakerRequest> {
        None
    }
    fn sound_voice(&self) -> Option<&SharedShaker> {
        None
    }
}

pub struct OpenedDevices {
    entries: Vec<OpenedDevice>,
}

impl OpenedDevices {
    pub fn empty() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn device(&self, index: usize) -> Option<&SimDevice> {
        Some(&self.entries.get(index)?.device)
    }

    pub fn effect(&self, index: usize) -> Option<i32> {
        self.entries.get(index)?.effect
    }

    pub fn needs_tyre_diameter(&self) -> bool {
        self.entries
            .iter()
            .filter_map(|entry| entry.effect)
            .any(crate::haptic::device_needs_tyre_diameter)
    }

    pub fn interval_ms(&self, index: usize) -> u64 {
        self.device(index)
            .map(SimDevice::interval_ms)
            .unwrap_or(tick_interval_ms(DEFAULT_DEVICE_FPS))
    }

    pub fn tick(&mut self, index: usize, frame: &Telemetry, now_ns: u64) -> Vec<InitNotice> {
        let Some(opened) = self.entries.get_mut(index) else {
            return Vec::new();
        };
        opened.adapter.tick(frame, now_ns)
    }

    pub fn release(&mut self, now_ns: u64) -> Vec<InitNotice> {
        let mut notices = Vec::new();
        for opened in &self.entries {
            if opened.device.kind() != DeviceKind::Usb {
                continue;
            }
            notices.push(notice(Level::Trace, messages::MSG_USB_DEVICE_FREE));
            if opened.adapter.usb_wheel_or_pedal() {
                notices.push(notice(Level::Trace, messages::MSG_WHEEL_DEVICE_FREE));
            }
        }
        // Blank outputs before closing any shared serial port.
        for order in SHUTDOWN_ORDER {
            for opened in &mut self.entries {
                if opened.adapter.shutdown_order() == Some(*order) {
                    notices.extend(opened.adapter.release(now_ns));
                }
            }
        }
        for opened in &mut self.entries {
            if opened.adapter.hid_port().is_some() {
                opened.adapter.close(&mut notices);
            }
        }
        for opened in &mut self.entries {
            if opened.adapter.serial_port().is_some() {
                opened.adapter.close(&mut notices);
            }
        }
        for opened in &mut self.entries {
            opened.adapter.close_script(&mut notices);
        }
        for opened in &mut self.entries {
            opened.adapter.close_sysfs();
        }
        notices
    }

    pub fn captured_sound(&self, index: usize) -> Option<&ShakerRequest> {
        self.entries.get(index)?.adapter.sound_request()
    }

    pub fn sound_voice(&self, index: usize) -> Option<&SharedShaker> {
        self.entries.get(index)?.adapter.sound_voice()
    }

    pub fn rendered_sound(&self, index: usize, nbytes: usize) -> Option<Vec<u8>> {
        let mut voice = self
            .sound_voice(index)?
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        Some(voice.render(nbytes))
    }

    pub fn hid_handles(&self) -> usize {
        self.entries
            .iter()
            .filter_map(|opened| opened.adapter.hid_port())
            .filter(|port| port.is_live())
            .count()
    }

    pub fn captured_reports(&self, index: usize) -> Option<&[Vec<u8>]> {
        self.entries.get(index)?.adapter.hid_port()?.captured()
    }

    pub fn captured_sysfs(&self, index: usize) -> Option<&[Vec<u8>]> {
        self.entries.get(index)?.adapter.captured_sysfs()
    }

    pub fn captured_serial(&self, index: usize) -> Option<Vec<Vec<u8>>> {
        self.entries.get(index)?.adapter.serial_port()?.captured()
    }

    pub fn opened_serial_baud(&self, index: usize) -> Option<u32> {
        self.entries.get(index)?.adapter.serial_port()?.baud()
    }
}

#[derive(Clone, Copy)]
struct OpenOptions {
    slot: i32,
    id: i32,
    disable_audio: bool,
    use_pulses: bool,
    supports_haptics: bool,
}

struct Family {
    matches: fn(&DeviceEntry) -> bool,
    open: fn(
        &DeviceEntry,
        OpenOptions,
        &mut PortFactory<'_>,
        Option<&mut PulseSession>,
    ) -> Considered,
}

const FAMILIES: &[Family] = &[
    revburner::REVBURNER,
    serial_devices::SHIFTLIGHTS,
    serial_devices::SIMWIND,
    serial_devices::SERIAL_HAPTIC,
    simled::SIMLED_CUSTOM,
    simled::SIMLED,
    serial_devices::ARDUINO_CUSTOM,
    moza::MOZA,
    moza::MOZA_R5,
    moza::MOZA_KS,
    sound_device::SOUND,
    usb_wheels::G29,
    usb_wheels::C5,
    usb_wheels::C12,
    usb_wheels::GT,
    pedals::CSL,
    pedals::P1000,
    pedals::SIMNET,
];

fn consider_entry(
    entry: &DeviceEntry,
    options: OpenOptions,
    ports: &mut PortFactory<'_>,
    pulse: Option<&mut PulseSession>,
) -> Considered {
    if let Some(family) = FAMILIES.iter().find(|family| (family.matches)(entry)) {
        return (family.open)(entry, options, ports, pulse);
    }
    if usb_wheel_entry(entry) {
        return consider_unknown_wheel(
            entry,
            options.slot,
            options.disable_audio,
            options.supports_haptics,
        );
    }
    consider_closed(entry, options.slot, options.disable_audio)
}

fn open_profile_with(
    config: &CargopitConfig,
    index: usize,
    disable_audio: bool,
    use_pulses: bool,
    supports_haptics: bool,
    mut pulse: Option<&mut PulseSession>,
    mode: PortMode<'_>,
) -> ProfileLoad {
    let Some(profile) = config.profiles.get(index) else {
        return ProfileLoad {
            devices: OpenedDevices::empty(),
            setup_notices: Vec::new(),
            notices: Vec::new(),
        };
    };

    let mut devices = OpenedDevices::empty();
    let mut setup_notices = Vec::new();
    let mut notices = Vec::new();
    let mut ports = PortFactory::new(mode);
    for (slot, entry) in profile.devices.iter().enumerate() {
        let options = OpenOptions {
            slot: i32::try_from(slot).unwrap_or(i32::MAX),
            id: devices.len() as i32,
            disable_audio,
            use_pulses,
            supports_haptics,
        };
        setup_notices.extend(device_parse_notices(entry));
        let considered = consider_entry(entry, options, &mut ports, pulse.as_deref_mut());
        setup_notices.extend(considered.setup_notices);
        notices.extend(considered.notices);
        if let Some(opened) = considered.opened {
            devices.entries.push(opened);
        }
    }
    notices.push(notice(
        Level::Info,
        messages::initialized_devices_message(i32::try_from(devices.len()).unwrap_or(i32::MAX)),
    ));
    for opened in &devices.entries {
        let device = &opened.device;
        notices.push(notice(
            Level::Info,
            messages::starting_device_message(
                c_device_type(device.kind()),
                device.id(),
                device.fps(),
            ),
        ));
    }
    ProfileLoad {
        devices,
        setup_notices,
        notices,
    }
}

const CONFIG_INDEX_FIRST: i32 = 0;
const USE_PULSES_DURING_PLAY: bool = false;
const PROBE_OPEN_NS: u64 = 0;
const ASSUME_SIM_SUPPORTS_HAPTICS: bool = true;
const HAPTIC_AMPLITUDE_UNITY: i64 = 100;
const HAPTIC_MOTOR_DEFAULT: i64 = 1;
const HAPTIC_FREQUENCY_DEFAULT: i64 = 0;
const HAPTIC_DURATION_UNSET: f64 = 0.0;
const GEAR_DURATION_DEFAULT_S: f64 = 0.125;
const HAPTIC_THRESHOLD_DEFAULT: f64 = 0.0;
const HAPTIC_STATE_IDLE: f64 = 0.0;

pub struct InitNotice {
    pub level: Level,
    pub message: String,
}

pub struct ProfileLoad {
    pub devices: OpenedDevices,
    pub setup_notices: Vec<InitNotice>,
    pub notices: Vec<InitNotice>,
}

fn haptic_notices(traces: &[HapticTrace]) -> Vec<InitNotice> {
    traces.iter().map(haptic_notice).collect()
}

fn haptic_notice(trace: &HapticTrace) -> InitNotice {
    match trace {
        HapticTrace::SlipFromSim(wheels) => {
            notice(Level::Trace, messages::wheelslip_from_sim_message(wheels))
        }
        HapticTrace::SlipCalculated(wheels) => {
            notice(Level::Trace, messages::wheelslip_calculated_message(wheels))
        }
        HapticTrace::Velocities { x, y, z } => {
            notice(Level::Trace, messages::velocities_message(*x, *y, *z))
        }
        HapticTrace::Slip(play) => notice(Level::Trace, messages::slip_is_message(*play)),
        HapticTrace::Lock(play) => notice(Level::Trace, messages::lock_is_message(*play)),
        HapticTrace::Abs(play) => notice(Level::Trace, messages::abs_is_message(*play)),
        HapticTrace::Suspension(play) => {
            notice(Level::Trace, messages::suspension_is_message(*play))
        }
        HapticTrace::Unknown(kind) => notice(Level::Warn, messages::unknown_effect_message(*kind)),
    }
}

pub fn profile_index(profile_count: usize, requested: i32) -> Option<usize> {
    if profile_count == 0 {
        return None;
    }
    if requested < CONFIG_INDEX_FIRST {
        return Some(0);
    }
    if requested as usize >= profile_count {
        return None;
    }
    Some(requested as usize)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceSkip {
    Disabled,
    AudioDisabled,
}

pub fn device_skip(entry: &DeviceEntry, disable_audio: bool) -> Option<DeviceSkip> {
    if entry.get_bool(keys::KEY_ENABLED) == Some(false) {
        return Some(DeviceSkip::Disabled);
    }
    if disable_audio && entry_kind(entry) == DeviceKind::Sound {
        return Some(DeviceSkip::AudioDisabled);
    }
    None
}

pub fn open_profile_at(
    config: &CargopitConfig,
    index: usize,
    disable_audio: bool,
    now_ns: u64,
    supports_haptics: bool,
    pulse: Option<&mut PulseSession>,
) -> ProfileLoad {
    open_profile_with(
        config,
        index,
        disable_audio,
        USE_PULSES_DURING_PLAY,
        supports_haptics,
        pulse,
        PortMode::Live { now_ns },
    )
}

pub fn open_profile_probed<F>(
    config: &CargopitConfig,
    index: usize,
    disable_audio: bool,
    use_pulses: bool,
    probe: F,
) -> ProfileLoad
where
    F: FnMut(u16, u16) -> bool,
{
    open_profile_ports(
        config,
        index,
        disable_audio,
        use_pulses,
        PROBE_OPEN_NS,
        probe,
        |_path| true,
    )
}

pub fn open_profile_ports<H, S>(
    config: &CargopitConfig,
    index: usize,
    disable_audio: bool,
    use_pulses: bool,
    now_ns: u64,
    mut hid: H,
    mut serial: S,
) -> ProfileLoad
where
    H: FnMut(u16, u16) -> bool,
    S: FnMut(&str) -> bool,
{
    open_profile_with(
        config,
        index,
        disable_audio,
        use_pulses,
        ASSUME_SIM_SUPPORTS_HAPTICS,
        None,
        PortMode::Probe {
            hid: &mut hid,
            serial: &mut serial,
            sysfs: None,
            now_ns,
            led_reply: None,
        },
    )
}

fn device_parse_notices(entry: &DeviceEntry) -> Vec<InitNotice> {
    let mut notices = device_trace_notices(entry);
    notices.extend(device_class_notices(entry));
    notices.extend(fps_notices(entry));
    notices.extend(serial_port_notices(entry));
    notices.extend(haptic_settings_notices(entry));
    notices
}

fn fps_notices(entry: &DeviceEntry) -> Vec<InitNotice> {
    if !reached_fps_clamp(entry) {
        return Vec::new();
    }
    let fps = requested_fps(entry);
    if fps < keys::FPS_MIN {
        return vec![notice(Level::Warn, messages::fps_below_message(fps))];
    }
    if fps > keys::FPS_MAX {
        return vec![notice(Level::Warn, messages::fps_above_message(fps))];
    }
    Vec::new()
}

fn reached_fps_clamp(entry: &DeviceEntry) -> bool {
    names::map_device(
        entry.get_str(keys::KEY_DEVICE).unwrap_or(""),
        entry.get_str(keys::KEY_TYPE).unwrap_or(""),
    )
    .is_ok()
}

fn requested_fps(entry: &DeviceEntry) -> i32 {
    let Some(value) = entry.get_i64(keys::KEY_FPS) else {
        return keys::FPS_DEFAULT;
    };
    i32_from_config(value)
}

fn serial_port_notices(entry: &DeviceEntry) -> Vec<InitNotice> {
    if lookup_device_class(entry.get_str(keys::KEY_DEVICE)) != Some(names::DEVICE_SERIAL) {
        return Vec::new();
    }
    vec![notice(
        Level::Trace,
        messages::serial_port_settings_message(
            serial_setup_baud(entry),
            serial_setup_ampfactor(entry),
            serial_setup_fanpower(entry),
        ),
    )]
}

fn serial_setup_baud(entry: &DeviceEntry) -> i32 {
    let baud = entry
        .get(keys::KEY_BAUD)
        .and_then(Value::strict_i64)
        .unwrap_or(keys::BAUD_DEFAULT);
    i32_from_config(baud)
}

fn serial_setup_ampfactor(entry: &DeviceEntry) -> f64 {
    entry
        .get(keys::KEY_AMPFACTOR)
        .and_then(Value::strict_f64)
        .unwrap_or(keys::AMPFACTOR_DEFAULT)
}

fn serial_setup_fanpower(entry: &DeviceEntry) -> f64 {
    entry
        .get(keys::KEY_FANPOWER)
        .and_then(Value::strict_f64)
        .unwrap_or(keys::FANPOWER_DEFAULT)
}

fn i32_from_config(value: i64) -> i32 {
    match i32::try_from(value) {
        Ok(parsed) => parsed,
        Err(_) if value < 0 => i32::MIN,
        Err(_) => i32::MAX,
    }
}

fn device_trace_notices(entry: &DeviceEntry) -> Vec<InitNotice> {
    let mut notices = vec![
        notice(
            Level::Trace,
            messages::device_type_message(slog_name(entry.get_str(keys::KEY_DEVICE))),
        ),
        notice(
            Level::Trace,
            messages::device_subtype_message(slog_name(entry.get_str(keys::KEY_TYPE))),
        ),
    ];
    let Some(path) = entry.get_str(keys::KEY_CONFIG) else {
        return notices;
    };
    notices.push(notice(
        Level::Trace,
        messages::device_config_file_message(path),
    ));
    notices
}

fn device_class_notices(entry: &DeviceEntry) -> Vec<InitNotice> {
    let class_name = entry.get_str(keys::KEY_DEVICE);
    let Some(class) = lookup_device_class(class_name) else {
        return vec![notice(
            Level::Info,
            messages::invalid_device_type_message(slog_name(class_name)),
        )];
    };
    if let Some(invalid) = invalid_subtype_notice(class, entry.get_str(keys::KEY_TYPE)) {
        return vec![invalid];
    }
    match invalid_subsubtype_notice(class, entry.get_str(keys::KEY_SUBTYPE)) {
        Some(invalid) => vec![invalid],
        None => Vec::new(),
    }
}

fn haptic_settings_notices(entry: &DeviceEntry) -> Vec<InitNotice> {
    if !uses_haptic_settings(entry) {
        return Vec::new();
    }
    let mut notices = vec![notice(Level::Trace, messages::MSG_ANALYSING_HAPTIC)];
    notices.extend(effect_notices(entry));
    notices.push(notice(Level::Info, messages::MSG_READING_HAPTIC));
    notices.extend(modulation_notices(entry));
    if lookup_device_class(entry.get_str(keys::KEY_DEVICE)) == Some(names::DEVICE_SOUND) {
        notices.push(notice(Level::Info, messages::MSG_READING_SOUND));
    }
    notices
}

fn effect_notices(entry: &DeviceEntry) -> Vec<InitNotice> {
    let Some(name) = entry.get_str(keys::KEY_EFFECT) else {
        return Vec::new();
    };
    if names::lookup(names::EFFECTS, name).is_some() {
        return Vec::new();
    }
    vec![notice(Level::Warn, messages::invalid_effect_message(name))]
}

fn uses_haptic_settings(entry: &DeviceEntry) -> bool {
    match lookup_device_class(entry.get_str(keys::KEY_DEVICE)) {
        Some(names::DEVICE_SOUND) => true,
        Some(names::DEVICE_USB) => matches!(
            names::lookup(
                names::USB_TYPES,
                entry.get_str(keys::KEY_TYPE).unwrap_or("")
            ),
            Some(names::SUBTYPE_USB_HAPTIC | names::SUBTYPE_USB_WHEEL)
        ),
        Some(names::DEVICE_SERIAL) => {
            names::lookup(
                names::SERIAL_TYPES,
                entry.get_str(keys::KEY_TYPE).unwrap_or(""),
            ) == Some(names::SUBTYPE_SERIAL_HAPTIC)
        }
        _ => false,
    }
}

fn modulation_notices(entry: &DeviceEntry) -> Vec<InitNotice> {
    match names::parse_modulation(
        entry.get_str(keys::KEY_MODULATION),
        entry_frequency(entry),
        entry_frequency_max(entry),
    ) {
        names::ModulationParse::Missing => {
            vec![notice(Level::Debug, messages::MSG_MODULATION_MISSING)]
        }
        names::ModulationParse::Invalid(name) => {
            vec![notice(
                Level::Warn,
                messages::invalid_modulation_message(name),
            )]
        }
        names::ModulationParse::FrequencyNeedsMax => {
            vec![notice(Level::Warn, messages::MSG_MODULATION_FREQ_FALLBACK)]
        }
        names::ModulationParse::Found(value) => {
            vec![notice(
                Level::Info,
                messages::modulation_found_message(names::modulation_label(value)),
            )]
        }
    }
}

fn entry_frequency(entry: &DeviceEntry) -> i64 {
    entry
        .get_i64(keys::KEY_FREQUENCY)
        .unwrap_or(HAPTIC_FREQUENCY_DEFAULT)
}

fn entry_frequency_max(entry: &DeviceEntry) -> i64 {
    entry
        .get_i64(keys::KEY_FREQUENCY_MAX)
        .unwrap_or(HAPTIC_FREQUENCY_DEFAULT)
}

fn entry_amplitude_max(entry: &DeviceEntry) -> i64 {
    entry.get_i64(keys::KEY_AMPLITUDE_MAX).unwrap_or(0)
}

fn entry_modulation(entry: &DeviceEntry) -> Modulation {
    Modulation::from_id(names::modulation_value(
        entry.get_str(keys::KEY_MODULATION),
        entry_frequency(entry),
        entry_frequency_max(entry),
    ))
    .unwrap_or(Modulation::None)
}

fn lookup_device_class(name: Option<&str>) -> Option<i32> {
    names::lookup(names::DEVICE_CLASSES, name?)
}

fn invalid_subtype_notice(class: i32, subtype: Option<&str>) -> Option<InitNotice> {
    if class == names::DEVICE_SOUND {
        return None;
    }
    if subtype_name_ok(class, subtype) {
        return None;
    }
    let name = subtype?;
    Some(notice(
        Level::Warn,
        messages::invalid_device_subtype_message(name),
    ))
}

fn subtype_name_ok(class: i32, subtype: Option<&str>) -> bool {
    let Some(name) = subtype else {
        return false;
    };
    let Some(table) = subtype_table(class) else {
        return false;
    };
    names::lookup(table, name).is_some()
}

fn subtype_table(class: i32) -> Option<&'static [names::NameEntry]> {
    match class {
        names::DEVICE_USB => Some(names::USB_TYPES),
        names::DEVICE_SERIAL => Some(names::SERIAL_TYPES),
        _ => None,
    }
}

fn invalid_subsubtype_notice(class: i32, hardware: Option<&str>) -> Option<InitNotice> {
    if class != names::DEVICE_USB && class != names::DEVICE_SERIAL {
        return None;
    }
    let name = hardware?;
    if names::lookup(names::HARDWARE, name).is_some() {
        return None;
    }
    Some(notice(
        Level::Warn,
        messages::invalid_device_subsubtype_message(name),
    ))
}

fn slog_name(value: Option<&str>) -> &str {
    value.unwrap_or(messages::DEVICE_NAME_MISSING)
}

#[allow(clippy::too_many_arguments)]

fn consider_closed(entry: &DeviceEntry, slot: i32, disable_audio: bool) -> Considered {
    if let Some(skip) = device_skip(entry, disable_audio) {
        return skipped(Vec::new(), skip, slot);
    }
    unopened(vec![notice(
        Level::Warn,
        messages::could_not_initialize_message(class_label(entry_kind(entry))),
    )])
}

fn unopened(notices: Vec<InitNotice>) -> Considered {
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: None,
    }
}

fn skipped(setup_notices: Vec<InitNotice>, skip: DeviceSkip, slot: i32) -> Considered {
    Considered {
        setup_notices: setup_notices,
        notices: vec![notice(Level::Info, skip_message(skip, slot))],
        opened: None,
    }
}

fn setup_only(setup_notices: Vec<InitNotice>) -> Considered {
    Considered {
        setup_notices: setup_notices,
        notices: Vec::new(),
        opened: None,
    }
}

fn csl_haptic_notices(entry: &DeviceEntry, effect: i32) -> Vec<InitNotice> {
    let tyre = csl_tyre(entry, effect);
    let duration = csl_duration(entry, effect);
    let frequency = entry
        .get_i64(keys::KEY_FREQUENCY)
        .unwrap_or(HAPTIC_FREQUENCY_DEFAULT);
    let amplitude = entry
        .get_i64(keys::KEY_AMPLITUDE)
        .unwrap_or(HAPTIC_AMPLITUDE_UNITY);
    let motor = configured_motor_i64(entry);
    let mut notices = Vec::new();
    match csl_vibration_phrase(effect) {
        Some(phrase) => notices.push(notice(Level::Info, messages::haptic_effect_message(phrase))),
        None => notices.push(notice(
            Level::Warn,
            messages::unknown_haptic_message(effect),
        )),
    }
    notices.push(notice(
        Level::Info,
        messages::haptic_summary_message(effect, tyre),
    ));
    notices.push(notice(
        Level::Trace,
        messages::haptic_duration_message(duration),
    ));
    notices.push(notice(
        Level::Trace,
        messages::haptic_frequency_message(frequency),
    ));
    notices.push(notice(
        Level::Trace,
        messages::haptic_amplitude_message(amplitude),
    ));
    notices.push(notice(Level::Trace, messages::haptic_motor_message(motor)));
    notices.extend(modulation_binary_haptic_notices(entry));
    notices
}

fn modulation_binary_haptic_notices(entry: &DeviceEntry) -> Vec<InitNotice> {
    let modulation = entry_modulation(entry);
    if modulation == Modulation::None {
        return Vec::new();
    }
    let label = names::modulation_label(modulation as i32);
    vec![notice(
        Level::Warn,
        messages::modulation_binary_haptic_ignored_message(label),
    )]
}

fn csl_effect(entry: &DeviceEntry, effect: i32) -> Option<HapticEffect> {
    let kind = VibrationEffect::from_id(effect)?;
    Some(HapticEffect::new(&HapticSettings {
        effect: kind,
        tyre: TyreId::from_id(csl_tyre(entry, effect)),
        threshold: entry
            .get_f64(keys::KEY_THRESHOLD)
            .unwrap_or(HAPTIC_THRESHOLD_DEFAULT),
        frequency: u32_from_i64(
            entry
                .get_i64(keys::KEY_FREQUENCY)
                .unwrap_or(HAPTIC_FREQUENCY_DEFAULT),
        ),
        amplitude: u32_from_i64(
            entry
                .get_i64(keys::KEY_AMPLITUDE)
                .unwrap_or(HAPTIC_AMPLITUDE_UNITY),
        ),
        duration: csl_duration(entry, effect),
        motor_position: configured_motor(entry),
        frequency_max: u32_from_i64(entry_frequency_max(entry)),
        amplitude_max: u32_from_i64(entry_amplitude_max(entry)),
        modulation: entry_modulation(entry),
    }))
}

fn csl_tyre(entry: &DeviceEntry, effect: i32) -> i32 {
    if !csl_effect_uses_tyre(effect) {
        return names::TYRE_FRONT_LEFT;
    }
    let Some(name) = entry.get_str(keys::KEY_TYRE) else {
        return names::TYRE_FRONT_LEFT;
    };
    names::lookup(names::TYRES, name).unwrap_or(names::TYRE_ALL_FOUR)
}

fn csl_effect_uses_tyre(effect: i32) -> bool {
    matches!(
        effect,
        names::EFFECT_TYRE_SLIP
            | names::EFFECT_TYRE_LOCK
            | names::EFFECT_ABS
            | names::EFFECT_SUSPENSION
    )
}

fn u32_from_i64(value: i64) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

fn u32_from_play_hz(hz: f64) -> u32 {
    if hz <= 0.0 {
        return 0;
    }
    u32::try_from(hz.round_ties_even() as i64).unwrap_or(u32::MAX)
}

fn configured_motor_i64(entry: &DeviceEntry) -> i64 {
    entry
        .get_i64(keys::KEY_MOTORS)
        .unwrap_or(HAPTIC_MOTOR_DEFAULT)
}

fn configured_motor(entry: &DeviceEntry) -> u32 {
    u32_from_i64(configured_motor_i64(entry))
}

fn usb_wheel_entry(entry: &DeviceEntry) -> bool {
    if entry_kind(entry) != DeviceKind::Usb {
        return false;
    }
    let kind = entry.get_str(keys::KEY_TYPE).unwrap_or("");
    names::lookup(names::USB_TYPES, kind) == Some(names::SUBTYPE_USB_WHEEL)
}

fn usb_wheel_hardware(entry: &DeviceEntry, hardware: i32) -> bool {
    if !usb_wheel_entry(entry) {
        return false;
    }
    let name = entry.get_str(keys::KEY_SUBTYPE).unwrap_or("");
    names::lookup(names::HARDWARE, name) == Some(hardware)
}

fn consider_unknown_wheel(
    entry: &DeviceEntry,
    slot: i32,
    disable_audio: bool,
    supports_haptics: bool,
) -> Considered {
    if let Some(skip) = device_skip(entry, disable_audio) {
        return skipped(Vec::new(), skip, slot);
    }
    let mut notices = Vec::new();
    if !supports_haptics {
        notices.push(notice(Level::Info, messages::MSG_USB_NO_HAPTICS));
    }
    notices.extend([
        notice(Level::Info, messages::MSG_INIT_USB),
        notice(Level::Info, messages::MSG_INIT_WHEEL),
        notice(Level::Warn, messages::MSG_UNKNOWN_WHEEL),
    ]);
    unopened(notices)
}

fn attach_setup(mut considered: Considered, setup: Vec<InitNotice>) -> Considered {
    considered.setup_notices = setup;
    considered
}

fn usb_not_initialized(mut notices: Vec<InitNotice>, code: i32) -> Considered {
    notices.push(notice(Level::Warn, messages::usb_init_error_message(code)));
    notices.push(notice(
        Level::Warn,
        messages::could_not_initialize_message(CLASS_USB),
    ));
    unopened(notices)
}

fn wheel_missing(mut notices: Vec<InitNotice>, missing: &str) -> Considered {
    notices.push(notice(Level::Error, missing));
    usb_not_initialized(notices, messages::ERROR_UNKNOWN)
}

fn device_port(entry: &DeviceEntry) -> String {
    entry
        .get_str(keys::KEY_DEVID)
        .or_else(|| entry.get_str(keys::KEY_DEVPATH))
        .unwrap_or("")
        .to_string()
}

fn class_label(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Usb => CLASS_USB,
        DeviceKind::Sound => CLASS_SOUND,
        DeviceKind::Serial => CLASS_SERIAL,
        DeviceKind::Unknown => messages::DEVICE_NAME_MISSING,
    }
}

fn c_device_type(kind: DeviceKind) -> i32 {
    match kind {
        DeviceKind::Usb => names::DEVICE_USB,
        DeviceKind::Sound => names::DEVICE_SOUND,
        DeviceKind::Serial => names::DEVICE_SERIAL,
        DeviceKind::Unknown => names::DEVICE_UNKNOWN,
    }
}

fn skip_message(skip: DeviceSkip, index: i32) -> String {
    match skip {
        DeviceSkip::Disabled => messages::skipping_disabled_message(index),
        DeviceSkip::AudioDisabled => messages::MSG_SKIP_AUDIO.to_string(),
    }
}

fn build_device(entry: &DeviceEntry, id: i32, adapter: Box<dyn DeviceAdapter>) -> OpenedDevice {
    let kind = entry_kind(entry);
    let fps = crate::clamp_fps(requested_fps(entry));
    let mut device = SimDevice::new(id, fps, kind);
    device.set_initialized(true);
    device.set_config_file(entry.get_str(keys::KEY_CONFIG).map(str::to_string));
    OpenedDevice {
        adapter,
        device,
        effect: device_effect(entry),
    }
}

fn telemetry_i32(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn notice(level: Level, message: impl Into<String>) -> InitNotice {
    InitNotice {
        level,
        message: message.into(),
    }
}

pub fn device_effect(entry: &DeviceEntry) -> Option<i32> {
    let name = entry.get_str(keys::KEY_EFFECT)?;
    names::lookup(names::EFFECTS, name)
}

pub fn entry_kind(entry: &DeviceEntry) -> DeviceKind {
    let class = entry
        .get_str(keys::KEY_DEVICE)
        .or_else(|| entry.get_str(keys::KEY_TYPE))
        .unwrap_or("");
    device_kind(class)
}

pub fn device_kind(name: &str) -> DeviceKind {
    if name.eq_ignore_ascii_case(CLASS_USB) {
        return DeviceKind::Usb;
    }
    if name.eq_ignore_ascii_case(CLASS_SERIAL) {
        return DeviceKind::Serial;
    }
    if name.eq_ignore_ascii_case(CLASS_SOUND) {
        return DeviceKind::Sound;
    }
    DeviceKind::Unknown
}

fn haptic_play_traced(
    effect: &mut Option<HapticEffect>,
    frame: &Telemetry,
    clock: &VirtualClock,
) -> Option<HapticPlay> {
    Some(effect.as_mut()?.play_with_clock_traced(frame, clock))
}

fn config_source(entry: &DeviceEntry) -> ConfigSource {
    match entry.get_str(keys::KEY_CONFIG) {
        None => ConfigSource::Unset,
        Some(value) if value.eq_ignore_ascii_case(keys::CONFIG_VALUE_NONE) => {
            ConfigSource::NamedNone
        }
        Some(value) => ConfigSource::File(paths::expand_tilde(value)),
    }
}

enum ConfigSource {
    Unset,
    NamedNone,
    File(PathBuf),
}
