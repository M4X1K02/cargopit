//! Device lifecycle diagnostics.

pub const ERROR_UNKNOWN: i32 = 1;

pub const USB_INIT_LUA_FAILED: i32 = -1;

pub const USB_INIT_CSL_PERMISSION: i32 = 2;

pub const MSG_SKIP_AUDIO: &str =
    "skipping configured sound device due to disable_audio being specified...";

pub fn skipping_disabled_message(index: i32) -> String {
    format!("skipping disabled device at index {index}")
}

pub fn device_type_message(name: &str) -> String {
    format!("device type: {name}")
}

pub fn device_subtype_message(name: &str) -> String {
    format!("device sub type: {name}")
}

pub fn device_config_file_message(path: &str) -> String {
    format!("device config file: {path}")
}

const INVALID_DEVICE_TYPE_BODY: &str =
    "does not appear to be a valid device type, but attempting to continue with other devices";

const INVALID_DEVICE_SUBTYPE_BODY: &str =
    "does not appear to be a valid device sub type, but attempting to continue with other devices";

const INVALID_DEVICE_SUBSUBTYPE_BODY: &str =
    "does not appear to be a valid device sub sub type, but attempting to continue with other devices";

pub fn invalid_device_type_message(name: &str) -> String {
    format!("{name} {INVALID_DEVICE_TYPE_BODY}")
}

pub fn invalid_device_subtype_message(name: &str) -> String {
    format!("{name} {INVALID_DEVICE_SUBTYPE_BODY}")
}

pub fn invalid_device_subsubtype_message(name: &str) -> String {
    format!("{name} {INVALID_DEVICE_SUBSUBTYPE_BODY}")
}

pub const MSG_INIT_USB: &str = "initializing usb device...";

pub const MSG_INIT_WHEEL: &str = "initializing wheel or pedals device...";

pub const MSG_UNKNOWN_WHEEL: &str = "Possibly unknown wheel device";

pub const MSG_G29_ATTEMPT: &str = "Attempting to initialize Logitech G29";

pub const MSG_G29_INIT: &str = "initializing Logitech G29 wheel...";

pub const MSG_G29_FOUND: &str = "Found Logitech G29 Wheel...";

pub const MSG_G29_MISSING: &str = "Could not find attached Logitech G29 Wheel";

pub const MSG_C5_ATTEMPT: &str = "Attempting to initialize cammus C5";

pub const MSG_C5_INIT: &str = "initializing cammus c5 wheel...";

pub const MSG_C5_FOUND: &str = "Found Cammus C5 Wheel...";

pub const MSG_C5_MISSING: &str = "Could not find attached Cammus C5 Wheel";

pub const MSG_C12_ATTEMPT: &str = "Attempting to initialize cammus C12";

pub const MSG_C12_INIT: &str = "initializing cammus c12 wheel...";

pub const MSG_C12_FOUND: &str = "Found Cammus C12 Wheel...";

pub const MSG_C12_MISSING: &str = "Could not find attached Cammus C12 Wheel";

pub const MSG_C12_LUA: &str = "Using lua file for cammus c12 device";

pub const MSG_C12_LUA_ISSUE: &str = "There is an issue with your lua script";

pub const MSG_C12_LUA_CLOSE: &str = "closing lua";

pub const MSG_GT_ATTEMPT: &str = "Attempting to initialize Simagic GT Neo";

pub const MSG_GT_INIT: &str = "initializing Simagic GT Neo wheel...";

pub const MSG_GT_FOUND: &str = "Found Simagic GT Neo Wheel...";

pub const MSG_GT_MISSING: &str = "Could not find attached GT Neo Wheel";

pub const MSG_GT_LUA: &str = "Using lua file";

pub const MSG_GT_NEEDS_CONFIG: &str = "Simagic GT Neo requires lua config file to function";

pub const MSG_GT_FEATURE_FAILED: &str = "Failed to send HID feature report";

