use super::revburner::GRANULARITY_FALLBACK;
use super::sound_device::sound_tick_message;
use super::usb_wheels::{C5_RELEASE_GEAR, C5_RELEASE_RPM, C5_RELEASE_VELOCITY, G29_RELEASE_RPM};
use super::*;
use crate::notices as messages;
use crate::sound;
use crate::telemetry::Telemetry;
use cargopit_config::config::{DeviceEntry, SimProfile};
use cargopit_config::keys::CLASS_SERIAL;

const PLAY_USES_PULSES: bool = false;
const HAPTIC_MOTOR_CHANNEL_ONE: i64 = 0;
const HAPTIC_LOG_MOTOR_ONE: i32 = 1;
const HAPTIC_MOTOR_FLAG: u8 = 1;
const HAPTIC_MOTOR_ONE: usize = 0;
const HAPTIC_EFFECT_ONE: usize = 1;
const WHEEL_FRONT_LEFT: usize = 0;
const FRAME_PULSES: u32 = 7;
const RPM_TABLE: u32 = 1000;
const ELEMENT_AT_1000: i32 = 1;
const GRANULARITY_ONE: i64 = 1;
const GRANULARITY_REJECTED_VALUE: i64 = 3;
const SHARED_DEVICE_COUNT: usize = 2;

fn entry(kind: &str, fps: i64, enabled: bool) -> DeviceEntry {
    let mut device = DeviceEntry::new();
    device.set_str(keys::KEY_TYPE, kind);
    device.set_int(keys::KEY_FPS, fps);
    device.set_bool(keys::KEY_ENABLED, enabled);
    device
}

fn sample_xml() -> String {
    paths::source_root()
        .join(keys::CONF_DIRNAME)
        .join(keys::REVBURNER_XML_NAME)
        .display()
        .to_string()
}

fn sample_points() -> Vec<tach::TachPoint> {
    let src = std::fs::read_to_string(sample_xml()).expect("sample xml");
    tach::parse_tach_xml(&src).expect("tach")
}

fn tach_entry(fps: i64, enabled: bool) -> DeviceEntry {
    let mut device = entry("usb", fps, enabled);
    device.set_str(keys::KEY_CONFIG, sample_xml());
    device.set_int(keys::KEY_GRANULARITY, GRANULARITY_ONE);
    device
}

#[test]
fn profile_load_skips_disabled_and_muted_sound() {
    let config = CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![
                tach_entry(60, true),
                entry("serial", 0, true),
                entry("sound", 60, true),
                entry("wheel", 144, false),
            ],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    };
    let loaded = open_profile_probed(&config, 0, true, PLAY_USES_PULSES, |_vendor, _product| true);
    assert_eq!(loaded.devices.len(), 1);
    assert_eq!(loaded.devices.device(0).unwrap().kind(), DeviceKind::Usb);
    assert_eq!(loaded.devices.device(0).unwrap().interval_ms(), 16);
    assert_eq!(loaded.devices.hid_handles(), 0);
    assert!(loaded
        .notices
        .iter()
        .any(|notice| notice.message == messages::initialized_devices_message(1)));
    assert!(loaded.notices.iter().any(|notice| {
        notice.message == messages::starting_device_message(names::DEVICE_USB, 0, 60)
    }));
    assert!(loaded
        .setup_notices
        .iter()
        .any(|notice| notice.message == messages::tach_granularity_message(GRANULARITY_ONE)));
    assert!(loaded
        .notices
        .iter()
        .any(|notice| notice.message == messages::could_not_initialize_message(CLASS_SERIAL)));
    let missing = open_profile_probed(&config, 0, true, PLAY_USES_PULSES, |_vendor, _product| {
        false
    });
    assert!(missing.devices.is_empty());
    assert!(missing
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_REVBURNER_MISSING));
    assert!(missing
        .notices
        .iter()
        .any(|notice| { notice.message == messages::initialized_devices_message(0) }));
    assert!(profile_index(1, 4).is_none());
    let disabled = entry("sound", 60, false);
    assert_eq!(device_skip(&disabled, true), Some(DeviceSkip::Disabled));
    let muted = entry("sound", 60, true);
    assert_eq!(device_skip(&muted, true), Some(DeviceSkip::AudioDisabled));
    assert_eq!(device_skip(&muted, false), None);
    tach_ticks_and_blanks_the_revburner();
}

#[test]
fn setup_notices_log_c_device_parse_traces() {
    let xml = sample_xml();
    let mut device = DeviceEntry::new();
    device.set_str(keys::KEY_DEVICE, keys::CLASS_USB);
    device.set_str(keys::KEY_TYPE, keys::TYPE_WHEEL);
    device.set_str(keys::KEY_CONFIG, &xml);
    let config = CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![device],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    };
    let loaded = open_profile_probed(&config, 0, false, PLAY_USES_PULSES, |_vendor, _product| {
        false
    });
    assert!(notice_has(
        &loaded.setup_notices,
        &messages::device_type_message(keys::CLASS_USB)
    ));
    assert!(notice_has(
        &loaded.setup_notices,
        &messages::device_subtype_message(keys::TYPE_WHEEL)
    ));
    assert!(notice_has(
        &loaded.setup_notices,
        &messages::device_config_file_message(&xml)
    ));
    let mut missing = DeviceEntry::new();
    missing.set_str(keys::KEY_DEVICE, keys::CLASS_SERIAL);
    let empty = CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![missing],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    };
    let loaded = open_profile_probed(&empty, 0, false, PLAY_USES_PULSES, |_vendor, _product| {
        false
    });
    assert!(notice_has(
        &loaded.setup_notices,
        &messages::device_type_message(keys::CLASS_SERIAL)
    ));
    assert!(notice_has(
        &loaded.setup_notices,
        &messages::device_subtype_message(messages::DEVICE_NAME_MISSING)
    ));
    let config_prefix = messages::device_config_file_message("");
    assert!(loaded
        .setup_notices
        .iter()
        .all(|notice| !notice.message.starts_with(&config_prefix)));
    assert!(notice_absent(
        &loaded.setup_notices,
        &messages::invalid_device_subtype_message(messages::DEVICE_NAME_MISSING)
    ));
    assert!(notice_absent(
        &loaded.setup_notices,
        messages::MSG_ANALYSING_HAPTIC
    ));
}

#[test]
fn setup_notices_log_c_haptic_settings_and_modulation() {
    const FREQ: i64 = 40;
    const FREQ_MAX: i64 = 80;
    const INVALID_MODULATION: &str = "bogus";
    let mut wheel = DeviceEntry::new();
    wheel.set_str(keys::KEY_DEVICE, keys::CLASS_USB);
    wheel.set_str(keys::KEY_TYPE, keys::TYPE_WHEEL);
    let loaded = load_parse_device(wheel);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Trace,
        messages::MSG_ANALYSING_HAPTIC
    ));
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Info,
        messages::MSG_READING_HAPTIC
    ));
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Debug,
        messages::MSG_MODULATION_MISSING
    ));
    assert!(notice_absent(
        &loaded.setup_notices,
        messages::MSG_READING_SOUND
    ));

    let mut frequency = DeviceEntry::new();
    frequency.set_str(keys::KEY_DEVICE, keys::CLASS_USB);
    frequency.set_str(keys::KEY_TYPE, keys::TYPE_WHEEL);
    frequency.set_str(keys::KEY_MODULATION, "Frequency");
    frequency.set_int(keys::KEY_FREQUENCY, FREQ);
    let loaded = load_parse_device(frequency);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Warn,
        messages::MSG_MODULATION_FREQ_FALLBACK
    ));

    let mut valid = DeviceEntry::new();
    valid.set_str(keys::KEY_DEVICE, keys::CLASS_USB);
    valid.set_str(keys::KEY_TYPE, keys::TYPE_WHEEL);
    valid.set_str(keys::KEY_MODULATION, "Frequency");
    valid.set_int(keys::KEY_FREQUENCY, FREQ);
    valid.set_int(keys::KEY_FREQUENCY_MAX, FREQ_MAX);
    let loaded = load_parse_device(valid);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Info,
        &messages::modulation_found_message(names::modulation_label(names::MODULATION_FREQUENCY))
    ));

    let mut amplify = DeviceEntry::new();
    amplify.set_str(keys::KEY_DEVICE, keys::CLASS_SERIAL);
    amplify.set_str(keys::KEY_TYPE, keys::TYPE_HAPTIC);
    amplify.set_str(keys::KEY_MODULATION, "Amplify");
    let loaded = load_parse_device(amplify);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Info,
        &messages::modulation_found_message(names::modulation_label(names::MODULATION_AMPLIFY))
    ));

    let mut invalid = DeviceEntry::new();
    invalid.set_str(keys::KEY_DEVICE, keys::CLASS_SOUND);
    invalid.set_str(keys::KEY_MODULATION, INVALID_MODULATION);
    let loaded = load_parse_device(invalid);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Warn,
        &messages::invalid_modulation_message(INVALID_MODULATION)
    ));
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Info,
        messages::MSG_READING_SOUND
    ));

    let mut moza = DeviceEntry::new();
    moza.set_str(keys::KEY_DEVICE, keys::CLASS_SERIAL);
    moza.set_str(keys::KEY_TYPE, keys::TYPE_WHEEL);
    let loaded = load_parse_device(moza);
    assert!(notice_absent(
        &loaded.setup_notices,
        messages::MSG_ANALYSING_HAPTIC
    ));
}

#[test]
fn setup_notices_log_c_invalid_effect() {
    const INVALID_EFFECT: &str = "bogus";
    const EFFECT_ALIAS_SLIP: &str = "Slip";
    let missing = load_parse_device(named_device(keys::CLASS_USB, keys::TYPE_WHEEL));
    assert!(notice_absent(
        &missing.setup_notices,
        &messages::invalid_effect_message(INVALID_EFFECT)
    ));

    let mut valid = named_device(keys::CLASS_USB, keys::TYPE_WHEEL);
    let name = names::name_for(names::EFFECTS, names::EFFECT_TYRE_SLIP).expect("tyre slip name");
    valid.set_str(keys::KEY_EFFECT, name);
    let loaded = load_parse_device(valid);
    assert!(notice_absent(
        &loaded.setup_notices,
        &messages::invalid_effect_message(name)
    ));

    let mut alias = named_device(keys::CLASS_USB, keys::TYPE_WHEEL);
    alias.set_str(keys::KEY_EFFECT, EFFECT_ALIAS_SLIP);
    let loaded = load_parse_device(alias);
    assert!(notice_absent(
        &loaded.setup_notices,
        &messages::invalid_effect_message(EFFECT_ALIAS_SLIP)
    ));

    let mut invalid = named_device(keys::CLASS_USB, keys::TYPE_WHEEL);
    invalid.set_str(keys::KEY_EFFECT, INVALID_EFFECT);
    let loaded = load_parse_device(invalid);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Warn,
        &messages::invalid_effect_message(INVALID_EFFECT)
    ));
    assert!(notice_before(
        &loaded.setup_notices,
        messages::MSG_ANALYSING_HAPTIC,
        &messages::invalid_effect_message(INVALID_EFFECT)
    ));
    assert!(notice_before(
        &loaded.setup_notices,
        &messages::invalid_effect_message(INVALID_EFFECT),
        messages::MSG_READING_HAPTIC
    ));

    let mut sound = named_device(keys::CLASS_SOUND, "");
    sound.set_str(keys::KEY_EFFECT, INVALID_EFFECT);
    let loaded = load_parse_device(sound);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Warn,
        &messages::invalid_effect_message(INVALID_EFFECT)
    ));
}

#[test]
fn setup_notices_log_c_fps_clamp() {
    const FPS_BELOW: i32 = 0;
    const FPS_NEGATIVE: i32 = -5;
    const UNKNOWN_DEVICE_SUBTYPE: &str = "NotASubtype";
    let missing = load_parse_device(named_device(keys::CLASS_USB, keys::TYPE_WHEEL));
    assert!(notice_absent(
        &missing.setup_notices,
        &messages::fps_below_message(FPS_BELOW)
    ));
    assert!(notice_absent(
        &missing.setup_notices,
        &messages::fps_above_message(keys::FPS_MAX + 1)
    ));

    let mut default_rate = named_device(keys::CLASS_USB, keys::TYPE_WHEEL);
    default_rate.set_int(keys::KEY_FPS, i64::from(keys::FPS_DEFAULT));
    let loaded = load_parse_device(default_rate);
    assert!(notice_absent(
        &loaded.setup_notices,
        &messages::fps_below_message(keys::FPS_DEFAULT)
    ));
    assert!(notice_absent(
        &loaded.setup_notices,
        &messages::fps_above_message(keys::FPS_DEFAULT)
    ));

    let mut min_rate = named_device(keys::CLASS_USB, keys::TYPE_WHEEL);
    min_rate.set_int(keys::KEY_FPS, i64::from(keys::FPS_MIN));
    let loaded = load_parse_device(min_rate);
    assert!(notice_absent(
        &loaded.setup_notices,
        &messages::fps_below_message(keys::FPS_MIN)
    ));

    let mut max_rate = named_device(keys::CLASS_USB, keys::TYPE_WHEEL);
    max_rate.set_int(keys::KEY_FPS, i64::from(keys::FPS_MAX));
    let loaded = load_parse_device(max_rate);
    assert!(notice_absent(
        &loaded.setup_notices,
        &messages::fps_above_message(keys::FPS_MAX)
    ));

    let mut below = named_device(keys::CLASS_USB, keys::TYPE_WHEEL);
    below.set_int(keys::KEY_FPS, i64::from(FPS_BELOW));
    let loaded = load_parse_device(below);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Warn,
        &messages::fps_below_message(FPS_BELOW)
    ));
    assert!(notice_before(
        &loaded.setup_notices,
        &messages::fps_below_message(FPS_BELOW),
        messages::MSG_ANALYSING_HAPTIC
    ));

    let mut negative = named_device(keys::CLASS_USB, keys::TYPE_WHEEL);
    negative.set_int(keys::KEY_FPS, i64::from(FPS_NEGATIVE));
    let loaded = load_parse_device(negative);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Warn,
        &messages::fps_below_message(FPS_NEGATIVE)
    ));

    let mut above = named_device(keys::CLASS_USB, keys::TYPE_WHEEL);
    above.set_int(keys::KEY_FPS, i64::from(keys::FPS_MAX) + 1);
    let loaded = load_parse_device(above);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Warn,
        &messages::fps_above_message(keys::FPS_MAX + 1)
    ));

    let mut sound = named_device(keys::CLASS_SOUND, "");
    sound.set_int(keys::KEY_FPS, i64::from(FPS_BELOW));
    let loaded = load_parse_device(sound);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Warn,
        &messages::fps_below_message(FPS_BELOW)
    ));

    let mut rejected = named_device(keys::CLASS_USB, UNKNOWN_DEVICE_SUBTYPE);
    rejected.set_int(keys::KEY_FPS, i64::from(FPS_BELOW));
    let loaded = load_parse_device(rejected);
    assert!(notice_absent(
        &loaded.setup_notices,
        &messages::fps_below_message(FPS_BELOW)
    ));
}

#[test]
fn setup_notices_log_c_serial_port_settings() {
    const CUSTOM_BAUD: i32 = 115_200;
    const CUSTOM_AMPFACTOR: f64 = 2.5;
    const CUSTOM_FANPOWER: f64 = 0.8;
    const INTEGER_AMPFACTOR: i64 = 2;
    const INTEGER_FANPOWER: i64 = 1;
    const FPS_BELOW: i32 = 0;
    let default_message = messages::serial_port_settings_message(
        i32::try_from(keys::BAUD_DEFAULT).expect("baud default fits i32"),
        keys::AMPFACTOR_DEFAULT,
        keys::FANPOWER_DEFAULT,
    );

    let usb = load_parse_device(named_device(keys::CLASS_USB, keys::TYPE_WHEEL));
    assert!(notice_absent(&usb.setup_notices, &default_message));

    let mut usb_with_baud = named_device(keys::CLASS_USB, keys::TYPE_WHEEL);
    usb_with_baud.set_int(keys::KEY_BAUD, i64::from(CUSTOM_BAUD));
    let loaded = load_parse_device(usb_with_baud);
    assert!(notice_absent(
        &loaded.setup_notices,
        &messages::serial_port_settings_message(
            CUSTOM_BAUD,
            keys::AMPFACTOR_DEFAULT,
            keys::FANPOWER_DEFAULT,
        )
    ));

    let sound = load_parse_device(named_device(keys::CLASS_SOUND, ""));
    assert!(notice_absent(&sound.setup_notices, &default_message));

    let mut missing_subtype = DeviceEntry::new();
    missing_subtype.set_str(keys::KEY_DEVICE, keys::CLASS_SERIAL);
    let loaded = load_parse_device(missing_subtype);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Trace,
        &default_message
    ));

    let serial = load_parse_device(named_device(keys::CLASS_SERIAL, keys::TYPE_HAPTIC));
    assert!(notice_has_level(
        &serial.setup_notices,
        Level::Trace,
        &default_message
    ));
    assert!(notice_before(
        &serial.setup_notices,
        &default_message,
        messages::MSG_ANALYSING_HAPTIC
    ));

    let mut custom = named_device(keys::CLASS_SERIAL, keys::TYPE_HAPTIC);
    custom.set_int(keys::KEY_BAUD, i64::from(CUSTOM_BAUD));
    custom.set_float(keys::KEY_AMPFACTOR, CUSTOM_AMPFACTOR);
    custom.set_float(keys::KEY_FANPOWER, CUSTOM_FANPOWER);
    let loaded = load_parse_device(custom);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Trace,
        &messages::serial_port_settings_message(CUSTOM_BAUD, CUSTOM_AMPFACTOR, CUSTOM_FANPOWER)
    ));

    let mut integer_fields = named_device(keys::CLASS_SERIAL, keys::TYPE_HAPTIC);
    integer_fields.set_int(keys::KEY_AMPFACTOR, INTEGER_AMPFACTOR);
    integer_fields.set_int(keys::KEY_FANPOWER, INTEGER_FANPOWER);
    let loaded = load_parse_device(integer_fields);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Trace,
        &default_message
    ));

    let mut float_baud = named_device(keys::CLASS_SERIAL, keys::TYPE_HAPTIC);
    float_baud.set_float(keys::KEY_BAUD, f64::from(CUSTOM_BAUD));
    let loaded = load_parse_device(float_baud);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Trace,
        &default_message
    ));

    let mut below = named_device(keys::CLASS_SERIAL, keys::TYPE_HAPTIC);
    below.set_int(keys::KEY_FPS, i64::from(FPS_BELOW));
    let loaded = load_parse_device(below);
    assert!(notice_before(
        &loaded.setup_notices,
        &messages::fps_below_message(FPS_BELOW),
        &default_message
    ));
    assert!(notice_before(
        &loaded.setup_notices,
        &default_message,
        messages::MSG_ANALYSING_HAPTIC
    ));
}

#[test]
fn opened_device_fps_matches_c_default_and_clamp() {
    let missing = open_tach_fps(None);
    assert_eq!(
        missing.devices.device(0).unwrap().fps(),
        keys::FPS_DEFAULT as u32
    );
    assert!(notice_absent(
        &missing.setup_notices,
        &messages::fps_below_message(0)
    ));

    let below = open_tach_fps(Some(0));
    assert_eq!(below.devices.device(0).unwrap().fps(), keys::FPS_MIN as u32);
    assert!(notice_has_level(
        &below.setup_notices,
        Level::Warn,
        &messages::fps_below_message(0)
    ));

    let above = open_tach_fps(Some(i64::from(keys::FPS_MAX) + 1));
    assert_eq!(above.devices.device(0).unwrap().fps(), keys::FPS_MAX as u32);
    assert!(notice_has_level(
        &above.setup_notices,
        Level::Warn,
        &messages::fps_above_message(keys::FPS_MAX + 1)
    ));
}

