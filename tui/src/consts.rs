//! Named constants for the TUI. No magic strings or layout numbers elsewhere.

use crossterm::event::KeyCode;

pub use cargopit_config::keys::{
    ATOMIC_SAVE_SUFFIX, BUILD_DIRNAME, CACHE_DIR_NAME, CARGO_DIRNAME, CLASS_SERIAL, CLASS_SOUND,
    CLASS_USB, CONFIG_DIR_NAME, CONFIG_FILE_NAME, CONF_DIRNAME, CONTROL_CMD_RELOAD,
    CONTROL_CMD_STATUS, CONTROL_CMD_STOP, CONTROL_SOCKET_FALLBACK_PREFIX,
    CONTROL_SOCKET_FALLBACK_SUFFIX, CONTROL_SOCKET_NAME, DEFAULT_CAR, DEFAULT_ENABLED, DEFAULT_SIM,
    DIAMETERS_FILE_NAME, ENV_HOME, ENV_PATH, ENV_XDG_CACHE_HOME, ENV_XDG_CONFIG_HOME,
    ENV_XDG_DATA_HOME, ENV_XDG_STATE_HOME, KEY_AMPFACTOR, KEY_API, KEY_BAUD, KEY_CAR, KEY_CONFIG,
    KEY_CONFIGS, KEY_DEVICE, KEY_DEVICES, KEY_DEVID, KEY_DEVPATH, KEY_EFFECT, KEY_ENABLED,
    KEY_ENDLED, KEY_NUMLEDS, KEY_PROFILE_NAME, KEY_SIM, KEY_SIMS, KEY_STARTLED, KEY_SUBTYPE,
    KEY_TYPE, LOCAL_BIN_DIRNAME, PROFILE_DEBUG, PROFILE_RELEASE, SETTINGS_GAME_IDLE, SHARE_DIRNAME,
    SIMD_COL_BRIDGE, SIMD_COL_EXE_MIN, SIMD_COL_EXTRA_MIN, SIMD_COL_GAMEID, SIMD_COL_NAME_MIN,
    SIMD_COL_SIMAPI, SIMD_COL_SPACING, SIMD_COL_TELEMETRY, SIMD_CONFIG_DIR_NAME,
    SIMD_CONFIG_FILE_NAME, SIMD_FIELD_BRIDGEDELAY, SIMD_FIELD_COUNT, SIMD_FIELD_GAMEID,
    SIMD_FIELD_HELP, SIMD_FIELD_LAUNCHEXE, SIMD_FIELD_LIVEEXE, SIMD_FIELD_NAME, SIMD_FIELD_SIMAPI,
    SIMD_FIELD_TELEMETRY, SIMD_FIELD_USEUDP, SIMD_TABLE_COLUMNS, SIMD_TELEMETRY_AUTO,
    SIMD_TELEMETRY_SHM, SIMD_TELEMETRY_SOURCES, SIMD_TELEMETRY_SOURCE_COUNT, SIMD_TELEMETRY_UDP,
    SIMD_UNNAMED, SIMD_VALUE_COMPLEX, SUBTYPE_MOZA_R9, TARGET_DIRNAME, TUI_STATE_FILE_NAME,
    TYPE_HAPTIC, TYPE_SIMLEDS, TYPE_TACHOMETER, TYPE_WHEEL,
};

pub const APP_TITLE: &str = "Cargopit TUI";
pub const BINARY_CARGOPIT: &str = "cargopit";
pub const ENV_CARGOPIT_BIN: &str = "CARGOPIT_BIN";
pub const BINARY_SIMD: &str = "simd";
pub const BINARY_TUI: &str = "cargopit-tui";
pub const VERSION_FLAG: &str = "--version";

pub const LOG_GLOB_SUFFIX: &str = ".log";

pub const PID_FILE_SIMD: &str = "/tmp/simd.pid";
pub const PID_FILE_CARGOPIT: &str = "/tmp/cargopit.pid";

pub const SIMAPI_DAT_PATH: &str = "/dev/shm/SIMAPI.DAT";
pub const SIMAPI_DAT_DIR: &str = "/dev/shm";
pub const SIMAPI_DAT_NAME: &str = "SIMAPI.DAT";
pub const SIMAPI_WATCH_THREAD: &str = "cargopit-tui-simapi";
pub const SIMAPI_WATCH_BUF: usize = 4096;
pub const SIMAPI_VERSION: u8 = 1;
pub const SIMAPI_STATUS_OFF: u32 = 0;
pub const SIMAPI_STATUS_MENU: u32 = 1;
pub const SIMAPI_STATUS_ACTIVEPLAY: u32 = 2;

pub const UDEV_RULES_PATH: &str = "/etc/udev/rules.d/69-cargopit.rules";
pub const UDEV_GROUP_INPUT: &str = "input";
pub const UDEV_GROUP_DIALOUT: &str = "dialout";
pub const UDEV_GROUP_UUCP: &str = "uucp";

pub const ENV_TERM: &str = "TERM";
pub use cargopit_config::keys::ENV_XDG_RUNTIME_DIR;

pub const CONTROL_TIMEOUT_MS: u64 = 500;
pub const PROC_SELF: &str = "/proc/self";
pub const TERM_DUMB: &str = "dumb";

pub const MIN_TERMINAL_WIDTH: u16 = 60;
pub const MIN_TERMINAL_HEIGHT: u16 = 20;

pub const STATUS_REFRESH_MS: u64 = 1000;
pub const UI_FRAME_MS: u64 = 16;
pub const EVENT_POLL_MS: u64 = UI_FRAME_MS;
pub const EVENT_DRAIN_MS: u64 = 0;
pub const EVENT_DRAIN_LIMIT: usize = 16;
pub const TEST_KEY_REPEAT_MS: u64 = 250;
pub const LOG_REFRESH_MS: u64 = 100;
pub const FLOW_HOLD_MS: u64 = 1000;
pub const PROCESS_STOP_WAIT_MS: u64 = 1000;
pub const PROCESS_STOP_POLL_MS: u64 = 50;
pub const PROCESS_STOP_POLL_ATTEMPTS: u32 = 20;
pub const PROCESS_KILL_PAUSE_MS: u64 = 100;
pub const LOG_TAIL_MAX_LINES: usize = 500;
pub const LOG_READ_CHUNK: usize = 8192;
pub const CHILD_OUTPUT_MAX_LINES: usize = 400;

pub const DEFAULT_FPS: i64 = 60;
pub const DEFAULT_BAUD: i64 = 9600;
pub const DEFAULT_AMPFACTOR: f64 = 1.0;
pub const DEFAULT_FANPOWER: f64 = 0.6;
pub const DEFAULT_NUMLIGHTS: i64 = 6;
pub const DEFAULT_NUMLEDS: i64 = 6;
pub const DEFAULT_STARTLED: i64 = 1;
pub const DEFAULT_ENDLED: i64 = 1;
pub const DEFAULT_GRANULARITY: i64 = 1;
pub const DEFAULT_VOLUME: i64 = 70;
pub const SOUND_CHANNELS_MONO: i64 = 1;
pub const SOUND_CHANNELS_STEREO: i64 = 2;
pub const SOUND_CHANNELS_QUAD: i64 = 4;
pub const SOUND_CHANNELS_SURROUND_51: i64 = 6;
pub const SOUND_CHANNELS_SURROUND_71: i64 = 8;
pub const SOUND_CHANNEL_COUNT_MIN: i64 = SOUND_CHANNELS_MONO;
pub const SOUND_CHANNEL_COUNT_MAX: i64 = SOUND_CHANNELS_SURROUND_71;
pub const SOUND_PAN_ALL_CHANNELS: i64 = -1;
pub const DEFAULT_PAN: i64 = 0;
pub const DEFAULT_CHANNELS: i64 = SOUND_CHANNELS_STEREO;
pub const SOUND_CHANNEL_COUNT_CHOICES: [i64; 5] = [
    SOUND_CHANNELS_MONO,
    SOUND_CHANNELS_STEREO,
    SOUND_CHANNELS_QUAD,
    SOUND_CHANNELS_SURROUND_51,
    SOUND_CHANNELS_SURROUND_71,
];
pub const SOUND_CHANNEL_COUNT_LABELS: &[&str] = &["1", "2", "4", "6", "8"];
pub const SOUND_OUTPUT_ALL: &str = "all";
pub const SOUND_OUTPUT_SEP: &str = " ";
pub const DEFAULT_NOISE: i64 = 0;
pub const DEFAULT_FREQUENCY: i64 = 17;
pub const DEFAULT_FREQUENCY_MAX: i64 = 37;
pub const DEFAULT_AMPLITUDE: i64 = 100;
pub const DEFAULT_AMPLITUDE_MAX: i64 = 100;
pub const DEFAULT_THRESHOLD: f64 = 0.2;
pub const DEFAULT_DURATION: f64 = 0.125;
pub const DEFAULT_VERBOSITY: u8 = 0;
pub const VERBOSITY_LEVEL_COUNT: u8 = 3;
pub const DEFAULT_TACH_MAX_REVS: i64 = 8000;
pub const TACH_REVS_STEP: i64 = 500;
pub const TACH_REVS_MIN: i64 = 1000;
pub const FPS_FLAG_30: i64 = 30;
// Choices above 60 divide 1000 evenly so cargopit's millisecond mapping timer hits them exactly.
pub const FPS_FLAG_125: i64 = 125;
pub const FPS_FLAG_250: i64 = 250;
pub const FPS_FLAG_500: i64 = 500;
pub const FPS_FLAG_CHOICE_COUNT: usize = 6;
pub const FPS_FLAG_CHOICES: [Option<i64>; FPS_FLAG_CHOICE_COUNT] = [
    None,
    Some(FPS_FLAG_30),
    Some(DEFAULT_FPS),
    Some(FPS_FLAG_125),
    Some(FPS_FLAG_250),
    Some(FPS_FLAG_500),
];
pub const VOLUME_MIN: i64 = 0;
pub const VOLUME_MAX: i64 = 100;
pub const GRANULARITY_ALLOWED: [i64; 3] = [1, 2, 4];