pub const MSG_GT_FEATURE_CHUNK_FAILED: &str = "Failed to send HID feature report chunk";

pub const MSG_USB_NO_HAPTICS: &str = "This sim does not support haptic effects";

pub const MSG_USB_DEVICE_FREE: &str = "Usb device free";

pub const MSG_WHEEL_DEVICE_FREE: &str = "wheel device free";

pub const MSG_CSL_ATTEMPT: &str = "Attempting to initialize CSL Elite V3 Pedals";

pub const MSG_CSL_INIT: &str = "initializing CSL Elite V3 Pedals...";

pub const MSG_CSL_FOUND: &str = "CSL Elite V3 Pedals Successfully initialized...";

pub const MSG_CSL_MISSING: &str = "Could not find attached Club Sport Elite V3 Pedals";

pub const MSG_CSL_PERMISSION: &str = "Permissions issue finding Club Sport Elite V3 Pedals";

pub const MSG_CSL_OPEN: &str = "Could not open pedal device...";

pub const P1000_DEVICE_NAME: &str = "SIMAGIC P1000 Pedals";

pub const MSG_INIT_TACH: &str = "initializing tachometer device...";

pub const MSG_INIT_REVBURNER: &str = "initializing revburner tachometer...";

pub const MSG_REVBURNER_MISSING: &str = "Could not find attached RevBurner tachometer";

pub const DEVICE_NAME_MISSING: &str = "(null)";

pub fn g29_write_message(report: &[u8], rpm: i32) -> String {
    let byte = |index: usize| report.get(index).copied().unwrap_or(0);
    format!(
        "writing bytes x{:02x}x{:02x}x{:02x}x{:02x}x{:02x} from rpm {rpm}",
        byte(crate::usb::G29_BYTE_REPORT),
        byte(crate::usb::G29_BYTE_CMD),
        byte(crate::usb::G29_BYTE_LEDS),
        byte(crate::usb::G29_BYTE_PAD),
        byte(crate::usb::G29_BYTE_TAIL),
    )
}

pub fn c5_write_message(report: &[u8], rpm: i32, velocity: i32, gear: i32) -> String {
    let byte = |index: usize| report.get(index).copied().unwrap_or(0);
    format!(
        "writing bytes x{:02x}x{:02x}x{:02x}x{:02x}x{:02x} from rpm {rpm} velocity {velocity} gear {gear}",
        byte(crate::usb::C5_BYTE_REPORT),
        byte(crate::usb::C5_BYTE_LEDS),
        byte(crate::usb::C5_BYTE_VELOCITY_HIGH),
        byte(crate::usb::C5_BYTE_VELOCITY_LOW),
        byte(crate::usb::C5_BYTE_GEAR),
    )
}

pub fn c12_led_message(report: &[u8]) -> String {
    let byte = |index: usize| report.get(index).copied().unwrap_or(0);
    let red = i32::from(byte(crate::usb::C12_BYTE_RED));
    let green = i32::from(byte(crate::usb::C12_BYTE_GREEN));
    let blue = i32::from(byte(crate::usb::C12_BYTE_BLUE));
    format!(
        "writing bytes x{:02x}x{:02x}x{:02x}x{:02x}x{:02x}x{:02x}x{:02x} from red {red} green {green} blue {blue}",
        byte(crate::usb::C12_BYTE_MARK0),
        byte(crate::usb::C12_BYTE_MARK1),
        byte(crate::usb::C12_BYTE_MARK2),
        byte(crate::usb::C12_BYTE_LED),
        byte(crate::usb::C12_BYTE_RED),
        byte(crate::usb::C12_BYTE_GREEN),
        byte(crate::usb::C12_BYTE_BLUE),
    )
}

pub fn lua_load_failed_message(detail: &str) -> String {
    format!("Couldn't load file: {detail}")
}