#[test]
fn csl_effect_keeps_parsed_frequency_modulation() {
    const FREQ: i64 = 40;
    const FREQ_MAX: i64 = 80;
    let mut entry = DeviceEntry::new();
    entry.set_str(keys::KEY_EFFECT, "TyreSlip");
    entry.set_str(keys::KEY_MODULATION, "Frequency");
    entry.set_int(keys::KEY_FREQUENCY, FREQ);
    entry.set_int(keys::KEY_FREQUENCY_MAX, FREQ_MAX);
    let effect = csl_effect(&entry, names::EFFECT_TYRE_SLIP).expect("effect");
    assert_eq!(effect.modulation(), Modulation::Frequency);
    assert_eq!(effect.frequency(), u32::try_from(FREQ).unwrap_or(0));
    assert_eq!(effect.frequency_max(), u32::try_from(FREQ_MAX).unwrap_or(0));
    entry.set_int(keys::KEY_FREQUENCY_MAX, 0);
    let fallback = csl_effect(&entry, names::EFFECT_TYRE_SLIP).expect("effect");
    assert_eq!(fallback.modulation(), Modulation::None);
}

#[test]
fn csl_haptic_notices_warn_when_modulation_is_configured() {
    let mut entry = DeviceEntry::new();
    entry.set_str(keys::KEY_EFFECT, "TyreSlip");
    entry.set_str(keys::KEY_MODULATION, "Amplify");
    let notices = csl_haptic_notices(&entry, names::EFFECT_TYRE_SLIP);
    assert!(notice_has_level(
        &notices,
        Level::Warn,
        &messages::modulation_binary_haptic_ignored_message(names::modulation_label(
            names::MODULATION_AMPLIFY
        ),),
    ));
}

#[test]
fn setup_notices_log_c_invalid_device_classes() {
    const UNKNOWN_DEVICE_CLASS: &str = "NotAClass";
    const UNKNOWN_DEVICE_SUBTYPE: &str = "NotASubtype";
    const UNKNOWN_DEVICE_HARDWARE: &str = "NotAHardware";
    let loaded = load_parse_device(DeviceEntry::new());
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Info,
        &messages::invalid_device_type_message(messages::DEVICE_NAME_MISSING)
    ));
    let mut unknown_class = DeviceEntry::new();
    unknown_class.set_str(keys::KEY_DEVICE, UNKNOWN_DEVICE_CLASS);
    unknown_class.set_str(keys::KEY_TYPE, keys::TYPE_WHEEL);
    let loaded = load_parse_device(unknown_class);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Info,
        &messages::invalid_device_type_message(UNKNOWN_DEVICE_CLASS)
    ));
    assert!(notice_absent(
        &loaded.setup_notices,
        &messages::invalid_device_subtype_message(keys::TYPE_WHEEL)
    ));
    let mut unknown_subtype = DeviceEntry::new();
    unknown_subtype.set_str(keys::KEY_DEVICE, keys::CLASS_USB);
    unknown_subtype.set_str(keys::KEY_TYPE, UNKNOWN_DEVICE_SUBTYPE);
    let loaded = load_parse_device(unknown_subtype);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Warn,
        &messages::invalid_device_subtype_message(UNKNOWN_DEVICE_SUBTYPE)
    ));
    let mut unknown_hardware = DeviceEntry::new();
    unknown_hardware.set_str(keys::KEY_DEVICE, keys::CLASS_USB);
    unknown_hardware.set_str(keys::KEY_TYPE, keys::TYPE_WHEEL);
    unknown_hardware.set_str(keys::KEY_SUBTYPE, UNKNOWN_DEVICE_HARDWARE);
    let loaded = load_parse_device(unknown_hardware);
    assert!(notice_has_level(
        &loaded.setup_notices,
        Level::Warn,
        &messages::invalid_device_subsubtype_message(UNKNOWN_DEVICE_HARDWARE)
    ));
    let mut sound = DeviceEntry::new();
    sound.set_str(keys::KEY_DEVICE, keys::CLASS_SOUND);
    sound.set_str(keys::KEY_TYPE, UNKNOWN_DEVICE_SUBTYPE);
    let loaded = load_parse_device(sound);
    assert!(notice_absent(
        &loaded.setup_notices,
        &messages::invalid_device_subtype_message(UNKNOWN_DEVICE_SUBTYPE)
    ));
    assert!(notice_absent(
        &loaded.setup_notices,
        &messages::invalid_device_type_message(keys::CLASS_SOUND)
    ));
}

#[test]
fn setup_notices_log_c_unknown_wheel_device() {
    const UNKNOWN_DEVICE_HARDWARE: &str = "NotAHardware";
    const FIRST_DEVICE_INDEX: i32 = 0;
    let missing = load_parse_device(named_device(keys::CLASS_USB, keys::TYPE_WHEEL));
    assert!(notice_has_level(
        &missing.notices,
        Level::Info,
        messages::MSG_INIT_USB
    ));
    assert!(notice_has_level(
        &missing.notices,
        Level::Info,
        messages::MSG_INIT_WHEEL
    ));
    assert!(notice_has_level(
        &missing.notices,
        Level::Warn,
        messages::MSG_UNKNOWN_WHEEL
    ));
    assert!(notice_before(
        &missing.notices,
        messages::MSG_INIT_USB,
        messages::MSG_INIT_WHEEL
    ));
    assert!(notice_before(
        &missing.notices,
        messages::MSG_INIT_WHEEL,
        messages::MSG_UNKNOWN_WHEEL
    ));
    assert!(notice_absent(
        &missing.notices,
        &messages::could_not_initialize_message(CLASS_USB)
    ));
    assert!(notice_absent(
        &missing.notices,
        messages::MSG_USB_NO_HAPTICS
    ));

    let mut unknown_hardware = named_device(keys::CLASS_USB, keys::TYPE_WHEEL);
    unknown_hardware.set_str(keys::KEY_SUBTYPE, UNKNOWN_DEVICE_HARDWARE);
    let loaded = load_parse_device(unknown_hardware);
    assert!(notice_has_level(
        &loaded.notices,
        Level::Warn,
        messages::MSG_UNKNOWN_WHEEL
    ));

    let moza = names::name_for(names::HARDWARE, names::HARDWARE_MOZA_R5).expect("moza");
    let mut usb_moza = named_device(keys::CLASS_USB, keys::TYPE_WHEEL);
    usb_moza.set_str(keys::KEY_SUBTYPE, moza);
    let loaded = load_parse_device(usb_moza);
    assert!(notice_has_level(
        &loaded.notices,
        Level::Warn,
        messages::MSG_UNKNOWN_WHEEL
    ));

    let g29 = names::name_for(names::HARDWARE, names::HARDWARE_LOGITECH_G29).expect("g29");
    let mut known = named_device(keys::CLASS_USB, keys::TYPE_WHEEL);
    known.set_str(keys::KEY_SUBTYPE, g29);
    let loaded = load_parse_device(known);
    assert!(notice_absent(&loaded.notices, messages::MSG_UNKNOWN_WHEEL));

    let tach = load_parse_device(named_device(keys::CLASS_USB, keys::TYPE_TACHOMETER));
    assert!(notice_absent(&tach.notices, messages::MSG_UNKNOWN_WHEEL));

    let haptic = load_parse_device(named_device(keys::CLASS_USB, keys::TYPE_HAPTIC));
    assert!(notice_absent(&haptic.notices, messages::MSG_UNKNOWN_WHEEL));

    let serial = load_parse_device(named_device(keys::CLASS_SERIAL, keys::TYPE_WHEEL));
    assert!(notice_absent(&serial.notices, messages::MSG_UNKNOWN_WHEEL));

    let mut disabled = named_device(keys::CLASS_USB, keys::TYPE_WHEEL);
    disabled.set_bool(keys::KEY_ENABLED, false);
    let loaded = load_parse_device(disabled);
    assert!(notice_absent(&loaded.notices, messages::MSG_UNKNOWN_WHEEL));
    assert!(notice_has(
        &loaded.notices,
        &messages::skipping_disabled_message(FIRST_DEVICE_INDEX)
    ));

    let config = CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![named_device(keys::CLASS_USB, keys::TYPE_WHEEL)],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    };
    let unsupported = open_probed_hid(&config, false, |_vendor, _product| false);
    assert!(notice_before(
        &unsupported.notices,
        messages::MSG_USB_NO_HAPTICS,
        messages::MSG_INIT_USB
    ));
    assert!(notice_has_level(
        &unsupported.notices,
        Level::Warn,
        messages::MSG_UNKNOWN_WHEEL
    ));
}

fn load_parse_device(device: DeviceEntry) -> ProfileLoad {
    let config = CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![device],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    };
    open_profile_probed(&config, 0, false, PLAY_USES_PULSES, |_vendor, _product| {
        false
    })
}

fn named_device(class: &str, subtype: &str) -> DeviceEntry {
    let mut device = DeviceEntry::new();
    device.set_str(keys::KEY_DEVICE, class);
    device.set_str(keys::KEY_TYPE, subtype);
    device
}

fn open_tach_fps(fps: Option<i64>) -> ProfileLoad {
    let mut device = named_device(keys::CLASS_USB, keys::TYPE_TACHOMETER);
    device.set_str(keys::KEY_CONFIG, sample_xml());
    device.set_int(keys::KEY_GRANULARITY, GRANULARITY_ONE);
    device.set_bool(keys::KEY_ENABLED, true);
    if let Some(fps) = fps {
        device.set_int(keys::KEY_FPS, fps);
    }
    let config = CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![device],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    };
    open_profile_probed(&config, 0, false, PLAY_USES_PULSES, |_vendor, _product| {
        true
    })
}

fn tach_ticks_and_blanks_the_revburner() {
    let config = CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![tach_entry(60, true)],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    };
    let mut loaded =
        open_profile_probed(&config, 0, false, PLAY_USES_PULSES, |_vendor, _product| {
            true
        })
        .devices;
    let points = sample_points();
    let mut frame = Telemetry::new();
    let notices = loaded.tick(0, &frame, PROBE_OPEN_NS);
    assert!(notices
        .iter()
        .any(|notice| notice.message == messages::MSG_TACH_GETTING_PULSES));
    assert_eq!(
        loaded.captured_reports(0).map(|reports| reports[0].clone()),
        Some(usb::revburner_report(points[0].pulses).to_vec())
    );
    frame.set_rpms(RPM_TABLE);
    let indexed = loaded.tick(0, &frame, PROBE_OPEN_NS);
    assert!(indexed
        .iter()
        .any(|notice| notice.message == messages::tach_element_message(ELEMENT_AT_1000)));
    let reports = loaded.captured_reports(0).expect("reports");
    assert_eq!(
        reports[1],
        usb::revburner_report(points[ELEMENT_AT_1000 as usize].pulses).to_vec()
    );
    let released = loaded.release(PROBE_OPEN_NS);
    assert!(notice_has_level(
        &released,
        Level::Trace,
        messages::MSG_USB_DEVICE_FREE
    ));
    assert!(notice_absent(&released, messages::MSG_WHEEL_DEVICE_FREE));
    let reports = loaded.captured_reports(0).expect("reports");
    assert_eq!(
        reports.last().map(Vec::as_slice),
        Some(usb::revburner_report(0).as_slice())
    );
}

#[test]
fn frame_pulses_skip_the_table_when_requested() {
    let config = CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![tach_entry(60, true)],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    };
    let mut loaded = open_profile_probed(&config, 0, false, true, |_vendor, _product| true).devices;
    let mut frame = Telemetry::new();
    frame.set_rpms(RPM_TABLE);
    frame.set_pulses(FRAME_PULSES);
    let notices = loaded.tick(0, &frame, PROBE_OPEN_NS);
    assert!(notices
        .iter()
        .all(|notice| notice.message != messages::MSG_TACH_GETTING_PULSES));
    assert_eq!(
        loaded.captured_reports(0).map(|reports| reports[0].clone()),
        Some(usb::revburner_report(FRAME_PULSES).to_vec())
    );
}

#[test]
fn tachometer_without_xml_does_not_open() {
    let config = CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![entry("usb", 60, true)],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    };
    let missing = open_profile_probed(&config, 0, false, PLAY_USES_PULSES, |_vendor, _product| {
        panic!("hid open")
    });
    assert!(missing.devices.is_empty());
    assert!(missing
        .setup_notices
        .iter()
        .any(|notice| notice.message == messages::MSG_TACH_CONFIG_NONE));
    assert!(missing
        .setup_notices
        .iter()
        .any(|notice| notice.message == messages::MSG_TACH_CONFIG_REQUIRED));
    let mut named = entry("usb", 60, true);
    named.set_str(keys::KEY_CONFIG, keys::CONFIG_VALUE_NONE);
    let named_config = CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![named],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    };
    let named_none = open_profile_probed(
        &named_config,
        0,
        false,
        PLAY_USES_PULSES,
        |_vendor, _product| panic!("hid open"),
    );
    assert!(named_none
        .setup_notices
        .iter()
        .any(|notice| notice.message == messages::MSG_TACH_CONFIG_REQUIRED));
    assert!(named_none
        .setup_notices
        .iter()
        .all(|notice| notice.message != messages::MSG_TACH_CONFIG_NONE));
    let mut rejected = tach_entry(60, true);
    rejected.set_int(keys::KEY_GRANULARITY, GRANULARITY_REJECTED_VALUE);
    let rejected_config = CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![rejected],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    };
    let loaded = open_profile_probed(
        &rejected_config,
        0,
        false,
        PLAY_USES_PULSES,
        |_vendor, _product| true,
    );
    assert_eq!(loaded.devices.len(), 1);
    assert!(loaded
        .setup_notices
        .iter()
        .any(|notice| notice.message == messages::MSG_TACH_GRANULARITY_INVALID));
    assert!(loaded
        .setup_notices
        .iter()
        .any(|notice| notice.message == messages::tach_granularity_message(GRANULARITY_FALLBACK)));
}

#[test]
fn slip_alias_marks_the_profile_for_tyre_diameter() {
    let mut slip = tach_entry(60, true);
    slip.set_str(keys::KEY_EFFECT, "Slip");
    let mut engine = entry("serial", 60, true);
    engine.set_str(keys::KEY_EFFECT, "Engine");
    let config = CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![slip, engine],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    };
    let loaded = open_profile_probed(&config, 0, false, PLAY_USES_PULSES, |_vendor, _product| {
        true
    })
    .devices;
    assert_eq!(loaded.effect(0), Some(names::EFFECT_TYRE_SLIP));
    assert!(loaded.needs_tyre_diameter());
}

#[test]
fn shiftlights_missing_port_is_not_scheduled() {
    const PORT: &str = "/dev/ttySHIFT-TEST";
    let config = shiftlights_config(PORT, keys::BAUD_DEFAULT, keys::NUMLIGHTS_DEFAULT);
    let mut seen = String::new();
    let missing = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| {
            seen = path.to_string();
            false
        },
    );
    assert_eq!(seen, PORT);
    assert!(missing.devices.is_empty());
    assert!(notice_has(&missing.notices, messages::MSG_SHIFTLIGHTS_INIT));
    assert!(notice_has(
        &missing.notices,
        messages::MSG_SERIAL_OPEN_ERROR
    ));
    assert!(notice_has(
        &missing.notices,
        &messages::serial_init_error_message(messages::SERIAL_OPEN_ERROR)
    ));
    assert!(notice_has(
        &missing.notices,
        &messages::could_not_initialize_message(CLASS_SERIAL)
    ));
    assert!(notice_absent(
        &missing.notices,
        messages::MSG_SERIAL_PORT_OPENED
    ));
}

#[test]
fn shiftlights_writes_the_lit_count_on_every_tick() {
    const PORT: &str = "/dev/ttySHIFT-TEST";
    const SAMPLE_RPM: u32 = 4_000;
    const SAMPLE_MAX_RPM: u32 = 8_000;
    const SAMPLE_LIT: u8 = 3;
    const REPEATED_TICKS: usize = 2;
    let config = shiftlights_config(PORT, keys::BAUD_DEFAULT, keys::NUMLIGHTS_DEFAULT);
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| path == PORT,
    );
    assert_eq!(loaded.devices.len(), 1);
    let baud = serial_baud(keys::BAUD_DEFAULT);
    assert!(notice_before(
        &loaded.notices,
        &messages::serial_subtype_message(names::SUBTYPE_SHIFT_LIGHTS),
        messages::MSG_SHIFTLIGHTS_INIT
    ));
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_SHIFTLIGHTS_INIT,
        messages::MSG_SERIAL_START
    ));
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_SERIAL_START,
        messages::MSG_SERIAL_PORT_OPENED
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::serial_init_port_message(PORT, keys::BAUD_DEFAULT)
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::serial_baud_message(baud)
    ));
    let expected = serial::shiftlights_byte(
        SAMPLE_RPM,
        SAMPLE_MAX_RPM,
        config_i32(keys::NUMLIGHTS_DEFAULT),
    );
    assert_eq!(expected, SAMPLE_LIT);
    let mut devices = loaded.devices;
    let frame = shift_frame(SAMPLE_RPM, SAMPLE_MAX_RPM);
    let tick = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert!(notice_has(
        &tick,
        &messages::shiftlights_lit_message(i32::from(expected))
    ));
    assert!(notice_has(
        &tick,
        &messages::arduino_copy_message(serial::SHIFT_PACKET_LEN)
    ));
    const FIRST_SERIAL_SLOT: i32 = 0;
    let serial_id = messages::serial_device_id_message(FIRST_SERIAL_SLOT);
    let serial_state =
        messages::serial_port_state_message(PORT, SERIAL_PORT_OPEN, SERIAL_OPENFAIL_FALSE);
    let serial_io = messages::serial_io_result_message(serial::SHIFT_PACKET_LEN);
    assert!(notice_has_level(&tick, Level::Trace, &serial_id));
    assert!(notice_has_level(&tick, Level::Trace, &serial_state));
    assert!(notice_has_level(&tick, Level::Trace, &serial_io));
    assert!(notice_before(
        &tick,
        &messages::arduino_copy_message(serial::SHIFT_PACKET_LEN),
        &serial_id
    ));
    assert!(notice_before(&tick, &serial_id, &serial_state));
    assert!(notice_before(&tick, &serial_state, &serial_io));
    let _ = devices.tick(0, &frame, PROBE_OPEN_NS);
    let repeated = {
        let frames = devices.captured_serial(0).expect("captured");
        frames.len() == REPEATED_TICKS && frames.iter().all(|frame| frame.as_slice() == [expected])
    };
    assert!(repeated);
    let released = devices.release(PROBE_OPEN_NS);
    assert!(notice_has(&released, &messages::serial_free_message(PORT)));
    assert!(notice_absent(&released, messages::MSG_USB_DEVICE_FREE));
    assert!(notice_absent(&released, messages::MSG_WHEEL_DEVICE_FREE));
    assert!(notice_absent(
        &released,
        &messages::shiftlights_lit_message(i32::from(expected))
    ));
    assert!(devices.captured_serial(0).is_none());
}

fn shift_frame(rpm: u32, maxrpm: u32) -> Telemetry {
    let mut frame = Telemetry::new();
    frame.set_rpms(rpm);
    frame.set_maxrpm(maxrpm);
    frame
}

#[test]
fn simwind_missing_port_is_not_scheduled() {
    const PORT: &str = "/dev/ttyWIND-TEST";
    let config = simwind_config(PORT, keys::BAUD_DEFAULT);
    let mut seen = String::new();
    let missing = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| {
            seen = path.to_string();
            false
        },
    );
    assert_eq!(seen, PORT);
    assert!(missing.devices.is_empty());
    assert!(notice_has(
        &missing.notices,
        &messages::simwind_init_message(keys::FANPOWER_DEFAULT)
    ));
    assert!(notice_has(
        &missing.notices,
        messages::MSG_SERIAL_OPEN_ERROR
    ));
    assert!(notice_absent(
        &missing.notices,
        messages::MSG_SERIAL_PORT_OPENED
    ));
}