pub const NUDGE_INT_SMALL: i64 = 1;
pub const NUDGE_INT_LARGE: i64 = 5;
pub const NUDGE_FLOAT_SMALL: f64 = 0.05;
pub const NUDGE_FLOAT_LARGE: f64 = 0.2;

pub const VIEW_RIG: &str = "Rig";
pub const VIEW_SETUP: &str = "Setup";
pub const VIEW_TELEMETRY: &str = "Telemetry";
pub const VIEW_LOGS: &str = "Logs";

pub const KEY_QUIT: KeyCode = KeyCode::Char('q');
pub const KEY_QUIT_UPPER: KeyCode = KeyCode::Char('Q');
pub const KEY_ESC: KeyCode = KeyCode::Esc;
pub const KEY_TAB: KeyCode = KeyCode::Tab;
pub const KEY_BACK_TAB: KeyCode = KeyCode::BackTab;
pub const KEY_ENTER: KeyCode = KeyCode::Enter;
pub const KEY_UP: KeyCode = KeyCode::Up;
pub const KEY_DOWN: KeyCode = KeyCode::Down;
pub const KEY_LEFT: KeyCode = KeyCode::Left;
pub const KEY_RIGHT: KeyCode = KeyCode::Right;
pub const KEY_J: KeyCode = KeyCode::Char('j');
pub const KEY_K: KeyCode = KeyCode::Char('k');
pub const KEY_H: KeyCode = KeyCode::Char('h');
pub const KEY_L: KeyCode = KeyCode::Char('l');
pub const KEY_G_UPPER: KeyCode = KeyCode::Char('J');
pub const KEY_K_UPPER: KeyCode = KeyCode::Char('K');
pub const KEY_SPACE: KeyCode = KeyCode::Char(' ');
pub const KEY_ADD: KeyCode = KeyCode::Char('a');
pub const KEY_EDIT: KeyCode = KeyCode::Char('e');
pub const KEY_DELETE: KeyCode = KeyCode::Char('d');
pub const KEY_DELETE_UPPER: KeyCode = KeyCode::Char('D');
pub const KEY_DUPLICATE: KeyCode = KeyCode::Char('y');
pub const KEY_SAVE: KeyCode = KeyCode::Char('s');
pub const KEY_TEST: KeyCode = KeyCode::Char('t');
pub const KEY_TEMPLATE: KeyCode = KeyCode::Char('T');
pub const KEY_APPLY: KeyCode = KeyCode::Char('A');
pub const KEY_CALIBRATE: KeyCode = KeyCode::Char('c');
pub const KEY_SETUP: KeyCode = KeyCode::Char('o');
pub const KEY_LOGS: KeyCode = KeyCode::Char('l');
pub const KEY_TELEMETRY: KeyCode = KeyCode::Char('v');
pub const KEY_SHAKER_HISTORY: KeyCode = KeyCode::Char('s');
pub const KEY_PLAY: KeyCode = KeyCode::Char('p');
pub const KEY_RESTART: KeyCode = KeyCode::Char('R');
pub const KEY_STOP: KeyCode = KeyCode::Char('x');
pub const KEY_COPY_BRIDGE: KeyCode = KeyCode::Char('b');
pub const KEY_OPEN_COMPANION: KeyCode = KeyCode::Char('w');
pub const KEY_PLUS: KeyCode = KeyCode::Char('+');
pub const KEY_MINUS: KeyCode = KeyCode::Char('-');
pub const KEY_EQUALS: KeyCode = KeyCode::Char('=');
pub const KEY_PREV_PROFILE: KeyCode = KeyCode::Char(',');
pub const KEY_NEXT_PROFILE: KeyCode = KeyCode::Char('.');
pub const KEY_PAGE_UP: KeyCode = KeyCode::PageUp;
pub const KEY_PAGE_DOWN: KeyCode = KeyCode::PageDown;
pub const KEY_HOME: KeyCode = KeyCode::Home;
pub const KEY_END: KeyCode = KeyCode::End;
pub const KEY_BACKSPACE: KeyCode = KeyCode::Backspace;
pub const KEY_CONFIRM_YES: KeyCode = KeyCode::Char('y');
pub const KEY_CONFIRM_NO: KeyCode = KeyCode::Char('n');

pub const TYPE_SHIFT_LIGHTS: &str = "ShiftLights";
pub const TYPE_SIM_WIND: &str = "SimWind";
pub const TYPE_CUSTOM: &str = "Custom";
pub const TYPE_ARDUINO_CUSTOM: &str = "ArduinoCustom";
pub const TYPE_USB_HAPTIC: &str = "UsbHaptic";
pub const TYPE_USB_WHEEL: &str = "UsbWheel";
pub const TYPE_SERIAL_HAPTIC: &str = "SerialHaptic";

pub const KEY_FPS: &str = "fps";
pub const KEY_TYRE: &str = "tyre";
pub const KEY_MODULATION: &str = "modulation";
pub const KEY_FREQUENCY: &str = "frequency";
pub const KEY_FREQUENCY_MAX: &str = "frequencyMax";
pub const KEY_AMPLITUDE: &str = "amplitude";
pub const KEY_AMPLITUDE_MAX: &str = "amplitudeMax";
pub const KEY_THRESHOLD: &str = "threshold";
pub const KEY_DURATION: &str = "duration";
pub const KEY_MOTORS: &str = "motors";
pub const KEY_FANPOWER: &str = "fanpower";
pub const KEY_NUMLIGHTS: &str = "numlights";
pub const KEY_GRANULARITY: &str = "granularity";
pub const KEY_VOLUME: &str = "volume";
pub const KEY_STREAM_VOLUME: &str = "streamVolume";
pub const KEY_PAN: &str = "pan";
pub const KEY_CHANNEL_MASK: &str = "channelMask";
pub const KEY_CHANNELS: &str = "channels";
pub const KEY_NOISE: &str = "noise";
pub const KEY_CARS: &str = "cars";
pub const KEY_TYRE0: &str = "tyre0";
pub const KEY_TYRE1: &str = "tyre1";
pub const KEY_TYRE2: &str = "tyre2";
pub const KEY_TYRE3: &str = "tyre3";

pub const SUBTYPE_CAMMUS_C5: &str = "CammusC5";
pub const SUBTYPE_CAMMUS_C12: &str = "CammusC12";
pub const SUBTYPE_MOZA_R5: &str = "MozaR5";
pub const SUBTYPE_MOZA_R8: &str = "MozaR8";
pub const SUBTYPE_MOZA_R3: &str = "MozaR3";
pub const SUBTYPE_MOZA_NEW: &str = "MozaNew";
pub const SUBTYPE_CSL_ELITE_V3: &str = "CSLELITEV3PEDALS";
pub const SUBTYPE_SIMAGIC_P1000: &str = "SIMAGICP1000PEDALS";
pub const SUBTYPE_SIMAGIC_GT_NEO: &str = "SIMAGICGTNEO";
pub const SUBTYPE_LOGITECH_G29: &str = "LogitechG29";
pub const SUBTYPE_MOZA_KS_PRO: &str = "MozaKSProWheel";
pub const SUBTYPE_SIMNET_PEDALS: &str = "SIMNETPEDALS";
pub const SUBTYPE_REVBURNER: &str = "Revburner";

pub const USB_HARDWARE_SUBTYPES: &[&str] = &[
    SUBTYPE_CAMMUS_C5,
    SUBTYPE_CAMMUS_C12,
    SUBTYPE_MOZA_R5,
    SUBTYPE_MOZA_R8,
    SUBTYPE_MOZA_R3,
    SUBTYPE_MOZA_R9,
    SUBTYPE_MOZA_NEW,
    SUBTYPE_CSL_ELITE_V3,
    SUBTYPE_SIMAGIC_P1000,
    SUBTYPE_SIMAGIC_GT_NEO,
    SUBTYPE_LOGITECH_G29,
    SUBTYPE_MOZA_KS_PRO,
    SUBTYPE_SIMNET_PEDALS,
];

pub const TACHOMETER_SUBTYPES: &[&str] = &[SUBTYPE_REVBURNER];
pub const SERIAL_WHEEL_SUBTYPES: &[&str] = &[
    SUBTYPE_MOZA_R9,
    SUBTYPE_MOZA_NEW,
    SUBTYPE_MOZA_R5,
    SUBTYPE_MOZA_KS_PRO,
];
pub const MOZA_WHEEL_SUBTYPES: &[&str] = &[
    SUBTYPE_MOZA_R3,
    SUBTYPE_MOZA_R5,
    SUBTYPE_MOZA_R8,
    SUBTYPE_MOZA_R9,
    SUBTYPE_MOZA_NEW,
    SUBTYPE_MOZA_KS_PRO,
];

pub const USB_TYPES: &[&str] = &[TYPE_TACHOMETER, TYPE_HAPTIC, TYPE_WHEEL];
pub const SOUND_TYPES: &[&str] = &[TYPE_HAPTIC];
pub const SERIAL_TYPES: &[&str] = &[
    TYPE_SHIFT_LIGHTS,
    TYPE_SIM_WIND,
    TYPE_HAPTIC,
    TYPE_WHEEL,
    TYPE_SIMLEDS,
    TYPE_CUSTOM,
];