pub fn lua_call_failed_message(detail: &str) -> String {
    format!("Error calling Lua script: {detail}")
}

pub fn c12_write_message(report: &[u8], rpm: i32, velocity: i32, gear: i32) -> String {
    let byte = |index: usize| report.get(index).copied().unwrap_or(0);
    format!(
        "writing bytes x{:02x}x{:02x}x{:02x}x{:02x}x{:02x}x{:02x}x{:02x} from rpm {rpm} velocity {velocity} gear {gear}",
        byte(crate::usb::C12_BYTE_MARK0),
        byte(crate::usb::C12_BYTE_MARK1),
        byte(crate::usb::C12_BYTE_MARK2),
        byte(crate::usb::C12_BYTE_PERCENT),
        byte(crate::usb::C12_BYTE_VELOCITY_LOW),
        byte(crate::usb::C12_BYTE_VELOCITY_HIGH),
        byte(crate::usb::C12_BYTE_GEAR),
    )
}

pub fn p1000_init_message() -> String {
    format!("initializing {P1000_DEVICE_NAME}...")
}

pub fn p1000_missing_message() -> String {
    format!("Could not find attached {P1000_DEVICE_NAME}")
}

pub fn p1000_found_message() -> String {
    format!("Found {P1000_DEVICE_NAME}...")
}

pub fn p1000_problem_message() -> String {
    format!("Problem with initialization of {P1000_DEVICE_NAME}")
}

pub fn p1000_sent_message(nbytes: i32) -> String {
    format!("sent {nbytes} bytes to {P1000_DEVICE_NAME}")
}

pub fn p1000_bytes_message(report: &[u8]) -> String {
    let byte = |index: usize| report.get(index).copied().unwrap_or(0);
    format!(
        "sent bytes {:02x} {:02x} {:02x} {:02x} {:02x} {:02x} {:02x}",
        byte(crate::usb::P1000_BYTE_MARK),
        byte(crate::usb::P1000_BYTE_CMD),
        byte(crate::usb::P1000_BYTE_KIND),
        byte(crate::usb::P1000_BYTE_FLAG0),
        byte(crate::usb::P1000_BYTE_FLAG1),
        byte(crate::usb::P1000_BYTE_FLAG2),
        byte(crate::usb::P1000_BYTE_INIT0),
    )
}

pub fn p1000_init_result_message(code: i32) -> String {
    format!("Initialization returned {code}")
}

pub const MSG_SIMNET_INIT: &str = "initializing simnet pedals...";

pub const MSG_SIMNET_MISSING: &str = "Could not find attached Simnet Pedals";

pub const SIMNET_CAPTURED_HANDLE: i32 = 0;

pub fn simnet_found_message(handle: i32) -> String {
    format!("Found Simnet Pedals handle {handle}...")
}

pub fn simnet_write_message(report: &[u8]) -> String {
    let mut message = String::from("writing bytes ");
    for index in 0..crate::usb::SIMNET_TRACE_LEN {
        let byte = report.get(index).copied().unwrap_or(0);
        message.push_str(&format!("x{byte:02x}"));
    }
    message
}

pub fn usb_init_error_message(code: i32) -> String {
    format!("Did not initialize usb device due to error code {code}")
}

pub fn could_not_initialize_message(class_name: &str) -> String {
    format!("Could not initialize {class_name} device")
}

pub fn initialized_devices_message(count: i32) -> String {
    format!("initialized {count} devices")
}

pub const MSG_TACH_CONFIG_NONE: &str = "config set to none";

pub const MSG_TACH_CONFIG_REQUIRED: &str = "Tachometer must have a device specific config file!";

pub const MSG_TACH_XML_EMPTY: &str = "Rev burner XML contains no settings";

pub const MSG_TACH_GRANULARITY_INVALID: &str =
    "No or invalid valid set for tachometer granularity, setting to 1";

pub const MSG_TACH_GETTING_PULSES: &str = "Getting pulses for current tachometer revs";