#[test]
fn simwind_writes_speed_and_fan_on_every_tick() {
    const PORT: &str = "/dev/ttyWIND-TEST";
    const SAMPLE_KPH: u32 = 80;
    const REPEATED_TICKS: usize = 2;
    let config = simwind_config(PORT, keys::BAUD_DEFAULT);
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| path == PORT,
    );
    assert_eq!(loaded.devices.len(), 1);
    assert!(notice_before(
        &loaded.notices,
        &messages::simwind_init_message(keys::FANPOWER_DEFAULT),
        messages::MSG_SERIAL_START
    ));
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_SERIAL_START,
        messages::MSG_SERIAL_PORT_OPENED
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::serial_baud_message(serial_baud(keys::BAUD_DEFAULT))
    ));
    let expected = serial::simwind_report(SAMPLE_KPH, keys::FANPOWER_DEFAULT);
    let mut devices = loaded.devices;
    let mut frame = Telemetry::new();
    frame.set_velocity(SAMPLE_KPH);
    let tick = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert!(notice_has(
        &tick,
        &messages::simwind_speed_message(i32::from(expected[serial::SIMWIND_BYTE_SPEED]))
    ));
    assert!(notice_has(
        &tick,
        &messages::simwind_fan_message(
            i32::from(expected[serial::SIMWIND_BYTE_FAN]),
            keys::FANPOWER_DEFAULT
        )
    ));
    assert!(notice_has(
        &tick,
        &messages::arduino_copy_message(serial::SIMWIND_PACKET_LEN)
    ));
    let _ = devices.tick(0, &frame, PROBE_OPEN_NS);
    let repeated = {
        let frames = devices.captured_serial(0).expect("captured");
        frames.len() == REPEATED_TICKS && frames.iter().all(|frame| frame.as_slice() == expected)
    };
    assert!(repeated);
    let released = devices.release(PROBE_OPEN_NS);
    assert!(notice_has(&released, &messages::serial_free_message(PORT)));
    assert!(notice_absent(
        &released,
        &messages::simwind_speed_message(i32::from(expected[serial::SIMWIND_BYTE_SPEED]))
    ));
    assert!(devices.captured_serial(0).is_none());
}

#[test]
fn shared_serial_port_keeps_the_first_baud() {
    const PORT: &str = "/dev/ttySHARED-TEST";
    const SAMPLE_RPM: u32 = 4_000;
    const SAMPLE_MAX_RPM: u32 = 8_000;
    const SAMPLE_KPH: u32 = 80;
    let first_baud = keys::BAUD_DEFAULT;
    let second_baud = i64::from(serial::moza_r9_open_baud(keys::BAUD_DEFAULT));
    let other = PORT.to_ascii_uppercase();
    let config = append_device(
        shiftlights_config(PORT, first_baud, keys::NUMLIGHTS_DEFAULT),
        simwind_config(&other, second_baud),
    );
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| path.eq_ignore_ascii_case(PORT),
    );
    let opened = serial_baud(first_baud);
    assert_eq!(loaded.devices.len(), SHARED_DEVICE_COUNT);
    assert_eq!(
        notice_count(&loaded.notices, messages::MSG_SERIAL_NO_EXISTING),
        1
    );
    assert_eq!(
        notice_count(&loaded.notices, &messages::serial_found_message(&other)),
        1
    );
    assert_eq!(
        notice_count(&loaded.notices, &messages::serial_baud_message(opened)),
        1
    );
    assert!(notice_absent(
        &loaded.notices,
        &messages::serial_baud_message(serial_baud(second_baud))
    ));
    assert_eq!(loaded.devices.opened_serial_baud(0), Some(opened));
    assert_eq!(loaded.devices.opened_serial_baud(1), Some(opened));
    let mut devices = loaded.devices;
    let shift = shift_frame(SAMPLE_RPM, SAMPLE_MAX_RPM);
    let mut wind = Telemetry::new();
    wind.set_velocity(SAMPLE_KPH);
    let _ = devices.tick(0, &shift, PROBE_OPEN_NS);
    let _ = devices.tick(1, &wind, PROBE_OPEN_NS);
    let lit = serial::shiftlights_byte(
        SAMPLE_RPM,
        SAMPLE_MAX_RPM,
        config_i32(keys::NUMLIGHTS_DEFAULT),
    );
    let report = serial::simwind_report(SAMPLE_KPH, keys::FANPOWER_DEFAULT);
    let frames = devices.captured_serial(0).expect("captured");
    assert_eq!(frames, vec![vec![lit], report.to_vec()]);
    assert_eq!(devices.captured_serial(1).expect("captured"), frames);
    let released = devices.release(PROBE_OPEN_NS);
    assert_eq!(
        notice_count(&released, &messages::serial_free_message(PORT)),
        1
    );
    assert!(notice_absent(
        &released,
        &messages::serial_free_message(&other)
    ));
}

#[test]
fn shared_serial_shutdown_blanks_both_outputs_before_closing() {
    const PORT: &str = "/dev/ttySHARED-SHUTDOWN";
    let config = append_device(simled_config(PORT, None), serial_haptic_config(PORT, None));
    let mut devices = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_, _| false,
        |path| path == PORT,
    )
    .devices;
    assert_eq!(devices.len(), SHARED_DEVICE_COUNT);

    let released = devices.release(PROBE_OPEN_NS);
    let stopped = messages::serial_io_result_message(serial::HAPTIC_PACKET_LEN);
    let blank = serial::simled_blank(config_i32(keys::NUMLEDS_DEFAULT)).expect("blank packet");
    let blanked = messages::serial_io_result_message(i32::try_from(blank.len()).unwrap());
    let closed = messages::serial_free_message(PORT);
    assert!(notice_sequence(
        &released,
        &[stopped, blanked, closed.clone()]
    ));
    assert_eq!(notice_count(&released, &closed), 1);
    assert!(devices.captured_serial(0).is_none());
    assert!(devices.captured_serial(1).is_none());
}

#[test]
fn separate_serial_ports_keep_their_own_opens() {
    const FIRST: &str = "/dev/ttySHARED-A";
    const SECOND: &str = "/dev/ttySHARED-B";
    const SAMPLE_RPM: u32 = 4_000;
    const SAMPLE_MAX_RPM: u32 = 8_000;
    let second_baud = i64::from(serial::moza_r9_open_baud(keys::BAUD_DEFAULT));
    let config = append_device(
        shiftlights_config(FIRST, keys::BAUD_DEFAULT, keys::NUMLIGHTS_DEFAULT),
        shiftlights_config(SECOND, second_baud, keys::NUMLIGHTS_DEFAULT),
    );
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |_path| true,
    );
    assert_eq!(loaded.devices.len(), SHARED_DEVICE_COUNT);
    assert_eq!(
        notice_count(&loaded.notices, messages::MSG_SERIAL_NO_EXISTING),
        SHARED_DEVICE_COUNT
    );
    assert!(notice_has(
        &loaded.notices,
        &messages::serial_baud_message(serial_baud(keys::BAUD_DEFAULT))
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::serial_baud_message(serial_baud(second_baud))
    ));
    assert_eq!(
        notice_count(&loaded.notices, &messages::serial_found_message(FIRST)),
        0
    );
    assert_eq!(
        notice_count(&loaded.notices, &messages::serial_found_message(SECOND)),
        0
    );
    let mut devices = loaded.devices;
    let frame = shift_frame(SAMPLE_RPM, SAMPLE_MAX_RPM);
    let _ = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert_eq!(devices.captured_serial(0).expect("captured").len(), 1);
    assert_eq!(devices.captured_serial(1).expect("captured").len(), 0);
    let released = devices.release(PROBE_OPEN_NS);
    assert!(notice_has(&released, &messages::serial_free_message(FIRST)));
    assert!(notice_has(
        &released,
        &messages::serial_free_message(SECOND)
    ));
}

#[test]
fn serial_table_rejects_the_device_past_capacity() {
    const SLOT_PORT_PREFIX: &str = "/dev/ttySLOT-";
    let mut devices = Vec::new();
    for index in 0..=SERIAL_DEVICE_CAPACITY {
        let path = format!("{SLOT_PORT_PREFIX}{index}");
        let config = shiftlights_config(&path, keys::BAUD_DEFAULT, keys::NUMLIGHTS_DEFAULT);
        devices.push(config.profiles[0].devices[0].clone());
    }
    let config = CargopitConfig {
        profiles: vec![SimProfile {
            devices,
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    };
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |_path| true,
    );
    assert_eq!(loaded.devices.len(), SERIAL_DEVICE_CAPACITY);
    assert_eq!(
        notice_count(&loaded.notices, messages::MSG_SERIAL_NO_SLOTS),
        1
    );
    assert_eq!(
        notice_count(&loaded.notices, messages::MSG_SERIAL_OPEN_ERROR),
        0
    );
    assert_eq!(
        notice_count(&loaded.notices, messages::MSG_SERIAL_OPENING),
        SERIAL_DEVICE_CAPACITY
    );
    assert!(notice_has(
        &loaded.notices,
        &messages::serial_init_error_message(messages::SERIAL_OPEN_ERROR)
    ));
}

#[test]
fn rejected_serial_open_frees_the_slot_for_the_next_device() {
    const PORT: &str = "/dev/ttySHARED-TEST";
    const INVALID_LED_REPLY: &[u8] = b"nope";
    let _script = custom_script(CUSTOM_INVALID_SCRIPT_NAME, CUSTOM_SIMLED_LUA);
    let lights = shiftlights_config(PORT, keys::BAUD_DEFAULT, keys::NUMLIGHTS_DEFAULT);
    let config = append_device(
        custom_simled_config(PORT, CUSTOM_INVALID_SCRIPT_NAME),
        lights,
    );
    let loaded = open_simled(&config, |_path| true, Some(INVALID_LED_REPLY));
    let baud = messages::serial_baud_message(serial_baud(keys::BAUD_DEFAULT));
    assert_eq!(loaded.devices.len(), 1);
    assert_eq!(notice_count(&loaded.notices, &baud), SHARED_DEVICE_COUNT);
    assert_eq!(
        notice_count(&loaded.notices, &messages::serial_found_message(PORT)),
        0
    );
    assert!(notice_has(
        &loaded.notices,
        &messages::serial_free_message(PORT)
    ));
}

#[test]
fn serial_haptic_missing_port_is_not_scheduled() {
    const PORT: &str = "/dev/ttyHAPTIC-TEST";
    let config = serial_haptic_config(PORT, Some(HAPTIC_MOTOR_CHANNEL_ONE));
    let mut seen = String::new();
    let missing = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| {
            seen = path.to_string();
            false
        },
    );
    assert_eq!(seen, PORT);
    assert!(missing.devices.is_empty());
    assert!(notice_has(
        &missing.notices,
        messages::MSG_SERIAL_HAPTIC_INIT
    ));
    assert!(notice_has(
        &missing.notices,
        &messages::haptic_effect_message(messages::VIBRATION_SLIP)
    ));
    assert!(notice_has(
        &missing.notices,
        messages::MSG_SERIAL_OPEN_ERROR
    ));
    assert!(notice_has(
        &missing.notices,
        &messages::serial_init_error_message(messages::SERIAL_OPEN_ERROR)
    ));
    assert!(notice_absent(
        &missing.notices,
        messages::MSG_SERIAL_PORT_OPENED
    ));
}

#[test]
fn serial_haptic_without_sim_support_does_not_open() {
    const PORT: &str = "/dev/ttyHAPTIC-TEST";
    let config = serial_haptic_config(PORT, Some(HAPTIC_MOTOR_CHANNEL_ONE));
    let mut seen = false;
    let missing = open_profile_with(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        false,
        None,
        PortMode::Probe {
            hid: &mut |_vendor, _product| false,
            serial: &mut |_path| {
                seen = true;
                true
            },
            sysfs: None,
            now_ns: PROBE_OPEN_NS,
            led_reply: None,
        },
    );
    assert!(!seen);
    assert!(missing.devices.is_empty());
    assert!(notice_has(
        &missing.notices,
        messages::MSG_SERIAL_HAPTIC_INIT
    ));
    assert!(notice_has(
        &missing.notices,
        &messages::serial_init_error_message(messages::UNSUPPORTED_SIM_FEATURE)
    ));
    assert!(notice_has(
        &missing.notices,
        &messages::could_not_initialize_message(CLASS_SERIAL)
    ));
    assert!(notice_absent(&missing.notices, messages::MSG_SERIAL_START));
    assert!(notice_absent(
        &missing.notices,
        messages::MSG_SERIAL_PORT_OPENED
    ));
    assert!(notice_absent(
        &missing.notices,
        messages::MSG_USB_NO_HAPTICS
    ));
    assert!(notice_absent(
        &missing.notices,
        &messages::haptic_effect_message(messages::VIBRATION_SLIP)
    ));
}

#[test]
fn serial_haptic_writes_slip_and_keeps_the_effect_byte() {
    const PORT: &str = "/dev/ttyHAPTIC-TEST";
    const SAMPLE_SPEED: u32 = 80;
    const SAMPLE_Y: f64 = 1.0;
    const SAMPLE_GAS: f64 = 0.2;
    const SAMPLE_SLIP: f64 = -0.4;
    const STRONGER_SLIP: f64 = -0.8;
    const SAMPLE_PLAY: f64 = 0.4;
    const SLIP_SPEED: u8 = 102;
    const STRONGER_SPEED: u8 = 204;
    let config = serial_haptic_config(PORT, Some(HAPTIC_MOTOR_CHANNEL_ONE));
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| path == PORT,
    );
    assert_eq!(loaded.devices.len(), 1);
    assert!(notice_before(
        &loaded.notices,
        &messages::serial_subtype_message(names::SUBTYPE_SERIAL_HAPTIC),
        messages::MSG_SERIAL_HAPTIC_INIT
    ));
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_SERIAL_HAPTIC_INIT,
        &messages::haptic_effect_message(messages::VIBRATION_SLIP)
    ));
    assert!(notice_before(
        &loaded.notices,
        &messages::haptic_effect_message(messages::VIBRATION_SLIP),
        messages::MSG_SERIAL_START
    ));
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_SERIAL_START,
        messages::MSG_SERIAL_PORT_OPENED
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::haptic_motor_message(HAPTIC_MOTOR_CHANNEL_ONE)
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::serial_baud_message(serial_baud(keys::BAUD_DEFAULT))
    ));
    let mut devices = loaded.devices;
    let frame = csl_frame(
        SAMPLE_SPEED,
        SAMPLE_Y,
        SAMPLE_GAS,
        WHEEL_FRONT_LEFT,
        SAMPLE_SLIP,
    );
    let tick = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert!(notice_has(&tick, messages::MSG_SERIAL_HAPTIC_UPDATING));
    const ZERO_SLIP: f64 = 0.0;
    let wheelslip =
        messages::wheelslip_from_sim_message(&[SAMPLE_SLIP, ZERO_SLIP, ZERO_SLIP, ZERO_SLIP]);
    assert!(notice_before(
        &tick,
        messages::MSG_SERIAL_HAPTIC_UPDATING,
        &wheelslip
    ));
    assert!(notice_before(
        &tick,
        &wheelslip,
        &messages::slip_is_message(SAMPLE_PLAY)
    ));
    assert!(notice_before(
        &tick,
        &messages::slip_is_message(SAMPLE_PLAY),
        &messages::serial_haptic_channel_message(
            names::EFFECT_TYRE_SLIP,
            i32::from(SLIP_SPEED),
            HAPTIC_LOG_MOTOR_ONE,
            SAMPLE_PLAY,
            keys::AMPFACTOR_DEFAULT,
        )
    ));
    assert!(notice_has(
        &tick,
        &messages::arduino_copy_message(serial::HAPTIC_PACKET_LEN)
    ));
    let held = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert!(notice_has(&held, messages::MSG_SERIAL_HAPTIC_UPDATING));
    assert!(notice_has(&held, &messages::slip_is_message(SAMPLE_PLAY)));
    assert!(notice_absent(
        &held,
        &messages::serial_haptic_channel_message(
            names::EFFECT_TYRE_SLIP,
            i32::from(SLIP_SPEED),
            HAPTIC_LOG_MOTOR_ONE,
            SAMPLE_PLAY,
            keys::AMPFACTOR_DEFAULT,
        )
    ));
    let stronger = csl_frame(
        SAMPLE_SPEED,
        SAMPLE_Y,
        SAMPLE_GAS,
        WHEEL_FRONT_LEFT,
        STRONGER_SLIP,
    );
    let _ = devices.tick(0, &stronger, PROBE_OPEN_NS);
    let idle = csl_frame(SAMPLE_SPEED, SAMPLE_Y, 0.0, WHEEL_FRONT_LEFT, SAMPLE_SLIP);
    let idle_tick = devices.tick(0, &idle, PROBE_OPEN_NS);
    assert!(notice_has(
        &idle_tick,
        &messages::serial_haptic_channel_message(
            names::EFFECT_TYRE_SLIP,
            0,
            HAPTIC_LOG_MOTOR_ONE,
            0.0,
            keys::AMPFACTOR_DEFAULT,
        )
    ));
    let frames = devices.captured_serial(0).expect("captured");
    assert_eq!(
        frames,
        vec![
            haptic_slip_packet(SLIP_SPEED, true),
            haptic_slip_packet(SLIP_SPEED, false),
            haptic_slip_packet(STRONGER_SPEED, true),
            haptic_slip_packet(0, true),
        ]
    );
    let released = devices.release(PROBE_OPEN_NS);
    assert!(notice_before(
        &released,
        messages::MSG_SERIAL_HAPTIC_ZERO,
        &messages::serial_free_message(PORT)
    ));
    assert!(notice_absent(
        &released,
        messages::MSG_SERIAL_HAPTIC_UPDATING
    ));
    assert!(devices.captured_serial(0).is_none());
}

#[test]
fn serial_haptic_unset_motor_writes_zeros() {
    const PORT: &str = "/dev/ttyHAPTIC-TEST";
    const SAMPLE_SPEED: u32 = 80;
    const SAMPLE_Y: f64 = 1.0;
    const SAMPLE_GAS: f64 = 0.2;
    const SAMPLE_SLIP: f64 = -0.4;
    let config = serial_haptic_config(PORT, None);
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| path == PORT,
    );
    assert_eq!(loaded.devices.len(), 1);
    assert!(notice_has(
        &loaded.notices,
        &messages::haptic_motor_message(HAPTIC_MOTOR_DEFAULT)
    ));
    let mut devices = loaded.devices;
    let frame = csl_frame(
        SAMPLE_SPEED,
        SAMPLE_Y,
        SAMPLE_GAS,
        WHEEL_FRONT_LEFT,
        SAMPLE_SLIP,
    );
    let tick = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert!(notice_absent(
        &tick,
        &messages::serial_haptic_channel_message(
            names::EFFECT_TYRE_SLIP,
            0,
            HAPTIC_LOG_MOTOR_ONE,
            SAMPLE_SLIP.abs(),
            keys::AMPFACTOR_DEFAULT,
        )
    ));
    let frames = devices.captured_serial(0).expect("captured");
    assert_eq!(frames, vec![vec![0; serial::HAPTIC_PACKET_LEN as usize]]);
}

fn serial_haptic_config(path: &str, motors: Option<i64>) -> CargopitConfig {
    const HAPTIC_FPS: i64 = 60;
    let mut device = DeviceEntry::new();
    device.set_str(keys::KEY_DEVICE, keys::CLASS_SERIAL);
    let kind = names::name_for(names::SERIAL_TYPES, names::SUBTYPE_SERIAL_HAPTIC).expect("haptic");
    device.set_str(keys::KEY_TYPE, kind);
    device.set_str(keys::KEY_DEVPATH, path);
    device.set_int(keys::KEY_BAUD, keys::BAUD_DEFAULT);
    let effect = names::name_for(names::EFFECTS, names::EFFECT_TYRE_SLIP).expect("slip");
    device.set_str(keys::KEY_EFFECT, effect);
    if let Some(motors) = motors {
        device.set_int(keys::KEY_MOTORS, motors);
    }
    device.set_bool(keys::KEY_ENABLED, true);
    device.set_int(keys::KEY_FPS, HAPTIC_FPS);
    CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![device],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    }
}