pub const EFFECT_ENGINE: &str = "Engine";
pub const EFFECT_GEAR: &str = "Gear";
pub const EFFECT_ABS: &str = "ABS";
pub const EFFECT_TYRE_SLIP: &str = "TyreSlip";
pub const EFFECT_TYRE_LOCK: &str = "TyreLock";
pub const EFFECT_SUSPENSION: &str = "Suspension";
pub const EFFECTS: &[&str] = &[
    EFFECT_ENGINE,
    EFFECT_GEAR,
    EFFECT_ABS,
    EFFECT_TYRE_SLIP,
    EFFECT_TYRE_LOCK,
    EFFECT_SUSPENSION,
];

pub const MODULATION_NONE: &str = "None";
pub const MODULATION_FREQUENCY: &str = "Frequency";
pub const MODULATION_AMPLITUDE: &str = "Amplitude";
pub const MODULATIONS: &[&str] = &[MODULATION_NONE, MODULATION_FREQUENCY, MODULATION_AMPLITUDE];
pub const MODULATION_FREQUENCY_ALT: &str = "frequency";

pub const TYRE_FRONT_LEFT: &str = "FrontLeft";
pub const TYRE_FRONT_RIGHT: &str = "FrontRight";
pub const TYRE_REAR_LEFT: &str = "RearLeft";
pub const TYRE_REAR_RIGHT: &str = "RearRight";
pub const TYRE_FRONTS: &str = "Fronts";
pub const TYRE_REARS: &str = "Rears";
pub const TYRE_ALL: &str = "All";
pub const TYRES: &[&str] = &[
    TYRE_FRONT_LEFT,
    TYRE_FRONT_RIGHT,
    TYRE_REAR_LEFT,
    TYRE_REAR_RIGHT,
    TYRE_FRONTS,
    TYRE_REARS,
    TYRE_ALL,
];

pub const MOTOR_LABELS: &[&str] = &[
    "M1",
    "M2",
    "M3",
    "M4",
    "M1+M4",
    "M2+M4",
    "M3+M4",
    "M1+M2",
    "M1+M3",
    "M2+M3",
    "M1+M2+M3+M4",
    "M1+M2+M3",
    "M2+M3+M4",
    "M1+M2+M4",
    "M1+M3+M4",
];
pub const MOTOR_COUNT: i64 = 15;

pub const PROFILE_SIMS: &[&str] = &[
    "default", "ac", "acc", "ace", "ams2", "et", "at", "rf2", "all",
];

pub const SERIAL_DEV_PREFIXES: &[&str] = &["ttyUSB", "ttyACM", "ttyS"];
pub const SERIAL_UDEV_GLOB: &str = "/dev/simdev*";
pub const DEV_DIR: &str = "/dev";
pub const SYSFS_HID_DEVICES: &str = "/sys/bus/usb/devices";
pub const SYSFS_HIDRAW: &str = "/sys/class/hidraw";
pub const CSL_RUMBLE_GLOB: &str = "/sys/module/hid_fanatec/drivers/hid:f*/0003:0EB7:183B.*/rumble";

pub const PACTL_BIN: &str = "pactl";
pub const PACTL_LIST_SINKS: &[&str] = &["list", "sinks"];
pub const PACTL_SINK_HEADER: &str = "Sink #";
pub const PACTL_FIELD_NAME: &str = "Name:";
pub const PACTL_FIELD_DESCRIPTION: &str = "Description:";
/// Hardware sinks (ALSA, Bluetooth) carry `device.api`; processors and null sinks do not.
pub const PACTL_PROP_DEVICE_API: &str = "device.api";
/// Set by filter-chain and other virtual sinks even when they wrap a device.
pub const PACTL_PROP_NODE_VIRTUAL: &str = "node.virtual";
pub const PACTL_PROP_SEPARATOR: char = '=';
pub const PACTL_VALUE_TRUE: &str = "true";
pub const LABEL_SINK_PROCESSOR: &str = "processor";
pub const LABEL_SINK_PROCESSOR_TAG: &str = "[processor]";
pub const PGREP_BIN: &str = "pgrep";
pub const PGREP_EXACT: &str = "-x";
pub const PKILL_BIN: &str = "pkill";
pub const PKILL_SIGNAL_TERM: &str = "-TERM";
pub const PKILL_SIGNAL_KILL: &str = "-9";
pub const PS_BIN: &str = "ps";
pub const PS_LIST_ARGS: &[&str] = &["axo", "pid,comm,args"];
pub const PS_COMM_ARGS: &[&str] = &["-o", "comm="];
pub const SIM_EXE_HOST_COMMS: &[&str] = &[
    "wine",
    "wine64",
    "wine-preloader",
    "wine64-preloader",
    "wine64-preload",
    "bash",
    "sh",
];
pub const WINDOWS_EXE_SUFFIX: &str = ".exe";
pub const PS_PID_FLAG: &str = "-p";
pub const KILL_BIN: &str = "kill";
pub const KILL_TERM: &str = "-TERM";
pub const KILL_END_OF_OPTIONS: &str = "--";
pub const PROCESS_GROUP_SIGNAL_PREFIX: &str = "-";
pub const ID_BIN: &str = "id";
pub const ID_GROUPS: &str = "-nG";
pub const WHICH_CARGOPIT_PLAY: &str = "play";
pub const WHICH_CARGOPIT_TEST: &str = "test";
pub const CLI_FLAG_VERBOSE: &str = "-v";
pub const CLI_FLAG_VERY_VERBOSE: &str = "-vv";
pub const CLI_FLAG_DISABLE_AUDIO: &str = "--disable_audio";
pub const CLI_FLAG_UDP: &str = "--udp";
pub const CLI_FLAG_FPS: &str = "--fps";
pub const CLI_FLAG_CONFIG_FILE: &str = "--config-file";
pub const CLI_FLAG_DEVICE_INDEX: &str = "--device-index";
pub const CLI_FLAG_CONFIG_INDEX: &str = "--config-index";
pub const CLI_FLAG_LOG: &str = "--log";
pub const CLI_CONFIG_TACHOMETER: &str = "config";
pub const CLI_TACHOMETER: &str = "tachometer";
pub const CLI_FLAG_MAX_REVS: &str = "-m";
pub const CLI_FLAG_GRANULARITY: &str = "-g";
pub const CLI_FLAG_SAVEFILE: &str = "-s";

pub const STATUS_RUNNING: &str = "RUNNING";
pub const STATUS_STOPPED: &str = "STOPPED";
pub const PRESENCE_CONNECTED: &str = "connected";
pub const PRESENCE_MISSING: &str = "missing";
pub const PRESENCE_UNKNOWN: &str = "unknown";

pub const ACTION_START: &str = "Start";
pub const ACTION_TEST: &str = "Test";
pub const ACTION_RESTART: &str = "Restart";
pub const ACTION_STOP: &str = "Stop";
pub const ACTION_HINTS: &[&str] = &[
    "start play (simd if needed)",
    "start or stop a hardware test",
    "stop then start play",
    "stop cargopit and simd",
];

pub const MSG_STARTED_PLAY: &str = "Started cargopit play";
pub const MSG_RELOADED_PLAY: &str = "Reloaded devices in the running play session";
pub const MSG_STOPPED_PLAY_CONTROL: &str = "cargopit (control socket)";
pub const LABEL_PLAY_SESSION: &str = "play";
pub const LABEL_PLAY_DEVICES: &str = "devices";
pub const LABEL_PLAY_OVERRUNS: &str = "overruns";
pub const LABEL_PLAY_PAUSED: &str = "paused";
pub const LABEL_PLAY_RELEASING: &str = "releasing";
pub const PLAY_STATUS_SEP: &str = " · ";
pub const MSG_STARTED_TEST: &str = "Started cargopit test";
pub const MSG_STARTED_DEVICE_TEST: &str = "Started test for this device";
pub const MSG_PLAY_ALREADY_RUNNING: &str = "cargopit play is already running";
pub const MSG_STOPPED_TEST: &str = "Stopped hardware test";
pub const MSG_NO_TEST_RUNNING: &str = "No hardware test is running";
pub const MSG_TEST_FINISHED: &str = "Hardware test finished";
pub const MSG_PLAY_EXITED: &str = "cargopit play exited";
pub const MSG_TEST_FAILED: &str = "Hardware test failed";
pub const MSG_PLAY_FAILED: &str = "cargopit play failed";
pub const MSG_NO_SERVICES: &str = "No running services found to stop";

pub const PROFILE_FIELD_NAME: usize = 0;
pub const PROFILE_FIELD_COUNT: usize = 1;

pub const TOO_SMALL_TITLE: &str = "Terminal too small";
pub const TEST_PANEL_IDLE: &str = "Idle - press t to test";
pub const TEST_PANEL_RUNNING: &str = "Testing - press t to stop";
const _: () =
    assert!(TEST_PANEL_IDLE.len() <= (LAYOUT_FORM_DIAGRAM_WIDTH - LAYOUT_BORDER_LINES) as usize);
const _: () =
    assert!(TEST_PANEL_RUNNING.len() <= (LAYOUT_FORM_DIAGRAM_WIDTH - LAYOUT_BORDER_LINES) as usize);
pub const TUNING_OFFLINE_HINT: &str =
    "Offline tune: save writes disk. Apply reloads devices in a running play session of this profile, or restarts play.";
pub const SEAT_SWEEP_HINT: &str =
    "Phone on the seat in phyphox Acceleration with g, Allow remote access. iPhone: port 80, cellular off. After the sweep, apply the automatic tactile filter.";