pub const MSG_REVBURNER_NO_HANDLE: &str = "no handle";

pub const SERIAL_OPEN_ERROR: i32 = -1;

pub const UNSUPPORTED_SIM_FEATURE: i32 = 6;

pub const MSG_SHIFTLIGHTS_INIT: &str = "Initializing arduino device for shiftlights.";

pub const MSG_SERIAL_HAPTIC_INIT: &str = "Initializing arduino device for haptic effects.";

pub const MSG_SIMLED_INIT: &str = "Initializing arduino device for simled.";

pub const MSG_SIMLED_CUSTOM_INIT: &str = "Initializing arduino device for custom simled.";

pub const MSG_ARDUINO_CUSTOM_INIT: &str = "Initializing custom arduino device.";

pub const MSG_SIMLED_COUNT_ATTEMPT: &str = "Attempting to retrieve num lights from port...";

pub const MSG_SIMLED_COUNT_SEND: &str = "Sending message to get num lights";

pub const MSG_SIMLED_LUA_INIT: &str = "LUA config specified for this device... initializing...";

pub const MSG_SIMLED_LUA_OK: &str = "LUA config setup successful.";

pub const MSG_SERIAL_HAPTIC_UPDATING: &str = "arduino haptic device updating";

pub const MSG_SERIAL_HAPTIC_ZERO: &str = "set zero to arduino device";

pub const MSG_MOZA_NEW_INIT: &str = "Initializing new firmware Moza serial wheel device.";

pub const MSG_MOZA_R5_INIT: &str = "Initializing Moza serial wheel device.";

pub const MSG_SERIAL_START: &str = "Starting serial device initialization";

pub const MSG_SERIAL_NO_EXISTING: &str = "no existing connections found, looking to create new";

pub const MSG_SERIAL_OPENING: &str = "opening physical serial device...";

pub const MSG_SERIAL_OPEN_ERROR: &str = "Error opening serial port";

pub const MSG_SERIAL_PORT_OPENED: &str = "Opening port";

pub const MSG_SERIAL_SETUP_OK: &str = "Successfully setup cargopit serial device...";

pub const MSG_SERIAL_NO_SLOTS: &str = "No serial device slots are available";

pub const MSG_MOZA_ARM_FAILED: &str = "Moza R9 telemetry arm failed";

pub const MSG_MOZA_ARMED: &str = "Moza R9 telemetry mode armed";

pub const MSG_MOZA_RPM_FAILED: &str = "Moza R9 RPM bitmask write failed";

pub const MSG_SHARE_HANDLE: &str = "could not get native serial handle to share port";

pub const MSG_SHARE_EXCLUSIVE: &str = "TIOCNXCL failed; Boxflat may still contend for the wheel";

pub const MSG_SHARE_HUPCL: &str = "could not clear HUPCL on Moza serial";

pub fn serial_init_error_message(code: i32) -> String {
    format!("Did not initialize serial device due to error code {code}")
}

pub fn serial_subtype_message(subtype: i32) -> String {
    format!("Attempting to configure arduino device with subtype: {subtype}")
}

pub fn serial_init_port_message(path: &str, baud: i64) -> String {
    format!("initializing serial device on port {path} to {baud}...")
}

pub fn serial_looking_message(path: &str) -> String {
    format!("looking to open physical serialdevice {path}")
}

pub fn serial_found_message(path: &str) -> String {
    format!("found exisiting handle to serial device {path}")
}

pub fn serial_looking_for_port_message(path: &str) -> String {
    format!("Looking for port {path}")
}

pub fn serial_baud_message(baud: u32) -> String {
    format!("Setting port to {baud} 8N1, no flow control")
}

pub fn serial_device_id_message(id: i32) -> String {
    format!("serial device id {id}")
}

pub fn serial_port_state_message(name: &str, open: i32, openfail: i32) -> String {
    format!("port name: {name}, open {open}, openfail {openfail}")
}