fn haptic_slip_packet(speed: u8, flagged: bool) -> Vec<u8> {
    let mut packet = vec![0; serial::HAPTIC_PACKET_LEN as usize];
    packet[HAPTIC_EFFECT_ONE] = speed;
    if flagged {
        packet[HAPTIC_MOTOR_ONE] = HAPTIC_MOTOR_FLAG;
    }
    packet
}

#[test]
fn simled_missing_port_is_not_scheduled() {
    const PORT: &str = "/dev/ttySIMLED-TEST";
    let config = simled_config(PORT, None);
    let mut seen = String::new();
    let missing = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| {
            seen = path.to_string();
            false
        },
    );
    assert_eq!(seen, PORT);
    assert!(missing.devices.is_empty());
    assert!(notice_has(&missing.notices, messages::MSG_SIMLED_INIT));
    assert!(notice_has(
        &missing.notices,
        messages::MSG_SERIAL_OPEN_ERROR
    ));
    assert!(notice_absent(
        &missing.notices,
        messages::MSG_SERIAL_PORT_OPENED
    ));
}

#[test]
fn simled_writes_the_same_pattern_on_every_tick() {
    const PORT: &str = "/dev/ttySIMLED-TEST";
    const TOTAL: i64 = 8;
    const SAMPLE_RPM: u32 = 4_000;
    const SAMPLE_MAX: u32 = 8_000;
    const SAMPLE_LIT: i32 = 4;
    const REPEATED_TICKS: usize = 2;
    let config = simled_config(PORT, Some(SimLedSpanConfig::full(TOTAL)));
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| path == PORT,
    );
    assert_eq!(loaded.devices.len(), 1);
    assert!(notice_before(
        &loaded.notices,
        &messages::serial_subtype_message(names::SUBTYPE_SIMLED),
        messages::MSG_SIMLED_INIT
    ));
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_SIMLED_INIT,
        messages::MSG_SERIAL_START
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::serial_baud_message(serial_baud(keys::BAUD_DEFAULT))
    ));
    let expected = serial::simled_report(
        SAMPLE_RPM,
        SAMPLE_MAX,
        config_i32(TOTAL),
        config_i32(keys::STARTLED_DEFAULT),
        config_i32(TOTAL),
    )
    .expect("span");
    assert_eq!(expected.lit, SAMPLE_LIT);
    let mut devices = loaded.devices;
    let frame = shift_frame(SAMPLE_RPM, SAMPLE_MAX);
    let tick = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert!(notice_has(
        &tick,
        &messages::shiftlights_lit_message(expected.lit)
    ));
    let copied = i32::try_from(expected.bytes.len()).unwrap_or(i32::MAX);
    assert!(notice_absent(
        &tick,
        &messages::arduino_copy_message(copied)
    ));
    let _ = devices.tick(0, &frame, PROBE_OPEN_NS);
    let repeated = {
        let frames = devices.captured_serial(0).expect("captured");
        frames.len() == REPEATED_TICKS && frames.iter().all(|frame| frame == &expected.bytes)
    };
    assert!(repeated);
    let released = devices.release(PROBE_OPEN_NS);
    assert!(notice_has(&released, &messages::serial_free_message(PORT)));
    assert!(notice_absent(
        &released,
        &messages::shiftlights_lit_message(expected.lit)
    ));
    assert!(devices.captured_serial(0).is_none());
}

#[test]
fn simled_default_span_lights_the_first_led() {
    const PORT: &str = "/dev/ttySIMLED-TEST";
    const SAMPLE_RPM: u32 = 8_000;
    let config = simled_config(PORT, None);
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| path == PORT,
    );
    assert_eq!(loaded.devices.len(), 1);
    let expected = serial::simled_report(
        SAMPLE_RPM,
        SAMPLE_RPM,
        config_i32(keys::NUMLEDS_DEFAULT),
        config_i32(keys::STARTLED_DEFAULT),
        config_i32(keys::ENDLED_DEFAULT),
    )
    .expect("default span");
    let mut devices = loaded.devices;
    let frame = shift_frame(SAMPLE_RPM, SAMPLE_RPM);
    let tick = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert!(notice_has(
        &tick,
        &messages::shiftlights_lit_message(expected.lit)
    ));
    assert_eq!(
        devices.captured_serial(0).map(|frames| frames.to_vec()),
        Some(vec![expected.bytes])
    );
}

#[test]
fn custom_simled_missing_port_is_not_scheduled() {
    const PORT: &str = "/dev/ttySIMLED-TEST";
    let config = custom_simled_config(PORT, CUSTOM_SCRIPT_NAME);
    let mut seen = String::new();
    let missing = open_simled(
        &config,
        |path| {
            seen = path.to_string();
            false
        },
        None,
    );
    assert_eq!(seen, PORT);
    assert!(missing.devices.is_empty());
    assert!(notice_has(
        &missing.notices,
        messages::MSG_SIMLED_CUSTOM_INIT
    ));
    assert!(notice_has(
        &missing.notices,
        messages::MSG_SERIAL_OPEN_ERROR
    ));
    assert!(notice_absent(
        &missing.notices,
        messages::MSG_SERIAL_PORT_OPENED
    ));
    assert!(notice_absent(&missing.notices, messages::MSG_SIMLED_INIT));
}

#[test]
fn custom_simled_writes_the_script_packet_every_tick() {
    const PORT: &str = "/dev/ttySIMLED-TEST";
    const REPEATED_TICKS: usize = 2;
    const CUSTOM_REPLY_LEDS: i32 = 8;
    const GREEN_CHANNEL: usize = 1;
    const LED_ON: u8 = 0xff;
    let _script = custom_script(CUSTOM_SCRIPT_NAME, CUSTOM_SIMLED_LUA);
    let config = custom_simled_config(PORT, CUSTOM_SCRIPT_NAME);
    let loaded = open_simled(&config, |path| path == PORT, None);
    assert_eq!(loaded.devices.len(), 1);
    assert!(custom_simled_notice_order(
        &loaded.notices,
        CUSTOM_REPLY_LEDS
    ));
    assert!(notice_absent(&loaded.notices, messages::MSG_SIMLED_INIT));
    let query = serial::simled_count_query();
    assert_eq!(
        loaded
            .devices
            .captured_serial(0)
            .map(|frames| frames.to_vec()),
        Some(vec![query.clone()])
    );
    let expected = custom_simled_packet(CUSTOM_REPLY_LEDS);
    assert_eq!(expected.leds[GREEN_CHANNEL], LED_ON);
    let copied = i32::try_from(expected.packet.len()).unwrap_or(i32::MAX);
    let mut devices = loaded.devices;
    let frame = shift_frame(0, 0);
    let tick = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert!(notice_has(&tick, &messages::arduino_copy_message(copied)));
    assert!(notice_has(
        &tick,
        &messages::simled_custom_wrote_message(copied)
    ));
    let _ = devices.tick(0, &frame, PROBE_OPEN_NS);
    let frames = devices.captured_serial(0).expect("captured").to_vec();
    assert_eq!(frames.len(), 1 + REPEATED_TICKS);
    assert_eq!(frames[0], query);
    assert!(frames[1..].iter().all(|frame| frame == &expected.packet));
    let released = devices.release(PROBE_OPEN_NS);
    assert!(notice_has(&released, &messages::serial_free_message(PORT)));
    assert!(notice_absent(
        &released,
        &messages::arduino_copy_message(copied)
    ));
    assert!(notice_absent(
        &released,
        &messages::simled_custom_wrote_message(copied)
    ));
    assert!(devices.captured_serial(0).is_none());
}

#[test]
fn custom_simled_rejects_an_invalid_count() {
    const PORT: &str = "/dev/ttySIMLED-TEST";
    const INVALID_LED_REPLY: &[u8] = b"nope";
    let _script = custom_script(CUSTOM_REJECT_SCRIPT_NAME, CUSTOM_SIMLED_LUA);
    let config = custom_simled_config(PORT, CUSTOM_REJECT_SCRIPT_NAME);
    let loaded = open_simled(&config, |_path| true, Some(INVALID_LED_REPLY));
    assert!(loaded.devices.is_empty());
    assert!(notice_has(
        &loaded.notices,
        &messages::simled_count_invalid_message("nope")
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::simled_count_message(SIMLED_COUNT_UNSET)
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::serial_init_error_message(messages::SERIAL_OPEN_ERROR)
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::serial_free_message(PORT)
    ));
    assert!(notice_absent(&loaded.notices, messages::MSG_SIMLED_LUA_OK));
}

#[test]
fn custom_simled_with_no_count_still_loads_lua() {
    const PORT: &str = "/dev/ttySIMLED-TEST";
    const EMPTY_LED_REPLY: &[u8] = b"";
    const REPEATED_TICKS: usize = 2;
    let _script = custom_script(CUSTOM_EMPTY_SCRIPT_NAME, CUSTOM_SIMLED_LUA);
    let config = custom_simled_config(PORT, CUSTOM_EMPTY_SCRIPT_NAME);
    let loaded = open_simled(&config, |path| path == PORT, Some(EMPTY_LED_REPLY));
    assert_eq!(loaded.devices.len(), 1);
    assert_eq!(
        notice_count(&loaded.notices, messages::MSG_SIMLED_COUNT_ATTEMPT),
        serial::SIMLED_QUERY_ATTEMPTS
    );
    const WAIT_EVENTS_PER_QUERY: usize = 2;
    assert_eq!(
        notice_count(&loaded.notices, messages::MSG_SET_EVENT_ON_PORT),
        serial::SIMLED_QUERY_ATTEMPTS * WAIT_EVENTS_PER_QUERY
    );
    const FIRST_SERIAL_SLOT: i32 = 0;
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_SIMLED_COUNT_SEND,
        &messages::serial_device_id_message(FIRST_SERIAL_SLOT)
    ));
    assert!(notice_before(
        &loaded.notices,
        &messages::serial_device_id_message(FIRST_SERIAL_SLOT),
        messages::MSG_SET_EVENT_ON_PORT
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::simled_count_message(SIMLED_COUNT_UNSET)
    ));
    assert!(notice_has(&loaded.notices, messages::MSG_SIMLED_LUA_OK));
    let query = serial::simled_count_query();
    let mut devices = loaded.devices;
    let frame = shift_frame(0, 0);
    for _tick in 0..REPEATED_TICKS {
        let tick = devices.tick(0, &frame, PROBE_OPEN_NS);
        assert!(tick.is_empty());
    }
    let frames = devices.captured_serial(0).expect("captured");
    assert_eq!(frames.len(), serial::SIMLED_QUERY_ATTEMPTS);
    assert!(frames.iter().all(|frame| frame == &query));
}

#[test]
fn custom_simled_missing_script_is_not_scheduled() {
    const PORT: &str = "/dev/ttySIMLED-TEST";
    let path = std::env::temp_dir().join(CUSTOM_MISSING_SCRIPT_NAME);
    let _ = std::fs::remove_file(&path);
    let config = custom_simled_config(PORT, CUSTOM_MISSING_SCRIPT_NAME);
    let loaded = open_simled(&config, |_path| true, None);
    assert!(loaded.devices.is_empty());
    assert!(notice_has(
        &loaded.notices,
        &messages::simled_count_message(CUSTOM_REPLY_LEDS)
    ));
    assert!(notice_has(&loaded.notices, messages::MSG_SIMLED_LUA_INIT));
    assert!(notice_absent(&loaded.notices, messages::MSG_SIMLED_LUA_OK));
    assert!(notice_has(
        &loaded.notices,
        &messages::serial_init_error_message(messages::SERIAL_OPEN_ERROR)
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::serial_free_message(PORT)
    ));
}

const ARDUINO_CUSTOM_LUA: &str = "Message = \"parity\"\n";
const ARDUINO_CUSTOM_QUIET: &str = "-- quiet\n";
const ARDUINO_CUSTOM_ERROR: &str = "Message = \"parity\"\nerror(\"boom\")\n";
const ARDUINO_CUSTOM_MESSAGE: &str = "parity";
const ARDUINO_SCRIPT_NAME: &str = "cargopit-arduino-custom.lua";
const ARDUINO_TICK_SCRIPT_NAME: &str = "cargopit-arduino-custom-tick.lua";
const ARDUINO_QUIET_SCRIPT_NAME: &str = "cargopit-arduino-custom-quiet.lua";
const ARDUINO_ERROR_SCRIPT_NAME: &str = "cargopit-arduino-custom-error.lua";
const ARDUINO_MISSING_SCRIPT_NAME: &str = "cargopit-arduino-custom-missing.lua";

#[test]
fn arduino_custom_missing_port_is_not_scheduled() {
    const PORT: &str = "/dev/ttyCUSTOM-TEST";
    let _script = custom_script(ARDUINO_SCRIPT_NAME, ARDUINO_CUSTOM_LUA);
    let config = arduino_custom_config(PORT, Some(ARDUINO_SCRIPT_NAME));
    let mut seen = String::new();
    let missing = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| {
            seen = path.to_string();
            false
        },
    );
    assert_eq!(seen, PORT);
    assert!(missing.devices.is_empty());
    assert!(notice_has(
        &missing.notices,
        messages::MSG_ARDUINO_CUSTOM_INIT
    ));
    assert!(notice_has(
        &missing.notices,
        messages::MSG_SERIAL_OPEN_ERROR
    ));
    assert!(notice_absent(
        &missing.notices,
        messages::MSG_SERIAL_PORT_OPENED
    ));
    assert!(notice_absent(
        &missing.notices,
        messages::MSG_SIMLED_LUA_INIT
    ));
}

#[test]
fn arduino_custom_writes_the_script_message_every_tick() {
    const PORT: &str = "/dev/ttyCUSTOM-TEST";
    const REPEATED_TICKS: usize = 2;
    let _script = custom_script(ARDUINO_TICK_SCRIPT_NAME, ARDUINO_CUSTOM_LUA);
    let config = arduino_custom_config(PORT, Some(ARDUINO_TICK_SCRIPT_NAME));
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| path == PORT,
    );
    assert_eq!(loaded.devices.len(), 1);
    assert!(arduino_custom_notice_order(&loaded.notices));
    assert!(notice_absent(
        &loaded.notices,
        messages::MSG_SIMLED_COUNT_ATTEMPT
    ));
    assert_eq!(
        loaded.devices.captured_serial(0).map(|frames| frames.len()),
        Some(0)
    );
    let copied = i32::try_from(ARDUINO_CUSTOM_MESSAGE.len()).unwrap_or(i32::MAX);
    let mut devices = loaded.devices;
    let frame = shift_frame(0, 0);
    let tick = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert!(notice_has(&tick, &messages::arduino_copy_message(copied)));
    assert!(notice_has(
        &tick,
        &messages::arduino_custom_wrote_message(ARDUINO_CUSTOM_MESSAGE, copied)
    ));
    let _ = devices.tick(0, &frame, PROBE_OPEN_NS);
    let frames = devices.captured_serial(0).expect("captured").to_vec();
    assert_eq!(frames.len(), REPEATED_TICKS);
    assert!(frames
        .iter()
        .all(|frame| frame == ARDUINO_CUSTOM_MESSAGE.as_bytes()));
    let released = devices.release(PROBE_OPEN_NS);
    assert!(notice_has(&released, &messages::serial_free_message(PORT)));
    assert!(notice_absent(
        &released,
        &messages::arduino_copy_message(copied)
    ));
    assert!(notice_absent(
        &released,
        &messages::arduino_custom_wrote_message(ARDUINO_CUSTOM_MESSAGE, copied)
    ));
    assert!(notice_absent(&released, messages::MSG_C12_LUA_CLOSE));
    assert!(devices.captured_serial(0).is_none());
}

#[test]
fn arduino_custom_without_a_message_writes_nothing() {
    const PORT: &str = "/dev/ttyCUSTOM-TEST";
    let _script = custom_script(ARDUINO_QUIET_SCRIPT_NAME, ARDUINO_CUSTOM_QUIET);
    let config = arduino_custom_config(PORT, Some(ARDUINO_QUIET_SCRIPT_NAME));
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| path == PORT,
    );
    assert_eq!(loaded.devices.len(), 1);
    let mut devices = loaded.devices;
    let tick = devices.tick(0, &shift_frame(0, 0), PROBE_OPEN_NS);
    assert!(tick.is_empty());
    assert_eq!(
        devices.captured_serial(0).map(|frames| frames.len()),
        Some(0)
    );
}

#[test]
fn arduino_custom_keeps_a_message_set_before_a_script_error() {
    const PORT: &str = "/dev/ttyCUSTOM-TEST";
    let _script = custom_script(ARDUINO_ERROR_SCRIPT_NAME, ARDUINO_CUSTOM_ERROR);
    let config = arduino_custom_config(PORT, Some(ARDUINO_ERROR_SCRIPT_NAME));
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| path == PORT,
    );
    assert_eq!(loaded.devices.len(), 1);
    let copied = i32::try_from(ARDUINO_CUSTOM_MESSAGE.len()).unwrap_or(i32::MAX);
    let mut devices = loaded.devices;
    let tick = devices.tick(0, &shift_frame(0, 0), PROBE_OPEN_NS);
    assert!(notice_has(
        &tick,
        &messages::arduino_custom_wrote_message(ARDUINO_CUSTOM_MESSAGE, copied)
    ));
    assert_eq!(
        devices.captured_serial(0).map(|frames| frames.to_vec()),
        Some(vec![ARDUINO_CUSTOM_MESSAGE.as_bytes().to_vec()])
    );
}

#[test]
fn arduino_custom_missing_script_is_not_scheduled() {
    const PORT: &str = "/dev/ttyCUSTOM-TEST";
    let path = std::env::temp_dir().join(ARDUINO_MISSING_SCRIPT_NAME);
    let _ = std::fs::remove_file(&path);
    let config = arduino_custom_config(PORT, Some(ARDUINO_MISSING_SCRIPT_NAME));
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |_path| true,
    );
    assert!(loaded.devices.is_empty());
    assert!(notice_has(&loaded.notices, messages::MSG_SIMLED_LUA_INIT));
    assert!(notice_absent(&loaded.notices, messages::MSG_SIMLED_LUA_OK));
    assert!(notice_absent(
        &loaded.notices,
        messages::MSG_SIMLED_COUNT_ATTEMPT
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::serial_init_error_message(messages::SERIAL_OPEN_ERROR)
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::serial_free_message(PORT)
    ));
}

#[test]
fn arduino_custom_without_a_script_does_not_open() {
    const PORT: &str = "/dev/ttyCUSTOM-TEST";
    let mut seen = false;
    let missing = open_profile_ports(
        &arduino_custom_config(PORT, None),
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |_path| {
            seen = true;
            true
        },
    );
    assert!(!seen);
    assert!(missing.devices.is_empty());
    assert!(notice_has(
        &missing.notices,
        messages::MSG_ARDUINO_CUSTOM_INIT
    ));
    assert!(notice_has(&missing.notices, messages::MSG_SERIAL_START));
    assert!(notice_absent(
        &missing.notices,
        messages::MSG_SERIAL_PORT_OPENED
    ));
    assert!(notice_absent(
        &missing.notices,
        messages::MSG_SERIAL_OPENING
    ));
    assert!(notice_has(
        &missing.notices,
        &messages::serial_init_error_message(messages::SERIAL_OPEN_ERROR)
    ));
    let mut seen_none = false;
    let named_none = open_profile_ports(
        &arduino_custom_config(PORT, Some(keys::CONFIG_VALUE_NONE)),
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |_path| {
            seen_none = true;
            true
        },
    );
    assert!(!seen_none);
    assert!(named_none.devices.is_empty());
    assert!(notice_has(
        &named_none.notices,
        messages::MSG_ARDUINO_CUSTOM_INIT
    ));
}