pub const RAW_VIEW_HINT: &str =
    "Read-only view of the last on-disk file (comments are lost on save).";
pub const DIAGRAM_NO_PROFILE: &str = "No profile selected";
pub const DIAGRAM_NO_DEVICE: &str = "No device selected";
pub const DIAGRAM_EMPTY_DEVICES: &str = "No devices. Press a to add, T for a template.";
pub const DIAGRAM_NO_TYRES: &str = "No cars. Press a to add.";
pub const DIAGRAM_TITLE_PIPELINE: &str = "Signal path";
pub const DIAGRAM_TITLE_HEALTH: &str = "Device health";
pub const HEALTH_LABEL_READY: &str = "ready";
pub const HEALTH_CHECK_COUNT: usize = 4;
pub const HEALTH_GAUGE_UNICODE: bool = true;
pub const STATUS_HEALTH_PAD: u16 = 7;
pub const STATUS_HEALTH_WIDTH: u16 = HEALTH_LABEL_READY.len() as u16 + STATUS_HEALTH_PAD;
pub const LAYOUT_HEALTH_GAUGE_HEIGHT: u16 = 1;
pub const LAYOUT_HEALTH_CHECKS_HEIGHT: u16 = 1;
pub const DIAGRAM_TITLE_PRESENCE: &str = "Presence by class";
pub const DIAGRAM_TITLE_ACTIONS: &str = "Actions";
pub const DIAGRAM_TITLE_PREVIEW: &str = "Preview";
pub const DIAGRAM_TITLE_CHASSIS: &str = "Chassis";
pub const DIAGRAM_TITLE_LEDS: &str = "LEDs";
pub const CLASS_COLUMN_WIDTH: usize = 8;
pub const TYRE_VALUE_WIDTH: usize = 5;
pub const TYRE_VALUE_PREC: usize = 2;
pub const TYRE_LABEL_FL: &str = "FL";
pub const TYRE_LABEL_FR: &str = "FR";
pub const TYRE_LABEL_RL: &str = "RL";
pub const TYRE_LABEL_RR: &str = "RR";
pub const MOTOR_CELL_GAP: &str = "            ";
pub const MOTOR_ROW_INDENT: &str = "  ";
pub const MOTOR_AXIS_INDENT: &str = "          ";
pub const TITLE_DEVICE_EDITOR: &str = "Device editor";
pub const TITLE_DEVICE_TEST: &str = "Device test";
pub const TITLE_TUNE: &str = "Tune (offline)";
pub const TITLE_TUNE_LOGS: &str = "Test logs";
pub const TITLE_PROFILE: &str = "Profile";
pub const TITLE_DEVICES: &str = "Devices";
pub const TITLE_PROFILE_SHARED: &str = "Profile (shared across games)";
pub const TITLE_PROFILE_SHARED_SUFFIX: &str = "  (shared)";
pub const LABEL_PROFILE: &str = "profile";
pub const PROFILE_PIN_PAD: &str = " ";
pub const PROFILE_PIN_NAME_MAX: usize = 16;
pub const TITLE_TEMPLATES: &str = "Templates (insert)";
pub const TITLE_CONFIRM: &str = "Confirm";
pub const TITLE_SETTINGS: &str = "Setup";
pub const TITLE_RIG: &str = "Rig";
pub const TITLE_RIG_SHARED: &str = "Rig · shared";
pub const TITLE_CHECKLIST: &str = "Session";
pub const CHECK_SIMD: &str = "simd";
pub const CHECK_PLAY: &str = "play";
pub const CHECK_SIMAPI: &str = "SIMAPI";
pub const CHECK_SIMAPI_MAPPED: &str = "mapped, not live";
pub const CHECK_DEVICES: &str = "devices";
pub const CHECK_SINKS: &str = "sinks";
pub const CHECK_SINKS_OK: &str = "present";
pub const CHECK_GROUPS: &str = "groups";
pub const CHECK_UDEV: &str = "udev";
pub const CHECK_BRIDGE: &str = "bridge";
pub const CHECK_BRIDGE_RUNNING: &str = "running";
pub const CHECK_BRIDGE_MISSING: &str = "missing";
pub const CHECK_BOXFLAT: &str = "Boxflat";
pub const CHECK_OVERSTEER: &str = "Oversteer";
pub const CHECK_COMPANION_MISSING: &str = "install";
pub const CHECK_DETAIL_SEP: &str = ", ";
pub const CHECK_MARK_OK: &str = "ok";
pub const CHECK_MARK_WAIT: &str = "wait";
pub const CHECK_LABEL_WIDTH: usize = 10;
pub const CHECK_ROW_SEP: &str = "  ";
pub const BINARY_BOXFLAT: &str = "boxflat";
pub const BINARY_OVERSTEER: &str = "oversteer";
pub const BRIDGE_ENV: &str = "SIMD_BRIDGE_EXE";
pub const STEAM_COMMAND: &str = "%command%";
pub const BRIDGE_DIR_NAME: &str = "simshmbridge";
pub const BRIDGE_ASSETS_DIR: &str = "assets";
pub const BRIDGE_EXE_AC: &str = "acbridge.exe";
pub const BRIDGE_EXE_PCARS2: &str = "pcars2bridge.exe";
pub const BRIDGE_EXE_RF2: &str = "rf2bridge.exe";
pub const BRIDGE_EXE_LMU: &str = "lmubridge.exe";
pub const BRIDGE_EXE_BY_SIM: &[(&str, &str)] = &[
    ("assettocorsa", BRIDGE_EXE_AC),
    ("assettocorsacompetizione", BRIDGE_EXE_AC),
    ("acc", BRIDGE_EXE_AC),
    ("automobilista2", BRIDGE_EXE_PCARS2),
    ("ams2", BRIDGE_EXE_PCARS2),
    ("projectcars2", BRIDGE_EXE_PCARS2),
    ("pcars2", BRIDGE_EXE_PCARS2),
    ("rfactor2", BRIDGE_EXE_RF2),
    ("lemansultimate", BRIDGE_EXE_LMU),
    ("lmu", BRIDGE_EXE_LMU),
];
pub const CLIPBOARD_WL_COPY: &[&str] = &["wl-copy"];
pub const CLIPBOARD_XCLIP: &[&str] = &["xclip", "-selection", "clipboard"];
pub const CLIPBOARD_XSEL: &[&str] = &["xsel", "--clipboard", "--input"];
pub const MSG_COPIED_BRIDGE: &str = "Copied Steam launch option";
pub const MSG_BRIDGE_OPTION: &str = "Steam launch option";
pub const MSG_NO_BRIDGE_NEEDED: &str = "This title does not need a bridge EXE";
pub const MSG_BRIDGE_EXE_MISSING: &str = "Bridge EXE is not installed";
pub const MSG_OPENED_COMPANION: &str = "Opened";
pub const MSG_NO_COMPANION: &str = "No wheel settings app for this profile";
pub const MSG_COMPANION_MISSING: &str = "Wheel settings app is not installed";
pub const SETTINGS_BOUND_SEP: &str = " — ";
pub const SETTINGS_BOUND_IDLE: &str = "idle";
pub const NOTE_PROFILES_CROSS_GAME: &str =
    "Profiles are shared across games. Settings follow the title that is currently playing.";