pub const MSG_SET_EVENT_ON_PORT: &str = "set event on port";

pub fn serial_io_result_message(result: i32) -> String {
    format!("serial io result is {result}")
}

pub fn moza_opened_message(path: &str) -> String {
    format!("Moza R9 wheel opened on {path}")
}

pub fn moza_arm_retry_message(path: &str) -> String {
    format!("Moza R9 opened on {path} but telemetry arm will retry")
}

pub const VIBRATION_ENGINE: &str = "engine vibrations.";

pub const VIBRATION_GEAR: &str = "gear shift vibrations.";

pub const VIBRATION_SLIP: &str = "tyre slip vibrations.";

pub const VIBRATION_LOCK: &str = "tyre lock vibrations.";

pub const VIBRATION_ABS: &str = "abs vibrations.";

pub const VIBRATION_SUSPENSION: &str = "suspension vibrations.";

pub const MSG_SOUND_SKIP_HAPTICS: &str =
    "Skipping sound effect setup because sim does not support haptic effects";

pub const MSG_SOUND_STANDALONE: &str = "initializing standalone sound device...";

pub const MSG_SOUND_SINK_REQUIRED: &str =
    "sound device is missing sink name (devid); refusing the default sink";

pub fn haptic_effect_message(phrase: &str) -> String {
    format!("Initializing haptic effect for {phrase}")
}

pub fn unknown_haptic_message(effect: i32) -> String {
    format!("Initializing unknown haptic effect type {effect}.")
}

pub fn haptic_summary_message(effect: i32, tyre: i32) -> String {
    format!("Haptic effect: {effect} {effect}, tyre {tyre} {tyre}")
}

pub fn haptic_duration_message(duration: f64) -> String {
    format!("haptic duration: {duration:.6}")
}

pub fn haptic_frequency_message(frequency: i64) -> String {
    format!("haptic base frequency: {frequency}")
}

pub fn haptic_amplitude_message(amplitude: i64) -> String {
    format!("haptic base amplitude: {amplitude}")
}

pub fn haptic_motor_message(motor: i64) -> String {
    format!("haptic motorposition: {motor}")
}

pub const MSG_ANALYSING_HAPTIC: &str = "analysing haptic effect settings";

pub const MSG_READING_HAPTIC: &str = "reading configured haptic effect settings";

pub const MSG_READING_SOUND: &str = "reading configured sound device settings";

pub const MSG_MODULATION_MISSING: &str = "Effect modulation not found, set to none";

pub const MSG_MODULATION_FREQ_FALLBACK: &str = "Falling back to no frequency modulation since frequencyMax is either not set or set below target frequency";

pub const MSG_MODULATION_ENGINE_FREQUENCY_IGNORED: &str =
    "Frequency modulation is ignored for Engine; tone pitch follows RPM via frequency and frequencyMax";

pub const MSG_MODULATION_GEAR_FREQUENCY_IGNORED: &str =
    "Frequency modulation is ignored for Gear; shift tone uses the configured frequency";

pub fn modulation_binary_haptic_ignored_message(modulation: &str) -> String {
    format!("Effect modulation {modulation} is not applied on this on/off haptic path")
}

pub fn invalid_modulation_message(name: &str) -> String {
    format!("{name} is not a valid modulation type, falling back to no effect modulation")
}

pub fn invalid_effect_message(name: &str) -> String {
    format!("effect {name} is not a valid effect")
}

pub fn serial_port_settings_message(baud: i32, ampfactor: f64, fanpower: f64) -> String {
    format!("set port baud rate to {baud}, ampfactor {ampfactor:.6}, fanpower {fanpower:.6}")
}

pub fn modulation_found_message(name: &str) -> String {
    format!("Effect modulation found, set to {name}")
}

const WHEELSLIP_FROM_SIM: &str = "wheelslip values from sim are";