fn arduino_custom_config(port: &str, script: Option<&str>) -> CargopitConfig {
    const CUSTOM_FPS: i64 = 60;
    let mut device = DeviceEntry::new();
    device.set_str(keys::KEY_DEVICE, keys::CLASS_SERIAL);
    let kind = names::name_for(names::SERIAL_TYPES, names::SUBTYPE_ARDUINO_CUSTOM)
        .expect("arduino custom");
    device.set_str(keys::KEY_TYPE, kind);
    device.set_str(keys::KEY_DEVPATH, port);
    device.set_int(keys::KEY_BAUD, keys::BAUD_DEFAULT);
    if let Some(name) = script {
        let path = if name.eq_ignore_ascii_case(keys::CONFIG_VALUE_NONE) {
            name.to_string()
        } else {
            std::env::temp_dir().join(name).display().to_string()
        };
        device.set_str(keys::KEY_CONFIG, path);
    }
    device.set_bool(keys::KEY_ENABLED, true);
    device.set_int(keys::KEY_FPS, CUSTOM_FPS);
    CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![device],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    }
}

fn arduino_custom_notice_order(notices: &[InitNotice]) -> bool {
    let messages = [
        messages::serial_subtype_message(names::SUBTYPE_ARDUINO_CUSTOM),
        messages::MSG_ARDUINO_CUSTOM_INIT.to_string(),
        messages::MSG_SERIAL_START.to_string(),
        messages::MSG_SERIAL_PORT_OPENED.to_string(),
        messages::MSG_SIMLED_LUA_INIT.to_string(),
        messages::MSG_SIMLED_LUA_OK.to_string(),
    ];
    notice_sequence(notices, &messages)
}

struct SimLedSpanConfig {
    total: i64,
    startled: i64,
    endled: i64,
}

impl SimLedSpanConfig {
    fn full(total: i64) -> Self {
        Self {
            total,
            startled: keys::STARTLED_DEFAULT,
            endled: total,
        }
    }
}

fn simled_config(path: &str, span: Option<SimLedSpanConfig>) -> CargopitConfig {
    const SIMLED_FPS: i64 = 60;
    let mut device = DeviceEntry::new();
    device.set_str(keys::KEY_DEVICE, keys::CLASS_SERIAL);
    let kind = names::name_for(names::SERIAL_TYPES, names::SUBTYPE_SIMLED).expect("simled");
    device.set_str(keys::KEY_TYPE, kind);
    device.set_str(keys::KEY_DEVPATH, path);
    device.set_int(keys::KEY_BAUD, keys::BAUD_DEFAULT);
    if let Some(span) = span {
        device.set_int(keys::KEY_NUMLEDS, span.total);
        device.set_int(keys::KEY_STARTLED, span.startled);
        device.set_int(keys::KEY_ENDLED, span.endled);
    }
    device.set_bool(keys::KEY_ENABLED, true);
    device.set_int(keys::KEY_FPS, SIMLED_FPS);
    CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![device],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    }
}

const CUSTOM_SIMLED_LUA: &str = "led_clear_all()\nset_led_to_color(1, GREEN)\n";
const CUSTOM_SCRIPT_NAME: &str = "cargopit-simled-custom.lua";
const CUSTOM_EMPTY_SCRIPT_NAME: &str = "cargopit-simled-custom-empty.lua";
const CUSTOM_INVALID_SCRIPT_NAME: &str = "cargopit-simled-custom-invalid.lua";
const CUSTOM_REJECT_SCRIPT_NAME: &str = "cargopit-simled-custom-reject.lua";
const CUSTOM_MISSING_SCRIPT_NAME: &str = "cargopit-simled-missing.lua";
const CUSTOM_REPLY_LEDS: i32 = 8;

struct CustomSimLedPaint {
    leds: Vec<u8>,
    packet: Vec<u8>,
}

fn custom_script(name: &str, source: &str) -> TempScript {
    TempScript::write(&std::env::temp_dir().join(name), source)
}

fn custom_simled_config(port: &str, name: &str) -> CargopitConfig {
    let mut config = simled_config(port, None);
    let path = std::env::temp_dir().join(name);
    config.profiles[0].devices[0].set_str(keys::KEY_CONFIG, path.display().to_string());
    config
}

fn custom_simled_packet(total: i32) -> CustomSimLedPaint {
    let mut painter = LuaHost::load(CUSTOM_SIMLED_LUA, LuaLedMode::Serial).expect("script");
    let mut sample = Telemetry::new();
    let tick = painter
        .call(&mut sample, i64::from(total), &SystemClock::new())
        .expect("paint");
    let count = usize::try_from(total).unwrap_or(0);
    CustomSimLedPaint {
        leds: tick.leds.clone(),
        packet: serial::simled_packet(count, &tick.leds),
    }
}

fn open_simled(
    config: &CargopitConfig,
    mut serial: impl FnMut(&str) -> bool,
    led_reply: Option<&[u8]>,
) -> ProfileLoad {
    open_profile_with(
        config,
        0,
        false,
        PLAY_USES_PULSES,
        ASSUME_SIM_SUPPORTS_HAPTICS,
        None,
        PortMode::Probe {
            hid: &mut |_vendor, _product| false,
            serial: &mut serial,
            sysfs: None,
            now_ns: PROBE_OPEN_NS,
            led_reply,
        },
    )
}

fn custom_simled_notice_order(notices: &[InitNotice], count: i32) -> bool {
    let messages = [
        messages::serial_subtype_message(names::SUBTYPE_SIMLED),
        messages::MSG_SIMLED_CUSTOM_INIT.to_string(),
        messages::MSG_SERIAL_START.to_string(),
        messages::MSG_SERIAL_PORT_OPENED.to_string(),
        messages::MSG_SIMLED_COUNT_ATTEMPT.to_string(),
        messages::simled_count_message(count),
        messages::MSG_SIMLED_LUA_INIT.to_string(),
        messages::MSG_SIMLED_LUA_OK.to_string(),
    ];
    notice_sequence(notices, &messages)
}

fn notice_sequence(notices: &[InitNotice], messages: &[String]) -> bool {
    let mut cursor = 0;
    for message in messages {
        let Some(found) = notices[cursor..]
            .iter()
            .position(|notice| notice.message == *message)
        else {
            return false;
        };
        cursor = cursor.saturating_add(found).saturating_add(1);
    }
    true
}

fn notice_count(notices: &[InitNotice], message: &str) -> usize {
    notices
        .iter()
        .filter(|notice| notice.message == message)
        .count()
}

fn append_device(mut config: CargopitConfig, extra: CargopitConfig) -> CargopitConfig {
    let Some(profile) = extra.profiles.into_iter().next() else {
        return config;
    };
    if let Some(target) = config.profiles.first_mut() {
        target.devices.extend(profile.devices);
    }
    config
}

fn simwind_config(path: &str, baud: i64) -> CargopitConfig {
    const WIND_FPS: i64 = 60;
    let mut device = DeviceEntry::new();
    device.set_str(keys::KEY_DEVICE, keys::CLASS_SERIAL);
    let kind = names::name_for(names::SERIAL_TYPES, names::SUBTYPE_SIM_WIND).expect("sim wind");
    device.set_str(keys::KEY_TYPE, kind);
    device.set_str(keys::KEY_DEVPATH, path);
    device.set_int(keys::KEY_BAUD, baud);
    device.set_bool(keys::KEY_ENABLED, true);
    device.set_int(keys::KEY_FPS, WIND_FPS);
    CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![device],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    }
}

fn shiftlights_config(path: &str, baud: i64, lights: i64) -> CargopitConfig {
    let mut device = DeviceEntry::new();
    device.set_str(keys::KEY_DEVICE, keys::CLASS_SERIAL);
    let kind =
        names::name_for(names::SERIAL_TYPES, names::SUBTYPE_SHIFT_LIGHTS).expect("shift lights");
    device.set_str(keys::KEY_TYPE, kind);
    device.set_str(keys::KEY_DEVPATH, path);
    device.set_int(keys::KEY_BAUD, baud);
    const SHIFT_FPS: i64 = 60;
    device.set_int(keys::KEY_NUMLIGHTS, lights);
    device.set_bool(keys::KEY_ENABLED, true);
    device.set_int(keys::KEY_FPS, SHIFT_FPS);
    CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![device],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    }
}

const MOZA_WHEEL_FPS: i64 = 60;

fn moza_config(path: &str, baud: i64) -> CargopitConfig {
    moza_wheel_config(path, baud, keys::SUBTYPE_MOZA_R9)
}

fn moza_wheel_config(path: &str, baud: i64, hardware: &str) -> CargopitConfig {
    let mut device = DeviceEntry::new();
    device.set_str(keys::KEY_DEVICE, keys::CLASS_SERIAL);
    device.set_str(keys::KEY_TYPE, keys::TYPE_WHEEL);
    device.set_str(keys::KEY_SUBTYPE, hardware);
    device.set_str(keys::KEY_DEVPATH, path);
    device.set_int(keys::KEY_BAUD, baud);
    device.set_bool(keys::KEY_ENABLED, true);
    device.set_int(keys::KEY_FPS, MOZA_WHEEL_FPS);
    CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![device],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    }
}

fn hardware_name(value: i32, index: usize) -> &'static str {
    names::HARDWARE
        .iter()
        .filter(|entry| entry.value == value)
        .nth(index)
        .map(|entry| entry.name)
        .expect("hardware name")
}

#[test]
fn moza_r9_arms_from_the_configured_port() {
    const PORT: &str = "/dev/ttyMOZA-TEST";
    let config = moza_config(PORT, keys::BAUD_DEFAULT);
    let baud = serial::moza_r9_open_baud(keys::BAUD_DEFAULT);
    let missing = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |_path| false,
    );
    assert!(missing.devices.is_empty());
    assert!(missing
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_SERIAL_OPEN_ERROR));
    assert!(missing.notices.iter().any(|notice| {
        notice.message == messages::serial_init_error_message(messages::SERIAL_OPEN_ERROR)
    }));
    assert!(missing
        .notices
        .iter()
        .any(|notice| { notice.message == messages::could_not_initialize_message(CLASS_SERIAL) }));
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |_path| true,
    );
    assert_eq!(loaded.devices.len(), 1);
    assert_eq!(loaded.devices.device(0).unwrap().kind(), DeviceKind::Serial);
    assert!(loaded.notices.iter().any(|notice| {
        notice.message == messages::serial_init_port_message(PORT, keys::BAUD_DEFAULT)
    }));
    assert!(loaded
        .notices
        .iter()
        .any(|notice| notice.message == messages::serial_baud_message(baud)));
    assert!(loaded
        .notices
        .iter()
        .any(|notice| notice.message == messages::moza_opened_message(PORT)));
    let mut reference = MozaNewWheel::new();
    let expected = reference.prepare(PROBE_OPEN_NS).frames;
    assert_eq!(
        loaded
            .devices
            .captured_serial(0)
            .map(|frames| frames.to_vec()),
        Some(expected)
    );
    let mut devices = loaded.devices;
    let before = devices.captured_serial(0).unwrap().len();
    let _ = devices.tick(0, &Telemetry::new(), PROBE_OPEN_NS);
    assert!(devices.captured_serial(0).unwrap().len() > before);
    let released = devices.release(PROBE_OPEN_NS);
    assert!(released
        .iter()
        .any(|notice| notice.message == messages::serial_free_message(PORT)));
}

#[test]
fn moza_r5_without_a_port_stays_closed() {
    const PORT: &str = "/dev/ttyMOZA-R5";
    let hardware = names::name_for(names::HARDWARE, names::HARDWARE_MOZA_R5).expect("r5");
    let config = moza_wheel_config(PORT, keys::BAUD_DEFAULT, hardware);
    let mut probed = String::new();
    let missing = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| {
            probed = path.to_string();
            false
        },
    );
    assert_eq!(probed, PORT);
    assert!(missing.devices.is_empty());
    assert!(missing
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_MOZA_R5_INIT));
    assert!(missing
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_SERIAL_OPEN_ERROR));
    assert!(missing
        .notices
        .iter()
        .all(|notice| notice.message != messages::MSG_SERIAL_PORT_OPENED));
    assert!(missing
        .notices
        .iter()
        .all(|notice| notice.message != messages::MSG_MOZA_ARMED));
    assert!(missing
        .notices
        .iter()
        .all(|notice| notice.message != messages::moza_opened_message(PORT)));
    assert!(missing
        .notices
        .iter()
        .all(|notice| notice.message != messages::MSG_SHARE_HANDLE));
}

#[test]
fn moza_r5_writes_the_mask_every_tick() {
    const PORT: &str = "/dev/ttyMOZA-R5";
    const SAMPLE_RPM: u32 = 8_000;
    const SAMPLE_MAX: u32 = 8_000;
    const REPEATED_TICKS: usize = 2;
    let hardware = names::name_for(names::HARDWARE, names::HARDWARE_MOZA_R5).expect("r5");
    let config = moza_wheel_config(PORT, keys::BAUD_DEFAULT, hardware);
    let configured = serial_baud(keys::BAUD_DEFAULT);
    let floor = serial::moza_r9_open_baud(keys::BAUD_DEFAULT);
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |_path| true,
    );
    assert_eq!(loaded.devices.len(), 1);
    assert_ne!(configured, floor);
    let subtype = messages::serial_subtype_message(names::SUBTYPE_SERIAL_WHEEL);
    assert!(notice_before(
        &loaded.notices,
        &subtype,
        messages::MSG_MOZA_R5_INIT
    ));
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_MOZA_R5_INIT,
        messages::MSG_SERIAL_START
    ));
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_SERIAL_START,
        messages::MSG_SERIAL_PORT_OPENED
    ));
    assert!(loaded
        .notices
        .iter()
        .any(|notice| { notice.message == messages::serial_baud_message(configured) }));
    assert!(loaded
        .notices
        .iter()
        .all(|notice| notice.message != messages::serial_baud_message(floor)));
    assert!(loaded
        .devices
        .captured_serial(0)
        .is_some_and(|frames| frames.is_empty()));
    let report = serial::moza_r5_report(SAMPLE_RPM, SAMPLE_MAX);
    let mut frame = Telemetry::new();
    frame.set_rpms(SAMPLE_RPM);
    frame.set_maxrpm(SAMPLE_MAX);
    let mut devices = loaded.devices;
    let mut tick = Vec::new();
    for _ in 0..REPEATED_TICKS {
        tick = devices.tick(0, &frame, PROBE_OPEN_NS);
    }
    let frames = devices.captured_serial(0).expect("captured");
    assert_eq!(frames.len(), REPEATED_TICKS);
    assert!(frames
        .iter()
        .all(|written| written.as_slice() == report.bytes));
    let copied = messages::moza_r5_copy_message(serial::MOZA_R5_PACKET_LEN);
    let wrote = messages::moza_r5_write_message(&report.bytes, report.rpm, report.maxrpm);
    assert!(tick
        .iter()
        .any(|notice| notice.level == Level::Debug && notice.message == copied));
    assert!(tick
        .iter()
        .any(|notice| notice.level == Level::Trace && notice.message == wrote));
    let released = devices.release(PROBE_OPEN_NS);
    assert!(released
        .iter()
        .any(|notice| notice.message == messages::serial_free_message(PORT)));
    assert!(released.iter().all(|notice| notice.message != copied));
    assert!(released.iter().all(|notice| notice.message != wrote));
    assert!(devices.captured_serial(0).is_none());
}

#[test]
fn moza_r5_alias_opens_the_same_wheel() {
    const PORT: &str = "/dev/ttyMOZA-R3";
    const R5_ALIAS_INDEX: usize = 2;
    let alias = hardware_name(names::HARDWARE_MOZA_R5, R5_ALIAS_INDEX);
    let config = moza_wheel_config(PORT, keys::BAUD_DEFAULT, alias);
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |_path| true,
    );
    assert_eq!(loaded.devices.len(), 1);
    assert!(loaded
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_MOZA_R5_INIT));
}

#[test]
fn moza_ks_without_a_port_stays_closed() {
    const PORT: &str = "/dev/ttyMOZA-KS";
    let hardware = names::name_for(names::HARDWARE, names::HARDWARE_MOZA_KS_PRO).expect("ks");
    let config = moza_wheel_config(PORT, keys::BAUD_DEFAULT, hardware);
    let mut probed = String::new();
    let missing = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |path| {
            probed = path.to_string();
            false
        },
    );
    assert_eq!(probed, PORT);
    assert!(missing.devices.is_empty());
    assert!(missing
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_MOZA_NEW_INIT));
    assert!(missing
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_SERIAL_OPEN_ERROR));
    assert!(missing
        .notices
        .iter()
        .all(|notice| notice.message != messages::MSG_SERIAL_PORT_OPENED));
    assert!(missing
        .notices
        .iter()
        .all(|notice| notice.message != messages::MSG_MOZA_ARMED));
}

#[test]
fn moza_ks_writes_colors_and_the_mask() {
    const PORT: &str = "/dev/ttyMOZA-KS";
    const SAMPLE_RPM: u32 = 8_000;
    const SAMPLE_MAX: u32 = 8_000;
    const IDLE_RPM: u32 = 4_000;
    let hardware = names::name_for(names::HARDWARE, names::HARDWARE_MOZA_KS_PRO).expect("ks");
    let config = moza_wheel_config(PORT, keys::BAUD_DEFAULT, hardware);
    let configured = serial_baud(keys::BAUD_DEFAULT);
    let floor = serial::moza_r9_open_baud(keys::BAUD_DEFAULT);
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |_path| true,
    );
    assert_eq!(loaded.devices.len(), 1);
    assert_ne!(configured, floor);
    let subtype = messages::serial_subtype_message(names::SUBTYPE_SERIAL_WHEEL);
    assert!(notice_before(
        &loaded.notices,
        &subtype,
        messages::MSG_MOZA_NEW_INIT
    ));
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_MOZA_NEW_INIT,
        messages::MSG_SERIAL_START
    ));
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_SERIAL_START,
        messages::MSG_SERIAL_PORT_OPENED
    ));
    assert!(loaded
        .notices
        .iter()
        .any(|notice| { notice.message == messages::serial_baud_message(configured) }));
    assert!(loaded
        .notices
        .iter()
        .all(|notice| notice.message != messages::serial_baud_message(floor)));
    assert!(loaded
        .notices
        .iter()
        .all(|notice| notice.message != messages::MSG_MOZA_ARMED));
    let mut expected: Vec<Vec<u8>> = serial::moza_ks_init_colors()
        .into_iter()
        .map(|packet| packet.to_vec())
        .collect();
    assert_eq!(
        loaded
            .devices
            .captured_serial(0)
            .map(|frames| frames.to_vec()),
        Some(expected.clone())
    );
    let copied = messages::moza_r5_copy_message(serial::MOZA_KS_MASK_LEN);
    let mut devices = loaded.devices;
    let mut idle = Telemetry::new();
    idle.set_rpms(IDLE_RPM);
    idle.set_maxrpm(0);
    let skipped = devices.tick(0, &idle, PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_serial(0).map(|frames| frames.len()),
        Some(serial::MOZA_KS_INIT_PACKETS)
    );
    assert!(skipped.iter().all(|notice| notice.message != copied));
    let mut frame = Telemetry::new();
    frame.set_rpms(SAMPLE_RPM);
    frame.set_maxrpm(SAMPLE_MAX);
    let mut reference = serial::MozaKsWheel::new();
    let first = reference.tick(&frame).expect("first");
    push_ks_step(&mut expected, &first);
    let tick = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_serial(0).map(|frames| frames.to_vec()),
        Some(expected.clone())
    );
    let wrote = messages::moza_r5_write_message(&first.mask, first.rpm, first.maxrpm);
    assert!(tick
        .iter()
        .any(|notice| notice.level == Level::Debug && notice.message == copied));
    assert!(tick
        .iter()
        .any(|notice| notice.level == Level::Trace && notice.message == wrote));
    let second = reference.tick(&frame).expect("second");
    assert!(second.flag_colors.is_none());
    push_ks_step(&mut expected, &second);
    let _ = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_serial(0).map(|frames| frames.to_vec()),
        Some(expected.clone())
    );
    frame.set_player_flag(serial::MOZA_KS_FLAG_YELLOW);
    let yellow = reference.tick(&frame).expect("yellow");
    assert!(yellow.flag_colors.is_some());
    push_ks_step(&mut expected, &yellow);
    let _ = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_serial(0).map(|frames| frames.to_vec()),
        Some(expected)
    );
    let released = devices.release(PROBE_OPEN_NS);
    assert!(released
        .iter()
        .any(|notice| notice.message == messages::serial_free_message(PORT)));
    assert!(released.iter().all(|notice| notice.message != copied));
    assert!(devices.captured_serial(0).is_none());
}