pub const TITLE_ABOUT: &str = "About";
pub const TITLE_FLAGS: &str = "Play / test flags";
pub const TITLE_SIMD: &str = "simd.config";
pub const TITLE_LUA: &str = "Lua scripts";
pub const TITLE_TACH: &str = "Tachometer calibration";
pub const TITLE_SEAT_SWEEP: &str = "Bass shaker calibration";
pub const TITLE_TYRES: &str = "Tyre diameters";
pub const TITLE_DIAGNOSTICS: &str = "Diagnostics";
pub const TITLE_RAW: &str = "On-disk cargopit.config";
pub const TITLE_LOGS: &str = "Logs";
pub const TITLE_TELEMETRY: &str = "Live telemetry";
pub const TITLE_TELEMETRY_SESSION: &str = "Session";
pub const TITLE_TELEMETRY_CONTROLS: &str = "Controls";
pub const TITLE_TELEMETRY_HISTORY: &str = "History";
pub const LABEL_HISTORY_PAUSED: &str = "paused";
pub const LABEL_HISTORY_WAITING: &str = "waiting for telemetry";
pub const LABEL_SHAKER_FREQUENCY: &str = "shaker Hz";
pub const LABEL_SHAKER_AMPLITUDE: &str = "cmd amp %";
pub const LABEL_SHAKER_UNAVAILABLE: &str = "Shaker trace unavailable";
pub const LABEL_SHAKER_NO_STREAMS: &str = "No open shaker streams";
pub const LABEL_SHAKER_SINK: &str = "Sink";
pub const LABEL_SHAKER_VOLUME: &str = "vol";
pub const LABEL_SHAKER_CONNECTED: &str = "connected";
pub const LABEL_SHAKER_DISCONNECTED: &str = "disconnected";
pub const LABEL_SHAKER_TRACE_ENDED: &str = "trace ended";
pub const TELEMETRY_HISTORY_BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
pub const TELEMETRY_HISTORY_SCALE_WIDTH: usize = 14;
pub const LABEL_SIMAPI: &str = "SIMAPI";
pub const SIMAPI_LIVE: &str = "live";
pub const SIMAPI_MAPPED: &str = "mapped";
pub const SIMAPI_MISSING: &str = "missing";
pub const LABEL_NO_SIM: &str = "no sim";
pub const LABEL_TEST: &str = "test";
pub const LABEL_SIM_ID: &str = "sim";
pub const LABEL_TELEMETRY_LIVE: &str = "live";
pub const LABEL_TELEMETRY_RUNNING: &str = "running";
pub const LABEL_TELEMETRY_IDLE: &str = "idle";
pub const LABEL_TELEMETRY_MENU: &str = "menu";
pub const LABEL_RPM: &str = "rpm";
pub const LABEL_GEAR: &str = "gear";
pub const LABEL_THROTTLE: &str = "throttle";
pub const LABEL_BRAKE: &str = "brake";
pub const LABEL_CLUTCH: &str = "clutch";
pub const LABEL_STEER: &str = "steer";
pub const LABEL_FUEL: &str = "fuel";
pub const LABEL_LAP: &str = "lap";
pub const LABEL_POSITION: &str = "pos";
pub const LABEL_VELOCITY: &str = "speed";
pub const LABEL_ABS: &str = "abs";
pub const LABEL_MTICK: &str = "mtick";
pub const LABEL_CAR: &str = "car";
pub const LABEL_TRACK: &str = "track";
pub const LABEL_MAXRPM: &str = "redline";
pub const LABEL_LOCAL_VEL: &str = "local vel";
pub const TELEMETRY_GEARC_LEN: usize = 4;
pub const TELEMETRY_NAME_LEN: usize = 32;
pub const TELEMETRY_DASH_VALUE: &str = "—";
pub const TELEMETRY_LABEL_WIDTH: usize = 10;
pub const LABEL_DEVICES: &str = "devices";
pub const LABEL_CONNECTED: &str = "connected";
pub const LABEL_MISSING: &str = "missing";
pub const LABEL_UNKNOWN: &str = "unknown";
pub const LABEL_ENABLED_ON: &str = "*";
pub const LABEL_ENABLED_OFF: &str = " ";
pub const LABEL_FRONT: &str = "Front";
pub const LABEL_REAR: &str = "Rear";
pub const LABEL_PAN_LEFT: &str = "L";
pub const LABEL_PAN_RIGHT: &str = "R";
pub const LABEL_SOUND_MONO: &str = "M";
pub const LABEL_SOUND_FL: &str = "FL";
pub const LABEL_SOUND_FR: &str = "FR";
pub const LABEL_SOUND_FC: &str = "FC";
pub const LABEL_SOUND_LFE: &str = "LFE";
pub const LABEL_SOUND_RL: &str = "RL";
pub const LABEL_SOUND_RR: &str = "RR";
pub const LABEL_SOUND_SL: &str = "SL";
pub const LABEL_SOUND_SR: &str = "SR";
pub const SOUND_LAYOUT_MONO: &[&str] = &[LABEL_SOUND_MONO];
pub const SOUND_LAYOUT_STEREO: &[&str] = &[LABEL_SOUND_FL, LABEL_SOUND_FR];
pub const SOUND_LAYOUT_QUAD: &[&str] = &[
    LABEL_SOUND_FL,
    LABEL_SOUND_FR,
    LABEL_SOUND_RL,
    LABEL_SOUND_RR,
];
pub const SOUND_LAYOUT_51: &[&str] = &[
    LABEL_SOUND_FL,
    LABEL_SOUND_FR,
    LABEL_SOUND_FC,
    LABEL_SOUND_LFE,
    LABEL_SOUND_RL,
    LABEL_SOUND_RR,
];
pub const SOUND_LAYOUT_71: &[&str] = &[
    LABEL_SOUND_FL,
    LABEL_SOUND_FR,
    LABEL_SOUND_FC,
    LABEL_SOUND_LFE,
    LABEL_SOUND_RL,
    LABEL_SOUND_RR,
    LABEL_SOUND_SL,
    LABEL_SOUND_SR,
];
pub const SOUND_LAYOUT_NUMBERED: &[&str] = &["1", "2", "3", "4", "5", "6", "7", "8"];
pub const LABEL_MOTOR_FL: &str = "M1";
pub const LABEL_MOTOR_FR: &str = "M2";
pub const LABEL_MOTOR_RR: &str = "M3";
pub const LABEL_MOTOR_RL: &str = "M4";
pub const LOG_FILTER_PREFIX: &str = "filter=";
pub const SLOG_TAG_ERROR: &str = "<error>";
pub const SLOG_TAG_WARN: &str = "<warn>";
pub const SLOG_TAG_FATAL: &str = "<fatal>";
pub const SLOG_TAG_INFO: &str = "<info>";
pub const TEST_STEP_PREFIX: &str = "test step: ";
pub const TEST_LOG_PREFIX: &str = "│ ";
pub const TEST_LOG_EMPTY: &str = "No test logs yet";
pub const ANSI_ESC: char = '\u{1b}';
pub const ANSI_CSI: char = '[';
pub const STATUS_SEP: &str = " │ ";
pub const PIPELINE_ARROW: &str = " ──► ";
pub const TELEMETRY_FLOW_FRAMES: [&str; 4] = ["►─── ", "─►── ", "──►─ ", "───► "];
pub const LAMP_ON: &str = "◉";
pub const LAMP_OFF: &str = "◎";
pub const TELEMETRY_PULSE_ON: &str = LAMP_ON;
pub const TELEMETRY_PULSE_OFF: &str = LAMP_OFF;
pub const LED_ON: &str = "●";
pub const LED_OFF: &str = "○";
pub const GAUGE_FILL: char = '█';
pub const GAUGE_EMPTY: char = '░';
pub const GAUGE_PERCENT_MAX: u16 = 100;
pub const GAUGE_FRACTION_COUNT: usize = 8;
pub const GAUGE_FRACTION_GLYPHS: [char; GAUGE_FRACTION_COUNT] =
    [GAUGE_EMPTY, '▏', '▎', '▍', '▌', '▋', '▊', '▉'];
pub const GAUGE_WIDTH: usize = (GAUGE_PERCENT_MAX as usize).div_ceil(GAUGE_FRACTION_COUNT);
pub const GAUGE_FPS_MAX: f64 = FPS_FLAG_500 as f64;
pub const GAUGE_FREQ_MAX: f64 = 80.0;
pub const GAUGE_NOISE_MAX: f64 = 50.0;
pub const GAUGE_CHANNELS_MAX: f64 = 16.0;
pub const GAUGE_DURATION_MAX: f64 = 2.0;
pub const GAUGE_AMPFACTOR_MAX: f64 = 2.0;
pub const GAUGE_BAUD_MAX: f64 = 115200.0;
pub const FIELD_LABEL_WIDTH: usize = 13;
pub const LABEL_OUTPUT_DEVICE: &str = "Output device";
pub const HELP_OUTPUT_DEVICE: &str =
    "PipeWire sink that plays this effect. Left and right cycle the available outputs.";
pub const FORM_COLUMN_COUNT: usize = 3;
pub const FORM_COL_SPACING: u16 = 1;
pub const FORM_COL_GAPS: u16 = (FORM_COLUMN_COUNT - 1) as u16;
pub const FORM_WIDGET_WIDTH: u16 = GAUGE_WIDTH as u16;
pub const FORM_VALUE_WIDTH: u16 = FIELD_LABEL_WIDTH as u16;
pub const TAB_PAD: &str = " ";
pub const TAB_ACTIVE_LEFT: &str = "[";
pub const TAB_ACTIVE_RIGHT: &str = "]";
pub const HELP_ITEM_SEP: &str = "  ";
pub const HELP_KEY_DESC_SEP: &str = " ";

pub const HELP_BLANK: &str = "";

#[derive(Clone, Copy)]
pub struct HelpBinding {
    pub keys: &'static str,
    pub desc: &'static str,
}

pub const fn help_key(keys: &'static str, desc: &'static str) -> HelpBinding {
    HelpBinding { keys, desc }
}

pub const fn help_keys(keys: &'static str) -> HelpBinding {
    HelpBinding {
        keys,
        desc: HELP_BLANK,
    }
}

pub const fn help_note(desc: &'static str) -> HelpBinding {
    HelpBinding {
        keys: HELP_BLANK,
        desc,
    }
}

pub const HOTKEY_SETUP: &str = "o";
pub const HOTKEY_LOGS: &str = "l";
pub const HOTKEY_TELEMETRY: &str = "v";
pub const HOTKEY_PLAY_SESSION: &str = "p/R/x";
pub const HOTKEY_COPY_BRIDGE: &str = "b";
pub const HOTKEY_OPEN_COMPANION: &str = "w";
pub const HOTKEY_PROFILE_CYCLE: &str = ",.";
pub const HOTKEY_MOVE: &str = "↑↓";
pub const HOTKEY_ENTER: &str = "Enter";
pub const HOTKEY_ACTIVATE: &str = "Enter/space";
pub const HOTKEY_QUIT: &str = "q";
pub const HOTKEY_ADD: &str = "a";
pub const HOTKEY_EDIT: &str = "e";
pub const HOTKEY_DUP: &str = "y";
pub const HOTKEY_DELETE: &str = "d";
pub const HOTKEY_SPACE: &str = "space";
pub const HOTKEY_REORDER: &str = "Shift+↑↓";
pub const HOTKEY_TEMPLATE: &str = "T";
pub const HOTKEY_PROFILE: &str = "←→";
pub const HOTKEY_CYCLE: &str = "←→";
pub const HOTKEY_UNSET: &str = "Bksp";
pub const HOTKEY_SAVE: &str = "s";
pub const HOTKEY_TEST: &str = "t";
pub const HOTKEY_ESC: &str = "Esc";
pub const HOTKEY_APPLY: &str = "A";
pub const HOTKEY_CALIBRATE: &str = "c";
pub const HOTKEY_CONFIRM: &str = "space";
pub const HOTKEY_CANCEL: &str = "Esc";
pub const HOTKEY_COLUMNS: &str = "←→/wheel";
pub const HOTKEY_SAVE_ENTER: &str = "Enter/s";