const WHEELSLIP_CALCULATED: &str = "wheelslip values are";

pub fn wheelslip_from_sim_message(wheels: &[f64]) -> String {
    wheelslip_message(WHEELSLIP_FROM_SIM, wheels)
}

pub fn wheelslip_calculated_message(wheels: &[f64]) -> String {
    wheelslip_message(WHEELSLIP_CALCULATED, wheels)
}

fn wheelslip_message(prefix: &str, wheels: &[f64]) -> String {
    let mut message = String::from(prefix);
    for wheel in wheels {
        message.push_str(&format!(" {wheel:.6}"));
    }
    message
}

pub fn velocities_message(x: f64, y: f64, z: f64) -> String {
    format!("velocities (x,y,z) are {x:.6} {y:.6} {z:.6}")
}

pub fn slip_is_message(play: f64) -> String {
    format!("slip is {play:.6}")
}

pub fn lock_is_message(play: f64) -> String {
    format!("lock is {play:.6}")
}

pub fn abs_is_message(play: f64) -> String {
    format!("abs is {play:.6}")
}

pub fn suspension_is_message(play: f64) -> String {
    format!("suspension is {play:.6}")
}

pub fn unknown_effect_message(effect: i32) -> String {
    format!("Unknown effect type {effect}")
}

pub fn sound_subtype_message(effect: i32) -> String {
    format!("Attempting to configure sound device with subtype: {effect}")
}

pub fn sound_effect_message(phrase: &str) -> String {
    format!("Initializing sound device for {phrase}")
}

pub fn sound_use_message(path: &str) -> String {
    format!("Attempting to use sound device {path}")
}

pub fn sound_volume_message(volume: i64) -> String {
    format!("pipewire stream volume is: {volume}")
}

pub fn sound_channel_mask_message(mask: u32) -> String {
    format!("channel mask is: {mask}")
}

pub fn sound_channels_message(channels: i64) -> String {
    format!("channels is: {channels}")
}

pub fn sound_noise_message(noise: i64) -> String {
    format!("noise is: {noise}")
}

pub fn engine_rumble_message(rpm: u32, firing: f64, tone: f64, throttle: f64, amp: u32) -> String {
    format!(
        "engine rumble rpm {rpm} firing {firing:.6} tone {tone:.6} throttle {throttle:.6} amp {amp}"
    )
}

pub fn gear_frequency_message(frequency: f64) -> String {
    format!("set gear frequency to {frequency:.6}")
}

pub fn continuous_tone_message(level: f64, frequency: f64, amp: u32) -> String {
    format!("continuous tone level {level:.6} freq {frequency:.6} amp {amp}")
}

pub fn abs_vibration_message(level: f64, frequency: f64, amp: u32, pulse: f64) -> String {
    format!("abs vibration level {level:.6} freq {frequency:.6} amp {amp} pulse {pulse:.6}")
}

pub fn suspension_vibration_message(level: f64, frequency: f64, amp: u32) -> String {
    format!("suspension vibration level {level:.6} freq {frequency:.6} amp {amp}")
}

pub fn sound_node_message(name: &str) -> String {
    format!("sound stream node name is: {name}")
}

pub fn sound_describe_error(effect: i32) -> String {
    format!("could not describe sound stream for effect {effect}")
}

pub const SOUND_UNNAMED_SINK: &str = "a named sink";

pub fn sound_connect_error(node: &str, sink: &str, err: &str) -> String {
    let label = if sink.trim().is_empty() {
        SOUND_UNNAMED_SINK
    } else {
        sink
    };
    format!("could not connect sound stream {node} to {label}: {err}")
}

pub fn serial_free_message(path: &str) -> String {
    format!("freeing physical device {path}")
}

pub fn shiftlights_lit_message(lit: i32) -> String {
    format!("Updating arduino device lights to {lit}")
}