fn push_ks_step(frames: &mut Vec<Vec<u8>>, step: &serial::MozaKsTick) {
    if let Some(colors) = step.flag_colors {
        for packet in colors {
            frames.push(packet.to_vec());
        }
    }
    frames.push(step.mask.to_vec());
}

#[test]
fn g29_writes_the_led_report_for_rpm() {
    const SAMPLE_RPM: u32 = 6_000;
    const SAMPLE_MAX: u32 = 7_000;
    const G29_FPS: i64 = 60;
    let config = g29_config(G29_FPS);
    let missing = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |_path| false,
    );
    assert!(missing.devices.is_empty());
    assert!(missing
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_G29_MISSING));
    assert!(missing.notices.iter().any(|notice| {
        notice.message == messages::usb_init_error_message(messages::ERROR_UNKNOWN)
    }));
    assert!(missing
        .notices
        .iter()
        .any(|notice| { notice.message == messages::could_not_initialize_message(CLASS_USB) }));
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| true,
        |_path| false,
    );
    assert_eq!(loaded.devices.len(), 1);
    assert!(loaded
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_G29_FOUND));
    let mut frame = Telemetry::new();
    frame.set_rpms(SAMPLE_RPM);
    frame.set_maxrpm(SAMPLE_MAX);
    let mut devices = loaded.devices;
    let tick = devices.tick(0, &frame, PROBE_OPEN_NS);
    let expected = usb::g29_report(SAMPLE_RPM, SAMPLE_MAX).to_vec();
    assert_eq!(
        devices.captured_reports(0).and_then(|frames| frames.last()),
        Some(&expected)
    );
    let rpm = i32::try_from(SAMPLE_RPM).unwrap_or(i32::MAX);
    assert!(tick
        .iter()
        .any(|notice| notice.message == messages::g29_write_message(&expected, rpm)));
    let released = devices.release(PROBE_OPEN_NS);
    let blank = usb::g29_report(G29_RELEASE_RPM, G29_RELEASE_RPM).to_vec();
    assert_eq!(
        devices.captured_reports(0).and_then(|frames| frames.last()),
        Some(&blank)
    );
    assert!(notice_has_level(
        &released,
        Level::Trace,
        messages::MSG_USB_DEVICE_FREE
    ));
    assert!(notice_has_level(
        &released,
        Level::Trace,
        messages::MSG_WHEEL_DEVICE_FREE
    ));
    assert!(notice_before(
        &released,
        messages::MSG_USB_DEVICE_FREE,
        messages::MSG_WHEEL_DEVICE_FREE
    ));
}

fn g29_config(fps: i64) -> CargopitConfig {
    wheel_config(fps, names::HARDWARE_LOGITECH_G29)
}

#[test]
fn c5_writes_the_led_report_for_rpm() {
    const SAMPLE_RPM: u32 = 6_000;
    const SAMPLE_MAX: u32 = 7_000;
    const SAMPLE_GEAR: u32 = 4;
    const SAMPLE_VELOCITY: u32 = 300;
    const C5_FPS: i64 = 60;
    let config = wheel_config(C5_FPS, names::HARDWARE_CAMMUS_C5);
    let missing = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |_path| false,
    );
    assert!(missing.devices.is_empty());
    assert!(missing
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_C5_MISSING));
    assert!(missing.notices.iter().any(|notice| {
        notice.message == messages::usb_init_error_message(messages::ERROR_UNKNOWN)
    }));
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| true,
        |_path| false,
    );
    assert_eq!(loaded.devices.len(), 1);
    assert!(loaded
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_C5_FOUND));
    let mut frame = Telemetry::new();
    frame.set_rpms(SAMPLE_RPM);
    frame.set_maxrpm(SAMPLE_MAX);
    frame.set_gear(SAMPLE_GEAR);
    frame.set_velocity(SAMPLE_VELOCITY);
    let mut devices = loaded.devices;
    let tick = devices.tick(0, &frame, PROBE_OPEN_NS);
    let expected = usb::c5_report(SAMPLE_RPM, SAMPLE_MAX, SAMPLE_GEAR, SAMPLE_VELOCITY).to_vec();
    assert_eq!(
        devices.captured_reports(0).and_then(|frames| frames.last()),
        Some(&expected)
    );
    assert!(tick.iter().any(|notice| {
        notice.message
            == messages::c5_write_message(
                &expected,
                telemetry_i32(SAMPLE_RPM),
                telemetry_i32(SAMPLE_VELOCITY),
                telemetry_i32(SAMPLE_GEAR),
            )
    }));
    let _ = devices.release(PROBE_OPEN_NS);
    let blank = usb::c5_report(
        C5_RELEASE_RPM,
        C5_RELEASE_RPM,
        C5_RELEASE_GEAR,
        C5_RELEASE_VELOCITY,
    )
    .to_vec();
    assert_eq!(
        devices.captured_reports(0).and_then(|frames| frames.last()),
        Some(&blank)
    );
}

#[test]
fn c12_writes_the_led_report_for_rpm() {
    const SAMPLE_RPM: u32 = 6_000;
    const SAMPLE_MAX: u32 = 7_000;
    const SAMPLE_GEAR: u32 = 4;
    const SAMPLE_VELOCITY: u32 = 300;
    const C12_FPS: i64 = 60;
    let config = wheel_config(C12_FPS, names::HARDWARE_CAMMUS_C12);
    let missing = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |_path| false,
    );
    assert!(missing.devices.is_empty());
    assert!(missing
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_C12_MISSING));
    assert!(missing.notices.iter().any(|notice| {
        notice.message == messages::usb_init_error_message(messages::ERROR_UNKNOWN)
    }));
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| true,
        |_path| false,
    );
    assert_eq!(loaded.devices.len(), 1);
    assert!(loaded
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_C12_FOUND));
    let mut frame = Telemetry::new();
    frame.set_rpms(SAMPLE_RPM);
    frame.set_maxrpm(SAMPLE_MAX);
    frame.set_gear(SAMPLE_GEAR);
    frame.set_velocity(SAMPLE_VELOCITY);
    let mut devices = loaded.devices;
    let tick = devices.tick(0, &frame, PROBE_OPEN_NS);
    let expected = usb::c12_report(SAMPLE_RPM, SAMPLE_MAX, SAMPLE_GEAR, SAMPLE_VELOCITY).to_vec();
    assert_eq!(
        devices.captured_reports(0).and_then(|frames| frames.last()),
        Some(&expected)
    );
    assert!(tick.iter().any(|notice| {
        notice.message
            == messages::c12_write_message(
                &expected,
                telemetry_i32(SAMPLE_RPM),
                telemetry_i32(SAMPLE_VELOCITY),
                telemetry_i32(SAMPLE_GEAR),
            )
    }));
    let before = devices.captured_reports(0).map(|frames| frames.len());
    let _ = devices.release(PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_reports(0).map(|frames| frames.len()),
        before
    );
    assert_eq!(
        devices.captured_reports(0).and_then(|frames| frames.last()),
        Some(&expected)
    );
}

#[test]
fn c12_lua_writes_shift_light_packets() {
    const C12_FPS: i64 = 60;
    let path = std::env::temp_dir().join("cargopit-c12-leds.lua");
    let source = format!(
        "set_led_to_color({}, RED)\nset_led_to_color({}, BLUE)\n",
        usb::C12_LED_FIRST + usb::C12_LED_NUMBER_OFFSET,
        usb::C12_LED_TOTAL,
    );
    let _script = TempScript::write(&path, &source);
    let config = wheel_with_config(C12_FPS, names::HARDWARE_CAMMUS_C12, &path);
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| true,
        |_path| false,
    );
    assert_eq!(loaded.devices.len(), 1);
    assert!(loaded
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_C12_FOUND));
    assert!(loaded
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_C12_LUA));
    let shown = path.display().to_string();
    assert!(loaded
        .setup_notices
        .iter()
        .any(|notice| notice.message == messages::tach_config_load_message(&shown)));
    let mut devices = loaded.devices;
    let tick = devices.tick(0, &Telemetry::new(), PROBE_OPEN_NS);
    let reports = devices.captured_reports(0).expect("captured");
    assert_eq!(reports.len(), usb::c12_led_reports(&[]).len());
    let first_led =
        u8::try_from(usb::C12_LED_FIRST + usb::C12_LED_NUMBER_OFFSET).unwrap_or(u8::MAX);
    assert_eq!(reports[0][usb::C12_BYTE_LED], first_led);
    assert_eq!(reports[0][usb::C12_BYTE_RED], u8::MAX);
    assert_eq!(reports[0][usb::C12_BYTE_GREEN], 0);
    assert_eq!(reports[0][usb::C12_BYTE_BLUE], 0);
    let last = reports.last().expect("last led");
    assert_eq!(
        last[usb::C12_BYTE_LED],
        u8::try_from(usb::C12_LED_TOTAL).unwrap_or(u8::MAX)
    );
    assert_eq!(last[usb::C12_BYTE_BLUE], u8::MAX);
    assert_eq!(last[usb::C12_BYTE_RED], 0);
    assert!(tick
        .iter()
        .any(|notice| notice.message == messages::c12_led_message(&reports[0])));
    assert_eq!(
        messages::c12_led_message(&reports[0]),
        "writing bytes xfaxfbx02x10xffx00x00 from red 255 green 0 blue 0"
    );
    let before = reports.len();
    let released = devices.release(PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_reports(0).map(|frames| frames.len()),
        Some(before)
    );
    assert!(notice_before(
        &released,
        messages::MSG_USB_DEVICE_FREE,
        messages::MSG_WHEEL_DEVICE_FREE
    ));
    assert!(notice_before(
        &released,
        messages::MSG_WHEEL_DEVICE_FREE,
        messages::MSG_C12_LUA_CLOSE
    ));
    assert!(released
        .iter()
        .any(|notice| notice.message == messages::MSG_C12_LUA_CLOSE));
}

#[test]
fn c12_lua_failure_is_not_scheduled() {
    const C12_FPS: i64 = 60;
    let path = std::env::temp_dir().join("cargopit-c12-missing.lua");
    let _ = std::fs::remove_file(&path);
    let config = wheel_with_config(C12_FPS, names::HARDWARE_CAMMUS_C12, &path);
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| true,
        |_path| false,
    );
    assert!(loaded.devices.is_empty());
    assert!(loaded
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_C12_FOUND));
    assert!(loaded
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_C12_LUA));
    assert!(loaded
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_C12_LUA_ISSUE));
    assert!(loaded.notices.iter().any(|notice| {
        notice.message == messages::usb_init_error_message(messages::USB_INIT_LUA_FAILED)
    }));
    assert!(loaded
        .notices
        .iter()
        .any(|notice| notice.message == messages::could_not_initialize_message(CLASS_USB)));
}

#[test]
fn gt_neo_without_config_does_not_open() {
    const GT_FPS: i64 = 60;
    let config = wheel_config(GT_FPS, names::HARDWARE_SIMAGIC_GT_NEO);
    let missing = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| panic!("hid open"),
        |_path| false,
    );
    assert!(missing.devices.is_empty());
    assert!(missing
        .setup_notices
        .iter()
        .any(|notice| notice.message == messages::MSG_TACH_CONFIG_NONE));
    assert!(notice_has(&missing.notices, messages::MSG_GT_ATTEMPT));
    assert!(notice_has(&missing.notices, messages::MSG_GT_NEEDS_CONFIG));
    assert!(notice_has(
        &missing.notices,
        &messages::usb_init_error_message(messages::USB_INIT_LUA_FAILED)
    ));
    assert!(notice_has(
        &missing.notices,
        &messages::could_not_initialize_message(CLASS_USB)
    ));
    assert!(notice_absent(&missing.notices, messages::MSG_GT_INIT));
    assert!(notice_absent(&missing.notices, messages::MSG_GT_FOUND));
    assert!(notice_absent(&missing.notices, messages::MSG_GT_LUA));
    let mut named = wheel_config(GT_FPS, names::HARDWARE_SIMAGIC_GT_NEO);
    named.profiles[0].devices[0].set_str(keys::KEY_CONFIG, keys::CONFIG_VALUE_NONE);
    let named = open_profile_ports(
        &named,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| panic!("hid open"),
        |_path| false,
    );
    assert!(named.devices.is_empty());
    assert!(named
        .setup_notices
        .iter()
        .all(|notice| notice.message != messages::MSG_TACH_CONFIG_NONE));
    assert!(notice_has(&named.notices, messages::MSG_GT_NEEDS_CONFIG));
    assert!(notice_absent(&named.notices, messages::MSG_GT_INIT));
}

#[test]
fn gt_neo_missing_wheel_is_not_scheduled() {
    const GT_FPS: i64 = 60;
    let path = std::env::temp_dir().join("cargopit-gt-neo-absent.lua");
    let config = wheel_with_config(GT_FPS, names::HARDWARE_SIMAGIC_GT_NEO, &path);
    let missing = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| false,
        |_path| false,
    );
    assert!(missing.devices.is_empty());
    assert!(notice_has(&missing.notices, messages::MSG_GT_INIT));
    assert!(notice_has(&missing.notices, messages::MSG_GT_MISSING));
    assert!(notice_has(
        &missing.notices,
        &messages::usb_init_error_message(messages::ERROR_UNKNOWN)
    ));
    assert!(notice_absent(&missing.notices, messages::MSG_GT_LUA));
    assert!(notice_absent(&missing.notices, messages::MSG_C12_LUA_ISSUE));
    assert!(notice_absent(&missing.notices, messages::MSG_GT_FOUND));
}

#[test]
fn gt_neo_lua_sends_feature_reports() {
    const GT_FPS: i64 = 60;
    const FIRST_LED_RED: usize = 0;
    let path = std::env::temp_dir().join("cargopit-gt-neo-leds.lua");
    let source = format!("set_led_to_color({}, RED)\n", usb::GT_NEO_LUA_FIRST);
    let _script = TempScript::write(&path, &source);
    let config = wheel_with_config(GT_FPS, names::HARDWARE_SIMAGIC_GT_NEO, &path);
    let mut opened_gt = false;
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |vendor, product| {
            opened_gt = vendor == usb::GT_NEO_VID && product == usb::GT_NEO_PID;
            opened_gt
        },
        |_path| false,
    );
    assert!(opened_gt);
    assert_eq!(loaded.devices.len(), 1);
    assert!(notice_has(&loaded.notices, messages::MSG_GT_FOUND));
    assert!(notice_has(&loaded.notices, messages::MSG_GT_LUA));
    let shown = path.display().to_string();
    assert!(loaded
        .setup_notices
        .iter()
        .any(|notice| notice.message == messages::tach_config_load_message(&shown)));
    let mut colors = vec![0u8; usb::gt_neo_color_len()];
    colors[FIRST_LED_RED] = u8::MAX;
    let expected: Vec<Vec<u8>> = usb::gt_neo_reports(&colors)
        .into_iter()
        .map(|report| report.to_vec())
        .collect();
    let mut devices = loaded.devices;
    let _tick = devices.tick(0, &Telemetry::new(), PROBE_OPEN_NS);
    assert_eq!(devices.captured_reports(0), Some(expected.as_slice()));
    let before = expected.len();
    let released = devices.release(PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_reports(0).map(|frames| frames.len()),
        Some(before)
    );
    assert!(notice_absent(&released, messages::MSG_C12_LUA_CLOSE));
}

#[test]
fn gt_neo_lua_failure_is_not_scheduled() {
    const GT_FPS: i64 = 60;
    let path = std::env::temp_dir().join("cargopit-gt-neo-missing.lua");
    let _ = std::fs::remove_file(&path);
    let config = wheel_with_config(GT_FPS, names::HARDWARE_SIMAGIC_GT_NEO, &path);
    let loaded = open_profile_ports(
        &config,
        0,
        false,
        PLAY_USES_PULSES,
        PROBE_OPEN_NS,
        |_vendor, _product| true,
        |_path| false,
    );
    assert!(loaded.devices.is_empty());
    assert!(notice_has(&loaded.notices, messages::MSG_GT_FOUND));
    assert!(notice_has(&loaded.notices, messages::MSG_GT_LUA));
    assert!(notice_has(&loaded.notices, messages::MSG_C12_LUA_ISSUE));
    assert!(notice_has(
        &loaded.notices,
        &messages::usb_init_error_message(messages::USB_INIT_LUA_FAILED)
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::could_not_initialize_message(CLASS_USB)
    ));
}

#[test]
fn csl_missing_pedal_is_not_scheduled() {
    let config = csl_config();
    let missing = open_csl(&config, true, |_pattern| CSL_PROBE_MISSING);
    assert!(missing.devices.is_empty());
    assert!(notice_has(&missing.notices, messages::MSG_CSL_INIT));
    assert!(notice_has(&missing.notices, messages::MSG_CSL_MISSING));
    assert!(notice_has(
        &missing.notices,
        &messages::usb_init_error_message(messages::ERROR_UNKNOWN)
    ));
    assert!(notice_absent(&missing.notices, messages::MSG_CSL_FOUND));
    let permission = open_csl(&config, true, |_pattern| CSL_PROBE_PERMISSION);
    assert!(permission.devices.is_empty());
    assert!(notice_has(
        &permission.notices,
        messages::MSG_CSL_PERMISSION
    ));
    assert!(notice_has(
        &permission.notices,
        &messages::usb_init_error_message(messages::USB_INIT_CSL_PERMISSION)
    ));
    let unreadable = open_csl(&config, true, |_pattern| CSL_PROBE_OPEN_FAILED);
    assert!(unreadable.devices.is_empty());
    assert!(notice_has(&unreadable.notices, messages::MSG_CSL_OPEN));
    assert!(notice_has(
        &unreadable.notices,
        &messages::usb_init_error_message(messages::ERROR_UNKNOWN)
    ));
}