pub const HELP_DESC_SETUP: &str = "setup";
pub const HELP_DESC_LOGS: &str = "logs";
pub const HELP_DESC_VIEW_TELEMETRY: &str = "telemetry";
pub const HELP_DESC_PLAY_SESSION: &str = "play";
pub const HELP_DESC_COPY_BRIDGE: &str = "bridge";
pub const HELP_DESC_OPEN_COMPANION: &str = "wheel";
pub const HELP_DESC_TEST_SHORT: &str = "test";
pub const HELP_DESC_APPLY_SHORT: &str = "apply";
pub const HELP_DESC_SELECT: &str = "select";
pub const HELP_DESC_RUN: &str = "run";
pub const HELP_DESC_QUIT: &str = "quit";
pub const HELP_DESC_LIST: &str = "list";
pub const HELP_DESC_ADD: &str = "add";
pub const HELP_DESC_EDIT: &str = "edit";
pub const HELP_DESC_DUP: &str = "dup";
pub const HELP_DESC_DEL: &str = "del";
pub const HELP_DESC_ENABLE: &str = "enable";
pub const HELP_DESC_MOVE: &str = "move";
pub const HELP_DESC_TEMPLATE: &str = "template";
pub const HELP_DESC_TUNE: &str = "tune";
pub const HELP_DESC_PROFILE: &str = "profile";
pub const HELP_DESC_OPEN: &str = "open";
pub const HELP_DESC_BACK: &str = "back";
pub const HELP_DESC_SCROLL: &str = "scroll";
pub const HELP_DESC_FILTER: &str = "filter";
pub const HELP_DESC_FIELD: &str = "field";
pub const HELP_DESC_CYCLE: &str = "cycle";
pub const HELP_DESC_TYPE: &str = "type";
pub const HELP_DESC_UNSET: &str = "unset";
pub const HELP_DESC_SAVE: &str = "save";
pub const HELP_DESC_TEST_DEVICE: &str = "start/stop test";
pub const HELP_DESC_CANCEL: &str = "cancel";
pub const HELP_DESC_NUDGE: &str = "nudge";
pub const HELP_DESC_TOGGLE: &str = "toggle";
pub const HELP_DESC_APPLY: &str = "apply/restart";
pub const HELP_DESC_CALIBRATE: &str = "calibrate seat";
pub const HELP_DESC_SWEEP: &str = "run sweep";
pub const HELP_DESC_CHECK_PHYPOX: &str = "check phyphox";
pub const HELP_DESC_CONFIRM: &str = "confirm";
pub const HELP_DESC_COLUMNS: &str = "columns";
pub const HELP_DESC_ROWS: &str = "rows";
pub const HELP_DESC_DELETE: &str = "delete";
pub const HELP_DESC_LUA_COPY: &str = "copy into ~/.config/cargopit";
pub const HELP_DESC_TACH_XML: &str = "generate XML";
pub const HELP_DESC_CAR: &str = "car";
pub const HELP_DESC_TELEMETRY_PAUSE: &str = "pause/resume";
pub const HELP_DESC_SHAKER_HISTORY: &str = "shaker";
pub const HELP_DESC_SHAKER_SELECT: &str = "stream";
pub const HELP_DESC_TELEMETRY_SOURCE: &str = "telemetry source";
pub const HELP_DESC_RAW: &str = "Read-only view of the last on-disk file.";
pub const HELP_DESC_ADD_PROFILE: &str = "add empty profile";
pub const HELP_DESC_DUP_PROFILE: &str = "duplicate current";

pub const HELP_RIG: &[HelpBinding] = &[
    help_key(HOTKEY_MOVE, HELP_DESC_LIST),
    help_key(HOTKEY_ENTER, HELP_DESC_TUNE),
    help_key(HOTKEY_PLAY_SESSION, HELP_DESC_PLAY_SESSION),
    help_key(HOTKEY_COPY_BRIDGE, HELP_DESC_COPY_BRIDGE),
    help_key(HOTKEY_OPEN_COMPANION, HELP_DESC_OPEN_COMPANION),
    help_key(HOTKEY_TEST, HELP_DESC_TEST_SHORT),
    help_key(HOTKEY_APPLY, HELP_DESC_APPLY_SHORT),
    help_key(HOTKEY_SETUP, HELP_DESC_SETUP),
    help_key(HOTKEY_LOGS, HELP_DESC_LOGS),
    help_key(HOTKEY_TELEMETRY, HELP_DESC_VIEW_TELEMETRY),
    help_key(HOTKEY_PROFILE_CYCLE, HELP_DESC_PROFILE),
    help_key(HOTKEY_QUIT, HELP_DESC_QUIT),
];
pub const HELP_RIG_TUNE: &[HelpBinding] = &[
    help_key(HOTKEY_MOVE, HELP_DESC_FIELD),
    help_key(HOTKEY_CYCLE, HELP_DESC_NUDGE),
    help_key(HOTKEY_SAVE, HELP_DESC_SAVE),
    help_key(HOTKEY_APPLY, HELP_DESC_APPLY),
    help_key(HOTKEY_TEST, HELP_DESC_TEST_DEVICE),
    help_key(HOTKEY_CALIBRATE, HELP_DESC_CALIBRATE),
    help_key(HOTKEY_ESC, HELP_DESC_BACK),
];
pub const HELP_TELEMETRY: &[HelpBinding] = &[
    help_key(HOTKEY_SPACE, HELP_DESC_TELEMETRY_PAUSE),
    help_key(HOTKEY_SAVE, HELP_DESC_SHAKER_HISTORY),
    help_key(HOTKEY_CYCLE, HELP_DESC_SHAKER_SELECT),
    help_key(HOTKEY_ESC, HELP_DESC_BACK),
];
pub const HELP_SETTINGS: &[HelpBinding] = &[
    help_keys(HOTKEY_MOVE),
    help_key(HOTKEY_ACTIVATE, HELP_DESC_OPEN),
    help_key(HOTKEY_PROFILE_CYCLE, HELP_DESC_PROFILE),
    help_key(HOTKEY_ESC, HELP_DESC_BACK),
    help_key(HOTKEY_QUIT, HELP_DESC_QUIT),
];
pub const HELP_LOGS: &[HelpBinding] = &[
    help_key(HOTKEY_MOVE, HELP_DESC_SCROLL),
    help_key(HOTKEY_SPACE, HELP_DESC_FILTER),
    help_key(HOTKEY_TEST, HELP_DESC_TEST_DEVICE),
    help_key(HOTKEY_PROFILE_CYCLE, HELP_DESC_PROFILE),
    help_key(HOTKEY_ESC, HELP_DESC_BACK),
    help_key(HOTKEY_QUIT, HELP_DESC_QUIT),
];
pub const HELP_FORM: &[HelpBinding] = &[
    help_key(HOTKEY_MOVE, HELP_DESC_FIELD),
    help_key(HOTKEY_CYCLE, HELP_DESC_CYCLE),
    help_key(HOTKEY_SPACE, HELP_DESC_TOGGLE),
    help_key(HOTKEY_ENTER, HELP_DESC_TYPE),
    help_key(HOTKEY_UNSET, HELP_DESC_UNSET),
    help_key(HOTKEY_SAVE, HELP_DESC_SAVE),
    help_key(HOTKEY_TEST, HELP_DESC_TEST_DEVICE),
    help_key(HOTKEY_ESC, HELP_DESC_CANCEL),
];
pub const HELP_TUNE: &[HelpBinding] = &[
    help_key(HOTKEY_MOVE, HELP_DESC_FIELD),
    help_key(HOTKEY_CYCLE, HELP_DESC_NUDGE),
    help_key(HOTKEY_SPACE, HELP_DESC_TOGGLE),
    help_key(HOTKEY_UNSET, HELP_DESC_UNSET),
    help_key(HOTKEY_SAVE, HELP_DESC_SAVE),
    help_key(HOTKEY_TEST, HELP_DESC_TEST_DEVICE),
    help_key(HOTKEY_APPLY, HELP_DESC_APPLY),
    help_key(HOTKEY_CALIBRATE, HELP_DESC_CALIBRATE),
    help_key(HOTKEY_ESC, HELP_DESC_BACK),
];
pub const HELP_SEAT_SWEEP: &[HelpBinding] = &[
    help_key(HOTKEY_MOVE, HELP_DESC_FIELD),
    help_key(HOTKEY_CYCLE, HELP_DESC_CYCLE),
    help_key(HOTKEY_ENTER, HELP_DESC_TYPE),
    help_key(HOTKEY_SAVE, HELP_DESC_SWEEP),
    help_key(HOTKEY_CALIBRATE, HELP_DESC_CHECK_PHYPOX),
    help_key(HOTKEY_ESC, HELP_DESC_BACK),
];
pub const HELP_CONFIRM: &[HelpBinding] = &[
    help_key(HOTKEY_CONFIRM, HELP_DESC_CONFIRM),
    help_key(HOTKEY_CANCEL, HELP_DESC_CANCEL),
];
pub const HELP_TEMPLATES: &[HelpBinding] = &[
    help_key(HOTKEY_MOVE, HELP_DESC_TEMPLATE),
    help_key(HOTKEY_ACTIVATE, HELP_DESC_CONFIRM),
    help_key(HOTKEY_ESC, HELP_DESC_BACK),
];
pub const HELP_BACK: &[HelpBinding] = &[
    help_key(HOTKEY_ESC, HELP_DESC_BACK),
    help_key(HOTKEY_QUIT, HELP_DESC_QUIT),
];
pub const HELP_FLAGS: &[HelpBinding] = &[
    help_key(HOTKEY_MOVE, HELP_DESC_FIELD),
    help_key(HOTKEY_CYCLE, HELP_DESC_CYCLE),
    help_key(HOTKEY_UNSET, HELP_DESC_UNSET),
    help_key(HOTKEY_SAVE, HELP_DESC_SAVE),
    help_key(HOTKEY_ESC, HELP_DESC_CANCEL),
];
pub const HELP_SIMD: &[HelpBinding] = &[
    help_key(HOTKEY_COLUMNS, HELP_DESC_COLUMNS),
    help_key(HOTKEY_MOVE, HELP_DESC_ROWS),
    help_key(HOTKEY_ACTIVATE, HELP_DESC_TELEMETRY_SOURCE),
    help_key(HOTKEY_ADD, HELP_DESC_ADD),
    help_key(HOTKEY_DELETE, HELP_DESC_DELETE),
    help_key(HOTKEY_SAVE, HELP_DESC_SAVE),
    help_key(HOTKEY_ESC, HELP_DESC_BACK),
];
pub const HELP_LUA: &[HelpBinding] = &[
    help_key(HOTKEY_MOVE, HELP_DESC_TEMPLATE),
    help_key(HOTKEY_ACTIVATE, HELP_DESC_LUA_COPY),
    help_key(HOTKEY_ESC, HELP_DESC_BACK),
];
pub const HELP_TACH: &[HelpBinding] = &[
    help_key(HOTKEY_MOVE, HELP_DESC_FIELD),
    help_key(HOTKEY_CYCLE, HELP_DESC_NUDGE),
    help_key(HOTKEY_ENTER, HELP_DESC_TACH_XML),
    help_key(HOTKEY_ESC, HELP_DESC_BACK),
];
pub const HELP_TYRES: &[HelpBinding] = &[
    help_key(HOTKEY_MOVE, HELP_DESC_CAR),
    help_key(HOTKEY_ADD, HELP_DESC_ADD),
    help_key(HOTKEY_DELETE, HELP_DESC_DELETE),
    help_key(HOTKEY_SAVE, HELP_DESC_SAVE),
    help_key(HOTKEY_ESC, HELP_DESC_BACK),
];
pub const HELP_RAW: &[HelpBinding] = &[
    help_note(HELP_DESC_RAW),
    help_key(HOTKEY_ESC, HELP_DESC_BACK),
    help_key(HOTKEY_QUIT, HELP_DESC_QUIT),
];
pub const PROFILE_HELP: &[HelpBinding] = &[
    help_key(HOTKEY_ADD, HELP_DESC_ADD_PROFILE),
    help_key(HOTKEY_DUP, HELP_DESC_DUP_PROFILE),
    help_key(HOTKEY_SAVE_ENTER, HELP_DESC_SAVE),
    help_key(HOTKEY_ESC, HELP_DESC_CANCEL),
];
pub const CONFIRM_DELETE_DEVICE: &str = "Delete this device? y/n";
pub const CONFIRM_DELETE_PROFILE: &str = "Delete this profile? y/n";
pub const CONFIRM_RESTART: &str = "Restart play to apply? y/n";
pub const CONFIRM_TEMPLATE: &str = "Insert this template into the current profile? y/n";
pub const CONFIRM_DISCARD_UNSAVED: &str = "Unsaved changes. Discard without saving? y/n";
pub const CONFIRM_APPLY_TACTILE: &str = "Apply automatic tactile filter? Writes the PipeWire drop-in, points matching Sound devices at cargopit_tactile, and reloads. y/n";
pub const SIMD_EMPTY: &str = "No simd.config — press a to create from the simapi example.";
pub const FLAG_LOG_DEFAULT: &str = "(default)";
pub const FIELD_UNSET: &str = "(unset)";