pub fn simled_count_message(count: i32) -> String {
    format!("numlights is {count}\n")
}

pub fn simled_count_invalid_message(text: &str) -> String {
    format!("Invalid LED count received from serial device: {text}")
}

pub fn simled_count_wait_message(code: i32) -> String {
    format!("Error getting bytes available from serial port: {code}")
}

pub fn simled_custom_wrote_message(size: i32) -> String {
    format!("custom led wrote {size} bytes")
}

pub fn arduino_custom_wrote_message(message: &str, size: i32) -> String {
    format!("custom arduino wrote message {message} of {size} bytes")
}

pub fn arduino_copy_message(size: i32) -> String {
    format!("copying {size} bytes to arduino device")
}

pub fn moza_r5_copy_message(size: i32) -> String {
    format!("copying {size} bytes to moza device")
}

pub fn moza_r5_write_message(packet: &[u8], rpm: i32, maxrpm: i32) -> String {
    let mut hex = String::new();
    for (index, byte) in packet.iter().enumerate() {
        if index > 0 {
            hex.push(' ');
        }
        hex.push_str(&format!("{byte:02x}"));
    }
    format!("writing bytes {hex} from rpm {rpm} maxrpm {maxrpm}")
}

pub fn simwind_init_message(fanpower: f64) -> String {
    format!("Initializing arduino devices for sim wind with fanpower: {fanpower:.6}")
}

pub fn simwind_speed_message(mph: i32) -> String {
    format!("Updating arduino device speed to {mph}")
}

pub fn simwind_fan_message(fan: i32, configured: f64) -> String {
    format!("Sending fanpower: {fan} (from config: {configured:.6})")
}

pub fn serial_haptic_channel_message(
    effect: i32,
    speed: i32,
    motor: i32,
    raw_play: f64,
    ampfactor: f64,
) -> String {
    format!(
        "Updating arduino haptic device with effect type {effect} speed motor speed {speed} on motor {motor} from original effect {raw_play:.6} with ampfactor {ampfactor:.6}"
    )
}

pub fn tach_config_load_message(path: &str) -> String {
    format!("will try to load config file at {path}")
}

pub fn tach_xml_read_message(path: &str) -> String {
    format!("Could not read revburner xml config file {path}")
}

pub fn tach_granularity_message(granularity: i64) -> String {
    format!("Tachometer granularity set to {granularity}")
}

pub fn tach_settings_size_message(size: i32) -> String {
    format!("Tach settings size {size}")
}

pub fn tach_element_message(element: i32) -> String {
    format!("Retrieveing element {element}")
}

pub fn tach_pulses_message(pulses: u32) -> String {
    format!("Settings tachometer pulses to {pulses}")
}

pub fn starting_device_message(device_type: i32, id: i32, fps: u32) -> String {
    format!("starting device type {device_type} at id {id} on its own thread at {fps} fps")
}

pub fn fps_below_message(fps: i32) -> String {
    format!(
        "fps {fps} is below {min}, using {min}",
        min = cargopit_config::keys::FPS_MIN
    )
}

pub fn fps_above_message(fps: i32) -> String {
    format!(
        "fps {fps} is above {max}, using {max}",
        max = cargopit_config::keys::FPS_MAX
    )
}

pub const TAG_INFO: &str = "info";
pub const TAG_WARN: &str = "warn";
pub const TAG_DEBUG: &str = "debug";
pub const TAG_ERROR: &str = "error";
pub const TAG_TRACE: &str = "trace";
pub const TAG_FATAL: &str = "fatal";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warn,
    Debug,
    Error,
    Trace,
    Fatal,
}

impl Level {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Info => TAG_INFO,
            Self::Warn => TAG_WARN,
            Self::Debug => TAG_DEBUG,
            Self::Error => TAG_ERROR,
            Self::Trace => TAG_TRACE,
            Self::Fatal => TAG_FATAL,
        }
    }
}