#[test]
fn csl_slip_writes_rumble_when_the_effect_changes() {
    const CSL_SPEED: u32 = 80;
    const CSL_Y_VELOCITY: f64 = 1.0;
    const CSL_GAS: f64 = 0.2;
    const CSL_GAS_OFF: f64 = 0.0;
    const CSL_SLIP: f64 = -0.4;
    const CSL_SLIP_MORE: f64 = -0.8;
    const WHEEL_FRONT_LEFT: usize = 0;
    let config = csl_config();
    let mut pattern = String::new();
    let loaded = open_csl(&config, true, |seen| {
        pattern = seen.to_string();
        CSL_PROBE_CAPTURED
    });
    assert_eq!(pattern, usb::CSL_SYSFS_GLOB);
    assert_eq!(loaded.devices.len(), 1);
    assert!(notice_before(
        &loaded.notices,
        &messages::haptic_effect_message(messages::VIBRATION_SLIP),
        messages::MSG_INIT_USB
    ));
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_INIT_USB,
        messages::MSG_CSL_FOUND
    ));
    assert!(notice_has(&loaded.notices, messages::MSG_CSL_ATTEMPT));
    assert!(notice_has(&loaded.notices, messages::MSG_CSL_INIT));
    let slip = usb::csl_rumble_text(VibrationEffect::TyreSlip, CSL_GAS);
    let idle = usb::csl_rumble_text(VibrationEffect::TyreSlip, CSL_GAS_OFF);
    let slip_bytes = slip.into_bytes();
    let idle_bytes = idle.into_bytes();
    let mut devices = loaded.devices;
    let frame = csl_frame(
        CSL_SPEED,
        CSL_Y_VELOCITY,
        CSL_GAS,
        WHEEL_FRONT_LEFT,
        CSL_SLIP,
    );
    let tick = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_sysfs(0).and_then(|frames| frames.last()),
        Some(&slip_bytes)
    );
    assert!(notice_has(
        &tick,
        &messages::slip_is_message(CSL_SLIP.abs())
    ));
    let once = devices.captured_sysfs(0).map(|frames| frames.len());
    let held = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert_eq!(devices.captured_sysfs(0).map(|frames| frames.len()), once);
    assert!(notice_has(
        &held,
        &messages::slip_is_message(CSL_SLIP.abs())
    ));
    let stronger = csl_frame(
        CSL_SPEED,
        CSL_Y_VELOCITY,
        CSL_GAS,
        WHEEL_FRONT_LEFT,
        CSL_SLIP_MORE,
    );
    let _ = devices.tick(0, &stronger, PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_sysfs(0).map(|frames| frames.len()),
        once.map(|count| count.saturating_add(1))
    );
    let coast = csl_frame(
        CSL_SPEED,
        CSL_Y_VELOCITY,
        CSL_GAS_OFF,
        WHEEL_FRONT_LEFT,
        CSL_SLIP,
    );
    let _ = devices.tick(0, &coast, PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_sysfs(0).and_then(|frames| frames.last()),
        Some(&idle_bytes)
    );
    let before = devices.captured_sysfs(0).map(|frames| frames.len());
    let _ = devices.release(PROBE_OPEN_NS);
    assert_eq!(devices.captured_sysfs(0).map(|frames| frames.len()), before);
}

#[test]
fn csl_without_haptic_support_opens_and_stays_quiet() {
    const CSL_SPEED: u32 = 80;
    const CSL_Y_VELOCITY: f64 = 1.0;
    const CSL_GAS: f64 = 0.2;
    const CSL_SLIP: f64 = -0.4;
    const WHEEL_FRONT_LEFT: usize = 0;
    let config = csl_config();
    let loaded = open_csl(&config, false, |_pattern| CSL_PROBE_CAPTURED);
    assert_eq!(loaded.devices.len(), 1);
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_USB_NO_HAPTICS,
        messages::MSG_INIT_USB
    ));
    assert!(notice_has(&loaded.notices, messages::MSG_CSL_FOUND));
    assert!(notice_absent(
        &loaded.notices,
        &messages::haptic_effect_message(messages::VIBRATION_SLIP)
    ));
    let mut devices = loaded.devices;
    let frame = csl_frame(
        CSL_SPEED,
        CSL_Y_VELOCITY,
        CSL_GAS,
        WHEEL_FRONT_LEFT,
        CSL_SLIP,
    );
    let _ = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_sysfs(0).map(|frames| frames.len()),
        Some(0)
    );
}

#[test]
fn p1000_missing_pedal_is_not_scheduled() {
    let config = p1000_config();
    let mut seen = (0u16, 0u16);
    let missing = open_probed_hid(&config, true, |vendor, product| {
        seen = (vendor, product);
        false
    });
    assert_eq!(seen, (usb::P1000_VID, usb::P1000_PID));
    assert!(missing.devices.is_empty());
    assert!(notice_has(
        &missing.notices,
        &messages::p1000_init_message()
    ));
    assert!(notice_has(
        &missing.notices,
        &messages::p1000_missing_message()
    ));
    assert!(notice_has(
        &missing.notices,
        &messages::usb_init_error_message(messages::ERROR_UNKNOWN)
    ));
    assert!(notice_has(
        &missing.notices,
        &messages::could_not_initialize_message(CLASS_USB)
    ));
    assert!(notice_absent(
        &missing.notices,
        &messages::p1000_found_message()
    ));
    assert!(notice_absent(
        &missing.notices,
        &messages::p1000_sent_message(p1000_nbytes())
    ));
}

#[test]
fn p1000_slip_sends_feature_reports_when_play_changes() {
    const P1000_SPEED: u32 = 80;
    const P1000_Y_VELOCITY: f64 = 1.0;
    const P1000_GAS: f64 = 0.2;
    const P1000_GAS_OFF: f64 = 0.0;
    const P1000_SLIP: f64 = -0.4;
    const P1000_SLIP_MORE: f64 = -0.8;
    const WHEEL_FRONT_LEFT: usize = 0;
    let config = p1000_config();
    let loaded = open_probed_hid(&config, true, |vendor, product| {
        vendor == usb::P1000_VID && product == usb::P1000_PID
    });
    assert_eq!(loaded.devices.len(), 1);
    assert!(notice_before(
        &loaded.notices,
        &messages::haptic_effect_message(messages::VIBRATION_SLIP),
        messages::MSG_INIT_USB
    ));
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_INIT_USB,
        &messages::p1000_found_message()
    ));
    assert!(notice_has(&loaded.notices, &messages::p1000_init_message()));
    assert!(notice_has(
        &loaded.notices,
        &messages::p1000_sent_message(p1000_nbytes())
    ));
    let init = usb::p1000_init_report();
    assert!(notice_has(
        &loaded.notices,
        &messages::p1000_bytes_message(&init)
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::p1000_init_result_message(usb::P1000_REPORT_OK)
    ));
    assert!(notice_absent(
        &loaded.notices,
        &messages::p1000_problem_message()
    ));
    let mut devices = loaded.devices;
    assert_eq!(
        devices
            .captured_reports(0)
            .and_then(|frames| frames.first()),
        Some(&init.to_vec())
    );
    let active = usb::p1000_reports(VibrationEffect::TyreSlip, P1000_GAS);
    let frame = csl_frame(
        P1000_SPEED,
        P1000_Y_VELOCITY,
        P1000_GAS,
        WHEEL_FRONT_LEFT,
        P1000_SLIP,
    );
    let tick = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert!(notice_before(
        &tick,
        &messages::slip_is_message(P1000_SLIP.abs()),
        &messages::p1000_sent_message(p1000_nbytes())
    ));
    assert!(notice_has(
        &tick,
        &messages::p1000_bytes_message(active.first().expect("slip report"))
    ));
    const INIT_REPORTS: usize = 1;
    let after_slip = devices.captured_reports(0).map(|frames| frames.len());
    assert_eq!(after_slip, Some(INIT_REPORTS.saturating_add(active.len())));
    let expected_active = active.first().expect("slip report").to_vec();
    assert_eq!(
        devices.captured_reports(0).and_then(|frames| frames.last()),
        Some(&expected_active)
    );
    let _ = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_reports(0).map(|frames| frames.len()),
        after_slip
    );
    let stronger = csl_frame(
        P1000_SPEED,
        P1000_Y_VELOCITY,
        P1000_GAS,
        WHEEL_FRONT_LEFT,
        P1000_SLIP_MORE,
    );
    let _ = devices.tick(0, &stronger, PROBE_OPEN_NS);
    let after_stronger = after_slip.map(|count| count.saturating_add(active.len()));
    assert_eq!(
        devices.captured_reports(0).map(|frames| frames.len()),
        after_stronger
    );
    let coast = csl_frame(
        P1000_SPEED,
        P1000_Y_VELOCITY,
        P1000_GAS_OFF,
        WHEEL_FRONT_LEFT,
        P1000_SLIP,
    );
    let idle = usb::p1000_reports(VibrationEffect::TyreSlip, P1000_GAS_OFF);
    const IDLE_PAIR: usize = 2;
    assert_eq!(idle.len(), IDLE_PAIR);
    let _ = devices.tick(0, &coast, PROBE_OPEN_NS);
    let expected_len = after_stronger.unwrap_or(0).saturating_add(idle.len());
    let (before, idle_matches) = {
        let frames = devices.captured_reports(0).expect("captured");
        let tail = frames.len().saturating_sub(idle.len());
        let lock = frames.get(tail).map(Vec::as_slice) == Some(idle[0].as_slice());
        let slip =
            frames.get(tail.saturating_add(1)).map(Vec::as_slice) == Some(idle[1].as_slice());
        let matches = lock && slip;
        (frames.len(), matches)
    };
    assert_eq!(before, expected_len);
    assert!(idle_matches);
    let _ = devices.release(PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_reports(0).map(|frames| frames.len()),
        Some(before)
    );
}

#[test]
fn p1000_without_haptic_support_sends_init_and_stays_quiet() {
    const P1000_SPEED: u32 = 80;
    const P1000_Y_VELOCITY: f64 = 1.0;
    const P1000_GAS: f64 = 0.2;
    const P1000_SLIP: f64 = -0.4;
    const WHEEL_FRONT_LEFT: usize = 0;
    const INIT_ONLY: usize = 1;
    let config = p1000_config();
    let loaded = open_probed_hid(&config, false, |vendor, product| {
        vendor == usb::P1000_VID && product == usb::P1000_PID
    });
    assert_eq!(loaded.devices.len(), 1);
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_USB_NO_HAPTICS,
        messages::MSG_INIT_USB
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::p1000_found_message()
    ));
    assert!(notice_absent(
        &loaded.notices,
        &messages::haptic_effect_message(messages::VIBRATION_SLIP)
    ));
    let mut devices = loaded.devices;
    assert_eq!(
        devices.captured_reports(0).map(|frames| frames.len()),
        Some(INIT_ONLY)
    );
    let frame = csl_frame(
        P1000_SPEED,
        P1000_Y_VELOCITY,
        P1000_GAS,
        WHEEL_FRONT_LEFT,
        P1000_SLIP,
    );
    let _ = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_reports(0).map(|frames| frames.len()),
        Some(INIT_ONLY)
    );
}

#[test]
fn simnet_missing_pedal_is_not_scheduled() {
    let config = simnet_config();
    let mut seen = (0u16, 0u16);
    let missing = open_probed_hid(&config, true, |vendor, product| {
        seen = (vendor, product);
        false
    });
    assert_eq!(seen, (usb::SIMNET_VID, usb::SIMNET_PID));
    assert!(missing.devices.is_empty());
    assert!(notice_has(&missing.notices, messages::MSG_SIMNET_INIT));
    assert!(notice_has(&missing.notices, messages::MSG_SIMNET_MISSING));
    assert!(notice_has(
        &missing.notices,
        &messages::usb_init_error_message(messages::ERROR_UNKNOWN)
    ));
    assert!(notice_has(
        &missing.notices,
        &messages::could_not_initialize_message(CLASS_USB)
    ));
    assert!(notice_absent(
        &missing.notices,
        &messages::simnet_found_message(messages::SIMNET_CAPTURED_HANDLE)
    ));
}

#[test]
fn simnet_slip_writes_when_play_changes() {
    const SIMNET_SPEED: u32 = 80;
    const SIMNET_Y_VELOCITY: f64 = 1.0;
    const SIMNET_GAS: f64 = 0.2;
    const SIMNET_GAS_OFF: f64 = 0.0;
    const SIMNET_SLIP: f64 = -0.4;
    const SIMNET_SLIP_MORE: f64 = -0.8;
    const WHEEL_FRONT_LEFT: usize = 0;
    const SIMNET_MOTOR: u32 = 1;
    const SIMNET_FREQUENCY: u32 = 40;
    const SIMNET_AMPLITUDE: u32 = 100;
    let config = simnet_config();
    let loaded = open_probed_hid(&config, true, |vendor, product| {
        vendor == usb::SIMNET_VID && product == usb::SIMNET_PID
    });
    assert_eq!(loaded.devices.len(), 1);
    assert!(notice_before(
        &loaded.notices,
        &messages::haptic_effect_message(messages::VIBRATION_SLIP),
        messages::MSG_INIT_USB
    ));
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_INIT_USB,
        &messages::simnet_found_message(messages::SIMNET_CAPTURED_HANDLE)
    ));
    assert!(notice_has(&loaded.notices, messages::MSG_SIMNET_INIT));
    assert!(notice_absent(&loaded.notices, messages::MSG_SIMNET_MISSING));
    let active = usb::simnet_report(SIMNET_MOTOR, SIMNET_FREQUENCY, SIMNET_AMPLITUDE, true);
    let idle = usb::simnet_report(SIMNET_MOTOR, SIMNET_FREQUENCY, SIMNET_AMPLITUDE, false);
    let mut devices = loaded.devices;
    assert_eq!(
        devices.captured_reports(0).map(|frames| frames.len()),
        Some(0)
    );
    let frame = csl_frame(
        SIMNET_SPEED,
        SIMNET_Y_VELOCITY,
        SIMNET_GAS,
        WHEEL_FRONT_LEFT,
        SIMNET_SLIP,
    );
    let tick = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert!(notice_before(
        &tick,
        &messages::slip_is_message(SIMNET_SLIP.abs()),
        &messages::simnet_write_message(&active)
    ));
    assert_eq!(
        devices.captured_reports(0).and_then(|frames| frames.last()),
        Some(&active.to_vec())
    );
    let once = devices.captured_reports(0).map(|frames| frames.len());
    let held = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert_eq!(devices.captured_reports(0).map(|frames| frames.len()), once);
    assert!(notice_has(
        &held,
        &messages::slip_is_message(SIMNET_SLIP.abs())
    ));
    let stronger = csl_frame(
        SIMNET_SPEED,
        SIMNET_Y_VELOCITY,
        SIMNET_GAS,
        WHEEL_FRONT_LEFT,
        SIMNET_SLIP_MORE,
    );
    let _ = devices.tick(0, &stronger, PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_reports(0).map(|frames| frames.len()),
        once.map(|count| count.saturating_add(1))
    );
    assert_eq!(
        devices.captured_reports(0).and_then(|frames| frames.last()),
        Some(&active.to_vec())
    );
    let coast = csl_frame(
        SIMNET_SPEED,
        SIMNET_Y_VELOCITY,
        SIMNET_GAS_OFF,
        WHEEL_FRONT_LEFT,
        SIMNET_SLIP,
    );
    let _ = devices.tick(0, &coast, PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_reports(0).and_then(|frames| frames.last()),
        Some(&idle.to_vec())
    );
    let before = devices.captured_reports(0).map(|frames| frames.len());
    let _ = devices.release(PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_reports(0).map(|frames| frames.len()),
        before
    );
}

#[test]
fn simnet_without_haptic_support_opens_and_stays_quiet() {
    const SIMNET_SPEED: u32 = 80;
    const SIMNET_Y_VELOCITY: f64 = 1.0;
    const SIMNET_GAS: f64 = 0.2;
    const SIMNET_SLIP: f64 = -0.4;
    const WHEEL_FRONT_LEFT: usize = 0;
    let config = simnet_config();
    let loaded = open_probed_hid(&config, false, |vendor, product| {
        vendor == usb::SIMNET_VID && product == usb::SIMNET_PID
    });
    assert_eq!(loaded.devices.len(), 1);
    assert!(notice_before(
        &loaded.notices,
        messages::MSG_USB_NO_HAPTICS,
        messages::MSG_INIT_USB
    ));
    assert!(notice_has(
        &loaded.notices,
        &messages::simnet_found_message(messages::SIMNET_CAPTURED_HANDLE)
    ));
    assert!(notice_absent(
        &loaded.notices,
        &messages::haptic_effect_message(messages::VIBRATION_SLIP)
    ));
    let mut devices = loaded.devices;
    let frame = csl_frame(
        SIMNET_SPEED,
        SIMNET_Y_VELOCITY,
        SIMNET_GAS,
        WHEEL_FRONT_LEFT,
        SIMNET_SLIP,
    );
    let _ = devices.tick(0, &frame, PROBE_OPEN_NS);
    assert_eq!(
        devices.captured_reports(0).map(|frames| frames.len()),
        Some(0)
    );
}

fn simnet_config() -> CargopitConfig {
    const SIMNET_FPS: i64 = 60;
    const SIMNET_MOTOR: i64 = 1;
    const SIMNET_FREQUENCY: i64 = 40;
    const SIMNET_AMPLITUDE: i64 = 100;
    let mut config = haptic_wheel_config(SIMNET_FPS, names::HARDWARE_SIMNET);
    let device = &mut config.profiles[0].devices[0];
    device.set_int(keys::KEY_MOTORS, SIMNET_MOTOR);
    device.set_int(keys::KEY_FREQUENCY, SIMNET_FREQUENCY);
    device.set_int(keys::KEY_AMPLITUDE, SIMNET_AMPLITUDE);
    config
}

fn p1000_nbytes() -> i32 {
    i32::try_from(usb::P1000_LEN).unwrap_or(i32::MAX)
}

fn p1000_config() -> CargopitConfig {
    const P1000_FPS: i64 = 60;
    haptic_wheel_config(P1000_FPS, names::HARDWARE_SIMAGIC_P1000)
}

fn open_probed_hid(
    config: &CargopitConfig,
    supports_haptics: bool,
    mut hid: impl FnMut(u16, u16) -> bool,
) -> ProfileLoad {
    open_profile_with(
        config,
        0,
        false,
        PLAY_USES_PULSES,
        supports_haptics,
        None,
        PortMode::Probe {
            hid: &mut hid,
            serial: &mut |_path| false,
            sysfs: None,
            now_ns: PROBE_OPEN_NS,
            led_reply: None,
        },
    )
}

fn csl_config() -> CargopitConfig {
    const CSL_FPS: i64 = 60;
    haptic_wheel_config(CSL_FPS, names::HARDWARE_CSL_ELITE)
}

fn haptic_wheel_config(fps: i64, hardware: i32) -> CargopitConfig {
    let mut config = wheel_config(fps, hardware);
    let effect = names::name_for(names::EFFECTS, names::EFFECT_TYRE_SLIP).expect("slip name");
    config.profiles[0].devices[0].set_str(keys::KEY_EFFECT, effect);
    config
}

fn csl_frame(speed: u32, y_velocity: f64, gas: f64, wheel: usize, slip: f64) -> Telemetry {
    let mut frame = Telemetry::new();
    frame.set_velocity(speed);
    frame.set_y_velocity(y_velocity);
    frame.set_gas(gas);
    frame.set_tyre_slip(wheel, slip);
    frame
}

fn open_csl(
    config: &CargopitConfig,
    supports_haptics: bool,
    mut sysfs: impl FnMut(&str) -> i32,
) -> ProfileLoad {
    open_profile_with(
        config,
        0,
        false,
        PLAY_USES_PULSES,
        supports_haptics,
        None,
        PortMode::Probe {
            hid: &mut |_vendor, _product| panic!("hid open"),
            serial: &mut |_path| false,
            sysfs: Some(&mut sysfs),
            now_ns: PROBE_OPEN_NS,
            led_reply: None,
        },
    )
}

fn notice_before(notices: &[InitNotice], earlier: &str, later: &str) -> bool {
    let Some(first) = notices.iter().position(|notice| notice.message == earlier) else {
        return false;
    };
    let Some(second) = notices.iter().position(|notice| notice.message == later) else {
        return false;
    };
    first < second
}

fn notice_has(notices: &[InitNotice], message: &str) -> bool {
    notices.iter().any(|notice| notice.message == message)
}

fn notice_has_level(notices: &[InitNotice], level: Level, message: &str) -> bool {
    notices
        .iter()
        .any(|notice| notice.level == level && notice.message == message)
}

fn notice_absent(notices: &[InitNotice], message: &str) -> bool {
    notices.iter().all(|notice| notice.message != message)
}