pub const LAYOUT_HEADER_HEIGHT: u16 = 2;
pub const LAYOUT_TAB_HEIGHT: u16 = LAYOUT_HEADER_HEIGHT;
pub const LAYOUT_STATUS_HEIGHT: u16 = 1;
pub const LAYOUT_HINT_HEIGHT: u16 = 1;
pub const LAYOUT_HELP_HEIGHT: u16 = 1;
pub const LAYOUT_BORDER_LINES: u16 = 2;
pub const LAYOUT_DASHBOARD_PIPELINE_HEIGHT: u16 = 7;
pub const LAYOUT_DASHBOARD_SPLIT_LEFT: u16 = 55;
pub const LAYOUT_DASHBOARD_SPLIT_RIGHT: u16 = 45;
pub const LAYOUT_TELEMETRY_SPLIT_LEFT: u16 = 50;
pub const LAYOUT_TELEMETRY_SPLIT_RIGHT: u16 = 50;
pub const LAYOUT_TELEMETRY_SUMMARY_HEIGHT: u16 = 11;
pub const LAYOUT_FORM_DIAGRAM_WIDTH: u16 = 34;
pub const LAYOUT_FORM_LIST_MIN: u16 = LIST_HIGHLIGHT_WIDTH
    + FIELD_LABEL_WIDTH as u16
    + FORM_VALUE_WIDTH
    + FORM_WIDGET_WIDTH
    + FORM_COL_SPACING * FORM_COL_GAPS
    + LAYOUT_BORDER_LINES;
pub const LAYOUT_FORM_HELP_HEIGHT: u16 = 8;
pub const LAYOUT_FORM_TEST_MIN_HEIGHT: u16 = 10;
pub const LAYOUT_FORM_DIAGRAM_MIN_HEIGHT: u16 = 6;
pub const LAYOUT_TUNE_LOG_HEIGHT: u16 = 6;
/// Side-by-side test logs need at least the old side-column width.
pub const LAYOUT_TUNE_LOG_MIN_WIDTH: u16 = LAYOUT_FORM_DIAGRAM_WIDTH;
pub const LAYOUT_TYRE_DIAGRAM_WIDTH: u16 = 28;
pub const LAYOUT_CONFIRM_WIDTH: u16 = 56;
pub const LAYOUT_CONFIRM_HEIGHT: u16 = 5;
pub const LAYOUT_CONFIRM_FILTER_WIDTH: u16 = 64;
pub const LAYOUT_CONFIRM_FILTER_HEIGHT: u16 = 8;
pub const LAYOUT_SEAT_SWEEP_LOG_HEIGHT: u16 = 8;
pub const LAYOUT_SEAT_SWEEP_LOG_MIN: u16 = 3;
pub const LIST_HIGHLIGHT_SYMBOL: &str = "▸ ";
pub const LIST_HIGHLIGHT_WIDTH: u16 = 2;
pub const MOTOR_SLOT_COUNT: usize = 4;
pub const ACTION_COLUMN_WIDTH: usize = 10;
pub const LABEL_YES: &str = "yes";
pub const LABEL_NO: &str = "no";
pub const FLAG_LABEL_VERBOSITY: &str = "verbosity";
pub const FLAG_LABEL_DISABLE_AUDIO: &str = "disable_audio";
pub const FLAG_LABEL_UDP: &str = "udp";
pub const FLAG_LABEL_FPS: &str = "fps";
pub const FLAG_LABEL_LOG: &str = "log file";
pub const FLAG_FIELD_VERBOSITY: usize = 0;
pub const FLAG_FIELD_DISABLE_AUDIO: usize = 1;
pub const FLAG_FIELD_UDP: usize = 2;
pub const FLAG_FIELD_FPS: usize = 3;
pub const FLAG_FIELD_LOG: usize = 4;
pub const FLAG_FIELD_COUNT: usize = 5;
pub const FLAG_HELP: [&str; FLAG_FIELD_COUNT] = [
    "Play/test log verbosity for this sim. 0 is quiet, 1 is -v, 2 is -vv.",
    "Pass --disable_audio so play/test skip PulseAudio output.",
    "Pass --udp to force UDP telemetry when the sim supports it.",
    "Pass --fps to override the telemetry rate. Unset keeps the 60 fps default. Raise device fps too.",
    "Pass --log with a file path. Unset writes to the default cache log.",
];
pub const TITLE_NO_PROFILES: &str = "No profiles";
pub const LABEL_GROUPS: &str = "groups";
pub const TACH_LABEL_MAX_REVS: &str = "max revs";
pub const TACH_LABEL_OUTPUT: &str = "output XML";
pub const TACH_FIELD_MAX_REVS: usize = 0;
pub const TACH_FIELD_GRANULARITY: usize = 1;
pub const TACH_FIELD_OUTPUT: usize = 2;
pub const TACH_FIELD_COUNT: usize = 3;
pub const EDIT_CURSOR: &str = "█";

pub const BUNDLED_LUA: &[&str] = &[
    "basic_rpms.lua",
    "rpms_and_flags.lua",
    "rpms_and_radar.lua",
    "car_radar.lua",
    "custom.lua",
    "neo.lua",
];

pub const LAYOUT_SIMD_TABLE_MIN: u16 = 6;
pub const LAYOUT_SIMD_HELP_HEIGHT: u16 = 5;
pub const SIMD_PAGE_ROWS: usize = 8;