fn wheel_with_config(fps: i64, hardware: i32, config_path: &Path) -> CargopitConfig {
    let mut config = wheel_config(fps, hardware);
    let shown = config_path.display().to_string();
    config.profiles[0].devices[0].set_str(keys::KEY_CONFIG, &shown);
    config
}

struct TempScript {
    path: PathBuf,
}

impl TempScript {
    fn write(path: &Path, source: &str) -> Self {
        std::fs::write(path, source).expect("lua script");
        Self {
            path: path.to_path_buf(),
        }
    }
}

impl Drop for TempScript {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn wheel_config(fps: i64, hardware: i32) -> CargopitConfig {
    let mut device = DeviceEntry::new();
    device.set_str(keys::KEY_DEVICE, keys::CLASS_USB);
    device.set_str(keys::KEY_TYPE, keys::TYPE_WHEEL);
    let subtype = names::name_for(names::HARDWARE, hardware).expect("wheel name");
    device.set_str(keys::KEY_SUBTYPE, subtype);
    device.set_bool(keys::KEY_ENABLED, true);
    device.set_int(keys::KEY_FPS, fps);
    CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![device],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    }
}

const SOUND_SINK: &str = "alsa_output.usb-test.analog-stereo";
const SOUND_FPS: i64 = 60;
const SOUND_VOLUME: i64 = 40;
const SOUND_OTHER_VOLUME: i64 = 80;
const SOUND_CHANNELS: i64 = 2;
const SOUND_FREQUENCY: i64 = 50;
const SOUND_DURATION_S: f64 = 0.1;
const SOUND_NOISE: i64 = 0;

fn sound_entry(effect: &str, tyre: Option<&str>) -> DeviceEntry {
    let mut device = DeviceEntry::new();
    device.set_str(keys::KEY_DEVICE, keys::CLASS_SOUND);
    device.set_str(keys::KEY_EFFECT, effect);
    if let Some(tyre) = tyre {
        device.set_str(keys::KEY_TYRE, tyre);
    }
    device.set_str(keys::KEY_DEVID, SOUND_SINK);
    device.set_int(keys::KEY_FPS, SOUND_FPS);
    device.set_bool(keys::KEY_ENABLED, true);
    device.set_int(keys::KEY_STREAM_VOLUME, SOUND_VOLUME);
    device.set_int(keys::KEY_VOLUME, SOUND_OTHER_VOLUME);
    device.set_int(keys::KEY_CHANNELS, SOUND_CHANNELS);
    device.set_int(keys::KEY_PAN, sound_host::SOUND_PAN_ALL);
    device.set_int(keys::KEY_FREQUENCY, SOUND_FREQUENCY);
    device.set_int(keys::KEY_NOISE, SOUND_NOISE);
    device.set_float(keys::KEY_DURATION, SOUND_DURATION_S);
    device
}

fn sound_profile(device: DeviceEntry) -> CargopitConfig {
    CargopitConfig {
        profiles: vec![SimProfile {
            devices: vec![device],
            ..SimProfile::default()
        }],
        extra: Vec::new(),
    }
}

fn stereo_all_mask() -> u32 {
    const CHANNEL_BIT: u32 = 1;
    let channels = u32::try_from(SOUND_CHANNELS).unwrap_or(0);
    (CHANNEL_BIT << channels) - CHANNEL_BIT
}

#[test]
fn sound_devices_log_the_c_init_sequence() {
    let gear = open_profile_at(
        &sound_profile(sound_entry("Gear", None)),
        0,
        false,
        PROBE_OPEN_NS,
        false,
        None,
    );
    assert_eq!(gear.devices.len(), 1);
    assert_eq!(gear.devices.effect(0), Some(names::EFFECT_GEAR));
    let gear_node = messages::sound_node_message("cargopit.Gear");
    let expected = vec![
        messages::haptic_effect_message(messages::VIBRATION_GEAR),
        messages::haptic_summary_message(names::EFFECT_GEAR, names::TYRE_FRONT_LEFT),
        messages::haptic_duration_message(SOUND_DURATION_S),
        messages::haptic_frequency_message(SOUND_FREQUENCY),
        messages::haptic_amplitude_message(sound_host::SOUND_AMPLITUDE_UNITY),
        messages::haptic_motor_message(sound_host::SOUND_MOTOR_DEFAULT),
        messages::sound_subtype_message(names::EFFECT_GEAR),
        messages::sound_effect_message(messages::VIBRATION_GEAR),
        messages::sound_use_message(SOUND_SINK),
        messages::MSG_SOUND_STANDALONE.to_string(),
        messages::sound_volume_message(SOUND_VOLUME),
        messages::sound_channel_mask_message(stereo_all_mask()),
        messages::sound_channels_message(SOUND_CHANNELS),
        messages::sound_noise_message(SOUND_NOISE),
        gear_node,
        messages::initialized_devices_message(1),
        messages::starting_device_message(
            names::DEVICE_SOUND,
            0,
            u32::try_from(SOUND_FPS).unwrap_or(0),
        ),
    ];
    let gear_messages: Vec<String> = gear
        .notices
        .iter()
        .map(|notice| notice.message.clone())
        .collect();
    assert_eq!(gear_messages, expected);
    let captured = gear.devices.captured_sound(0).expect("captured shaker");
    assert_eq!(captured.node, "cargopit.Gear");
    assert_eq!(captured.sink, SOUND_SINK);
    assert_eq!(captured.stream_name, "Gear");
    assert_eq!(captured.volume_percent, SOUND_VOLUME);
    assert!(captured.tyre_name.is_none());
    assert!(captured.gear);

    let lock = open_profile_at(
        &sound_profile(sound_entry("TyreLock", Some("ALL"))),
        0,
        false,
        PROBE_OPEN_NS,
        true,
        None,
    );
    assert_eq!(lock.devices.effect(0), Some(names::EFFECT_TYRE_LOCK));
    assert!(lock
        .notices
        .iter()
        .any(|notice| { notice.message == messages::sound_node_message("cargopit.TyreLock.All") }));
    assert_eq!(
        lock.devices
            .captured_sound(0)
            .and_then(|sound| sound.tyre_name.as_deref()),
        Some("All")
    );

    let blocked = open_profile_at(
        &sound_profile(sound_entry("Suspension", Some("All"))),
        0,
        false,
        PROBE_OPEN_NS,
        false,
        None,
    );
    assert!(blocked.devices.is_empty());
    assert_eq!(blocked.notices[0].message, messages::MSG_SOUND_SKIP_HAPTICS);
    assert_eq!(
        blocked.notices[1].message,
        messages::could_not_initialize_message(CLASS_SOUND)
    );
    assert_eq!(
        blocked.notices[2].message,
        messages::initialized_devices_message(0)
    );
}

#[test]
fn sound_skips_when_sink_name_is_missing() {
    let mut device = sound_entry("Gear", None);
    device.remove(keys::KEY_DEVID);
    let skipped = open_profile_at(&sound_profile(device), 0, false, PROBE_OPEN_NS, true, None);
    assert!(skipped.devices.is_empty());
    assert!(skipped
        .notices
        .iter()
        .any(|notice| { notice.message == messages::MSG_SOUND_SINK_REQUIRED }));
    assert!(skipped
        .notices
        .iter()
        .any(|notice| notice.message == messages::could_not_initialize_message(CLASS_SOUND)));
}

#[test]
fn sound_skips_when_only_devpath_is_set() {
    const DEVPATH_ONLY: &str = "/dev/serial-by-id/usb-example";
    let mut device = sound_entry("Gear", None);
    device.remove(keys::KEY_DEVID);
    device.set_str(keys::KEY_DEVPATH, DEVPATH_ONLY);
    let skipped = open_profile_at(&sound_profile(device), 0, false, PROBE_OPEN_NS, true, None);
    assert!(skipped.devices.is_empty());
    assert!(skipped
        .notices
        .iter()
        .any(|notice| notice.message == messages::MSG_SOUND_SINK_REQUIRED));
}

#[test]
fn sound_connect_fails_when_pulse_is_not_ready() {
    let mut pulse = PulseSession::not_ready();
    let failed = open_profile_at(
        &sound_profile(sound_entry("Gear", None)),
        0,
        false,
        PROBE_OPEN_NS,
        true,
        Some(&mut pulse),
    );
    assert!(failed.devices.is_empty());
    assert!(failed.notices.iter().any(|notice| {
        notice.message
            == messages::sound_connect_error(
                "cargopit.Gear",
                SOUND_SINK,
                crate::transport::PULSE_CONTEXT_MISSING,
            )
    }));
    assert!(failed
        .notices
        .iter()
        .any(|notice| { notice.message == messages::could_not_initialize_message(CLASS_SOUND) }));
}

#[test]
#[ignore = "requires an isolated PipeWire session; run tests/manual/shaker-reconnect-isolated.py"]
fn isolated_profile_retains_a_missing_sink_until_it_returns() {
    use crate::transport::{PulseOutcome, ShakerEvent};
    const SINK: &str = "cargopit_profile_reconnect";
    const RETRY_INTERVAL: u64 = 2_000;
    const ATTEMPTS: u64 = 100;
    const WAIT_MS: u64 = 10;
    assert_eq!(std::env::var("CARGOPIT_ISOLATED_PULSE").as_deref(), Ok("1"));
    let mut pulse = PulseSession::open();
    assert_eq!(pulse.outcome(), PulseOutcome::Ready);
    pulse.enable_sink_retry();
    let mut device = sound_entry("Engine", None);
    device.set_str(keys::KEY_DEVID, SINK);
    device.set_int(keys::KEY_STREAM_VOLUME, 0);
    let loaded = open_profile_at(
        &sound_profile(device),
        0,
        false,
        PROBE_OPEN_NS,
        true,
        Some(&mut pulse),
    );
    assert_eq!(loaded.devices.len(), 1);
    assert_eq!(loaded.devices.captured_sound(0).unwrap().sink, SINK);
    let voice = loaded.devices.sound_voice(0).unwrap().clone();
    assert!(!voice.lock().unwrap().connected());
    assert!(pulse.reconcile_shakers(0).is_empty());
    let output = std::process::Command::new("pactl")
        .args([
            "load-module",
            "module-null-sink",
            &format!("sink_name={SINK}"),
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let module = String::from_utf8(output.stdout).unwrap();
    let mut connected = false;
    for attempt in 1..=ATTEMPTS {
        if pulse
            .reconcile_shakers(attempt * RETRY_INTERVAL)
            .iter()
            .any(|event| matches!(event, ShakerEvent::Connected { sink, .. } if sink == SINK))
        {
            connected = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(WAIT_MS));
    }
    assert!(connected);
    assert!(voice.lock().unwrap().connected());
    pulse.disconnect_shakers();
    assert!(!voice.lock().unwrap().connected());
    let mut disabled = sound_entry("Engine", None);
    disabled.set_str(keys::KEY_DEVID, SINK);
    disabled.set_bool(keys::KEY_ENABLED, false);
    let skipped = open_profile_at(
        &sound_profile(disabled),
        0,
        false,
        PROBE_OPEN_NS,
        true,
        Some(&mut pulse),
    );
    assert!(skipped.devices.is_empty());
    assert!(pulse
        .reconcile_shakers(ATTEMPTS * RETRY_INTERVAL)
        .is_empty());
    assert!(std::process::Command::new("pactl")
        .args(["unload-module", module.trim()])
        .status()
        .unwrap()
        .success());
}

#[test]
fn sound_tick_renders_engine_samples() {
    const ENGINE_RPM: u32 = 3_000;
    const ENGINE_IDLE: u32 = 800;
    const ENGINE_MAX: u32 = 7_000;
    const ENGINE_THROTTLE: f64 = 1.0;
    const BYTES_PER_SAMPLE: usize = 2;
    const RENDER_FRAMES: usize = 48;
    let loaded = open_profile_at(
        &sound_profile(sound_entry("Engine", None)),
        0,
        false,
        PROBE_OPEN_NS,
        true,
        None,
    );
    assert_eq!(loaded.devices.len(), 1);
    let channels = usize::try_from(SOUND_CHANNELS).unwrap_or(0);
    let nbytes = RENDER_FRAMES * BYTES_PER_SAMPLE * channels;
    let silent = loaded.devices.rendered_sound(0, nbytes).expect("voice");
    assert!(silent.iter().all(|byte| *byte == 0));
    let mut frame = Telemetry::new();
    frame.set_rpms(ENGINE_RPM);
    frame.set_idlerpm(ENGINE_IDLE);
    frame.set_maxrpm(ENGINE_MAX);
    frame.set_gas(ENGINE_THROTTLE);
    let mut devices = loaded.devices;
    let rumble = expected_sound_tick(VibrationEffect::EngineRpm, &frame, SOUND_TICK_NS);
    let tick = devices.tick(0, &frame, SOUND_TICK_NS);
    assert!(notice_has(&tick, &rumble));
    let played = devices.rendered_sound(0, nbytes).expect("voice");
    assert!(played.iter().any(|byte| *byte != 0));
    let idle = Telemetry::new();
    let silent_tick = devices.tick(0, &idle, SOUND_NEXT_NS);
    assert!(notice_absent(&silent_tick, &rumble));
}

#[test]
fn sound_tick_logs_a_gear_change() {
    const SECOND: u32 = 2;
    let loaded = open_profile_at(
        &sound_profile(sound_entry("Gear", None)),
        0,
        false,
        PROBE_OPEN_NS,
        true,
        None,
    );
    let mut frame = Telemetry::new();
    frame.set_gear(SECOND);
    let mut devices = loaded.devices;
    let expected = expected_sound_tick(VibrationEffect::GearShift, &frame, SOUND_TICK_NS);
    let tick = devices.tick(0, &frame, SOUND_TICK_NS);
    assert!(notice_has(&tick, &expected));
    let again = devices.tick(0, &frame, SOUND_NEXT_NS);
    assert!(notice_absent(&again, &expected));
}

#[test]
fn sound_tick_logs_a_slip_tone() {
    let loaded = open_haptic_sound("TyreSlip");
    let frame = moving_sound_frame(SOUND_GAS, SOUND_COAST_BRAKE, SOUND_SPIN);
    let mut devices = loaded.devices;
    let expected = expected_sound_tick(VibrationEffect::TyreSlip, &frame, SOUND_TICK_NS);
    let tick = devices.tick(0, &frame, SOUND_TICK_NS);
    assert!(notice_before(
        &tick,
        &messages::slip_is_message(SOUND_SPIN.abs()),
        &expected
    ));
}

#[test]
fn sound_tick_logs_a_lock_tone() {
    let loaded = open_haptic_sound("TyreLock");
    let frame = moving_sound_frame(SOUND_COAST_GAS, SOUND_BRAKE, SOUND_LOCK);
    let mut devices = loaded.devices;
    let expected = expected_sound_tick(VibrationEffect::TyreLock, &frame, SOUND_TICK_NS);
    let tick = devices.tick(0, &frame, SOUND_TICK_NS);
    assert!(notice_before(
        &tick,
        &messages::lock_is_message(SOUND_LOCK),
        &expected
    ));
}

#[test]
fn sound_tick_logs_an_abs_pulse() {
    let loaded = open_haptic_sound("ABS");
    let first = moving_sound_frame(SOUND_COAST_GAS, SOUND_BRAKE, SOUND_LOCK);
    let second = moving_sound_frame(SOUND_COAST_GAS, SOUND_BRAKE, SOUND_LOCK_MORE);
    let mut devices = loaded.devices;
    let expected = expected_two_tick_sound(VibrationEffect::AbsBrakes, &first, &second);
    let silent = devices.tick(0, &first, SOUND_TICK_NS);
    assert!(notice_absent(&silent, &expected));
    assert!(notice_has(&silent, &messages::abs_is_message(0.0)));
    let tick = devices.tick(0, &second, SOUND_NEXT_NS);
    assert!(notice_has(&tick, &expected));
}

#[test]
fn sound_tick_logs_a_suspension_spike() {
    let loaded = open_haptic_sound("Suspension");
    let first = suspension_frame(SOUND_SUSP_BASE);
    let second = suspension_frame(SOUND_SUSP_SPIKE);
    let mut devices = loaded.devices;
    let expected = expected_two_tick_sound(VibrationEffect::Suspension, &first, &second);
    let silent = devices.tick(0, &first, SOUND_TICK_NS);
    assert!(notice_absent(&silent, &expected));
    let tick = devices.tick(0, &second, SOUND_NEXT_NS);
    assert!(notice_has(&tick, &expected));
}

const SOUND_TICK_NS: u64 = 16_000_000;
const SOUND_NEXT_NS: u64 = SOUND_TICK_NS + SOUND_TICK_NS;
const SOUND_SPEED: u32 = 80;
const SOUND_Y: f64 = 1.0;
const SOUND_GAS: f64 = 0.2;
const SOUND_BRAKE: f64 = 0.2;
const SOUND_COAST_GAS: f64 = 0.0;
const SOUND_COAST_BRAKE: f64 = 0.0;
const SOUND_NO_SLIP: f64 = 0.0;
const SOUND_SPIN: f64 = -0.4;
const SOUND_LOCK: f64 = 0.4;
const SOUND_LOCK_MORE: f64 = 0.8;
const SOUND_SUSP_BASE: f64 = 0.2;
const SOUND_SUSP_SPIKE: f64 = 5.0;
const SOUND_TYRE_ALL: &str = "ALL";

fn open_haptic_sound(effect: &str) -> ProfileLoad {
    open_profile_at(
        &sound_profile(sound_entry(effect, Some(SOUND_TYRE_ALL))),
        0,
        false,
        PROBE_OPEN_NS,
        true,
        None,
    )
}

fn moving_sound_frame(gas: f64, brake: f64, slip: f64) -> Telemetry {
    let mut frame = Telemetry::new();
    frame.set_velocity(SOUND_SPEED);
    frame.set_y_velocity(SOUND_Y);
    frame.set_gas(gas);
    frame.set_brake(brake);
    frame.set_tyre_slip(WHEEL_FRONT_LEFT, slip);
    frame
}

fn suspension_frame(velocity: f64) -> Telemetry {
    let mut frame = moving_sound_frame(SOUND_COAST_GAS, SOUND_COAST_BRAKE, SOUND_NO_SLIP);
    frame.set_susp_velocity(WHEEL_FRONT_LEFT, velocity);
    frame
}

fn sound_frequency() -> u32 {
    u32::try_from(SOUND_FREQUENCY).unwrap_or(0)
}

fn sound_noise_hz() -> f64 {
    f64::from(i32::try_from(SOUND_NOISE).unwrap_or(0))
}

fn probe_voice(effect: VibrationEffect) -> sound::ShakerVoice {
    sound::ShakerVoice::new(
        HapticSettings {
            effect,
            frequency: sound_frequency(),
            amplitude: u32::try_from(sound_host::SOUND_AMPLITUDE_UNITY).unwrap_or(0),
            duration: SOUND_DURATION_S,
            ..HapticSettings::default()
        },
        u8::try_from(SOUND_CHANNELS).unwrap_or(1),
        sound_noise_hz(),
    )
}

fn expected_sound_tick(effect: VibrationEffect, frame: &Telemetry, now_ns: u64) -> String {
    let mut voice = probe_voice(effect);
    expected_voice_tick(&mut voice, frame, now_ns)
}

fn expected_two_tick_sound(
    effect: VibrationEffect,
    first: &Telemetry,
    second: &Telemetry,
) -> String {
    let mut voice = probe_voice(effect);
    let _ = voice.update(first, &VirtualClock::from_monotonic_ns(SOUND_TICK_NS));
    expected_voice_tick(&mut voice, second, SOUND_NEXT_NS)
}

fn expected_voice_tick(voice: &mut sound::ShakerVoice, frame: &Telemetry, now_ns: u64) -> String {
    let step = voice
        .update(frame, &VirtualClock::from_monotonic_ns(now_ns))
        .expect("sound tick");
    sound_tick_message(&step)
}