pub const SIMULATOR_API_TEST: u8 = 0;
pub const SIMULATOR_API_ASSETTO_CORSA: u8 = 1;
pub const SIMULATOR_API_RFACTOR2: u8 = 2;
pub const SIMULATOR_API_PROJECTCARS2: u8 = 3;
pub const SIMULATOR_API_SCS_TRUCKSIM2: u8 = 4;
pub const SIMULATOR_API_OUTSIM: u8 = 5;
pub const SIMULATOR_API_DIRT_RALLY_2: u8 = 6;
pub const SIMULATOR_EXE_DIRT_RALLY_2: u64 = 690790;
pub const SIMULATOR_EXE_ASSETTO_CORSA_RALLY: u64 = 3917090;
pub const SIM_EXE_ACR: &str = "acr.exe";
pub const SIMULATOR_API_F1_2018: u8 = 7;
pub const SIMULATOR_API_RACE_ROOM: u8 = 8;
pub const SIMULATOR_API_FORZA: u8 = 9;
pub const SIMULATOR_API_LMU: u8 = 10;
pub const SIMULATOR_API_WRECKFEST2: u8 = 11;
pub const SIMULATOR_API_RBR: u8 = 12;
pub const SIMULATOR_API_LABELS: &[(u8, &str)] = &[
    (SIMULATOR_API_TEST, LABEL_TEST),
    (SIMULATOR_API_ASSETTO_CORSA, "Assetto Corsa"),
    (SIMULATOR_API_RFACTOR2, "rFactor 2"),
    (SIMULATOR_API_PROJECTCARS2, "Project CARS 2"),
    (SIMULATOR_API_SCS_TRUCKSIM2, "SCS Truck Sim"),
    (SIMULATOR_API_OUTSIM, "OutSim"),
    (SIMULATOR_API_DIRT_RALLY_2, "DiRT Rally 2"),
    (SIMULATOR_API_F1_2018, "F1"),
    (SIMULATOR_API_RACE_ROOM, "RaceRoom"),
    (SIMULATOR_API_FORZA, "Forza"),
    (SIMULATOR_API_LMU, "Le Mans Ultimate"),
    (SIMULATOR_API_WRECKFEST2, "Wreckfest 2"),
    (SIMULATOR_API_RBR, "Richard Burns Rally"),
];

pub const SETTINGS_INDEX_FLAGS: usize = 0;
pub const SETTINGS_INDEX_SIMD: usize = 1;
pub const SETTINGS_INDEX_LUA: usize = 2;
pub const SETTINGS_INDEX_TACH: usize = 3;
pub const SETTINGS_INDEX_SEAT_SWEEP: usize = 4;
pub const SETTINGS_INDEX_TYRES: usize = 5;
pub const SETTINGS_INDEX_DIAGNOSTICS: usize = 6;
pub const SETTINGS_INDEX_RAW: usize = 7;
pub const SETTINGS_ITEM_COUNT: usize = 8;
pub const SETTINGS_ITEMS: [&str; SETTINGS_ITEM_COUNT] = [
    "Play / test flags",
    "simd.config",
    "Lua scripts",
    "Tachometer calibration",
    "Bass shaker calibration",
    "Tyre diameters",
    "Diagnostics",
    "Raw cargopit.config (read-only)",
];
pub const SETTINGS_ITEM_HELP: [&str; SETTINGS_ITEM_COUNT] = [
    "Play/test flags for the sim that is currently playing. Device profiles stay shared across games.",
    "Edit simd.config so simd can find and map each simulator. The live title is selected automatically.",
    "Copy bundled Lua templates into ~/.config/cargopit for custom serial devices.",
    "Generate a Revburner tachometer XML profile with max revs and granularity.",
    "Play a sine sweep on the shaker sink and record the seat with phyphox, then apply an automatic tactile filter.",
    "Per-car tyre diameters used by slip, lock, and suspension effects.",
    "Host checks: binaries, udev group membership, and SIMAPI shared memory.",
    "Read-only view of the last on-disk cargopit.config. Saving a profile rewrites it.",
];

pub const SEAT_SWEEP_FIELD_URL: usize = 0;
pub const SEAT_SWEEP_FIELD_SINK: usize = 1;
pub const SEAT_SWEEP_FIELD_COUNT: usize = 2;
pub const SEAT_SWEEP_LABEL_URL: &str = "phyphox URL";
pub const SEAT_SWEEP_LABEL_SINK: &str = "amplifier sink";
pub const SEAT_SWEEP_LABEL_STATUS: &str = "status";
pub const SEAT_SWEEP_LABEL_WIDTH: usize = 16;
pub const SEAT_SWEEP_URL_HINT: &str = "http://PHONE_IP:8080";
pub const TITLE_SEAT_SWEEP_LOG: &str = "phyphox / sweep log";
pub const SEAT_SWEEP_STATUS_IDLE: &str = "Idle — c checks phyphox, s runs the sweep";
pub const SEAT_SWEEP_STATUS_CHECK: &str = "Checking phyphox…";
pub const SEAT_SWEEP_STATUS_CHECKED: &str = "phyphox reachable";
pub const SEAT_SWEEP_STATUS_RUN: &str = "Sweep running — keep the phone on the seat";
pub const SEAT_SWEEP_STATUS_MEASURED: &str = "Sweep finished";
pub const SEAT_SWEEP_STATUS_FAILED: &str = "Sweep failed";
pub const SEAT_SWEEP_STATUS_STOPPED: &str = "Sweep stopped";
pub const MSG_SEAT_SWEEP_BUSY: &str = "A phyphox sweep is already running";
pub const MSG_SEAT_SWEEP_NEED_URL: &str = "Set the phyphox remote URL first";
pub const MSG_SEAT_SWEEP_NEED_SINK: &str = "Select the tactile amplifier sink";
pub const MSG_SEAT_SWEEP_SPAWN: &str = "start seat sweep";
pub const MSG_SEAT_SWEEP_NO_CSV: &str = "No seat-sweep CSV; run the sweep first";
pub const MSG_SEAT_SWEEP_NOT_SOUND: &str = "Seat calibration is for Sound devices";
pub const MSG_FILTERCHAIN_SPAWN: &str = "fit tactile filter-chain";
pub const MSG_FILTERCHAIN_FAILED: &str = "filter-chain generator failed";
pub const MSG_PIPEWIRE_RESTART_FAILED: &str = "PipeWire restart failed; restart it, then Apply";
pub const MSG_TACTILE_APPLIED: &str = "Applied cargopit_tactile filter";
pub const MSG_SEAT_SWEEP_SAVED_CSV: &str = "Sweep CSV saved; filter not applied";
pub const PYTHON_BIN: &str = "python3";
pub const PYTHON_FALLBACK: &str = "/usr/bin/python3";
pub const CSV_FREQUENCY: &str = "frequency_hz";
pub const CSV_TRANSFER: &str = "transfer_db";
pub const TOOLS_DIRNAME: &str = "tools";
pub const HAPTICS_DIRNAME: &str = "haptics";
pub const SEAT_SWEEP_PY: &str = "seat_sweep.py";
pub const FILTERCHAIN_PY: &str = "fr_to_filterchain.py";
pub const ENV_CARGOPIT_SEAT_SWEEP: &str = "CARGOPIT_SEAT_SWEEP";
pub const ENV_CARGOPIT_FILTERCHAIN: &str = "CARGOPIT_FILTERCHAIN";
pub const ENV_CARGOPIT_SYSTEMCTL: &str = "CARGOPIT_SYSTEMCTL";
pub const PIPEWIRE_DIRNAME: &str = "pipewire";
pub const PIPEWIRE_CONF_D: &str = "pipewire.conf.d";
pub const TACTILE_CONF_NAME: &str = "cargopit-tactile.conf";
pub const TACTILE_SINK_NAME: &str = "cargopit_tactile";
pub const SEAT_SWEEP_CSV_NAME: &str = "seat-sweep.csv";
pub const FLAG_PHYPOX: &str = "--phyphox";
pub const FLAG_SINK: &str = "--sink";
pub const FLAG_OUTPUT: &str = "--output";
pub const FLAG_CHECK: &str = "--check";
pub const FLAG_TARGET_SINK: &str = "--target-sink";
pub const FLAG_CHANNELS: &str = "--channels";
pub const SYSTEMCTL_BIN: &str = "systemctl";
pub const SYSTEMCTL_USER: &str = "--user";
pub const SYSTEMCTL_RESTART: &str = "restart";
pub const PIPEWIRE_UNIT: &str = "pipewire";

pub const PHASE_IDLE: &str = "idle";
pub const PHASE_SEARCHING: &str = "searching";
pub const PHASE_MAPPING: &str = "mapping";
pub const PHASE_RELEASE: &str = "release";
pub const PHASE_PAUSED: &str = "paused";
pub const PHASE_TEST: &str = "test";
pub const PHASE_EXITING: &str = "exiting";
pub const LAYOUT_RIG_LIST_MIN: u16 = LAYOUT_FORM_DIAGRAM_WIDTH;
pub const LAYOUT_RIG_SIDE_WIDTH: u16 = LAYOUT_FORM_LIST_MIN;
pub const LAYOUT_RIG_SPLIT_MIN: u16 = LAYOUT_RIG_LIST_MIN + LAYOUT_RIG_SIDE_WIDTH;
pub const LAYOUT_RIG_READS_HEIGHT: u16 = 6;
pub const LAYOUT_RIG_DIAGRAM_HEIGHT: u16 = 5;
pub const LAYOUT_RIG_LIST_MIN_HEIGHT: u16 = 4;
pub const RIG_NAME_WIDTH: usize = 12;
pub const RIG_HEADER_GAP: &str = "  ";
pub const LABEL_READS: &str = "reads";
pub const RIG_FOCUS_MARK: &str = "▸ ";
