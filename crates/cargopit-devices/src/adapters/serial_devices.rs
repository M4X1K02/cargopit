use super::*;
const ARDUINO_CUSTOM_LED_TOTAL: i64 = 0;

use super::lua::*;
struct ShiftLights {
    port: SerialPort,
    lights: i32,
}

impl DeviceAdapter for ShiftLights {
    fn tick(&mut self, frame: &Telemetry, _now_ns: u64) -> Vec<InitNotice> {
        let lights = self.lights;
        let lit = serial::shiftlights_byte(frame.rpms(), frame.maxrpm(), lights);
        let mut notices = vec![
            notice(
                Level::Trace,
                messages::shiftlights_lit_message(i32::from(lit)),
            ),
            notice(
                Level::Trace,
                messages::arduino_copy_message(serial::SHIFT_PACKET_LEN),
            ),
        ];
        notices.extend(self.port.write(&[lit]));
        notices
    }

    fn serial_port(&self) -> Option<&SerialPort> {
        Some(&self.port)
    }

    fn close(&mut self, notices: &mut Vec<InitNotice>) {
        self.port.close(notices);
    }
}

fn shiftlights_entry(entry: &DeviceEntry) -> bool {
    if entry_kind(entry) != DeviceKind::Serial {
        return false;
    }
    let kind = entry.get_str(keys::KEY_TYPE).unwrap_or("");
    names::lookup(names::SERIAL_TYPES, kind) == Some(names::SUBTYPE_SHIFT_LIGHTS)
}
fn consider_shiftlights(
    entry: &DeviceEntry,
    slot: i32,
    id: i32,
    disable_audio: bool,
    ports: &mut PortFactory<'_>,
) -> Considered {
    if let Some(skip) = device_skip(entry, disable_audio) {
        return skipped(Vec::new(), skip, slot);
    }
    let path = device_port(entry);
    let configured = entry.get_i64(keys::KEY_BAUD).unwrap_or(keys::BAUD_DEFAULT);
    let lights = config_i32(
        entry
            .get_i64(keys::KEY_NUMLIGHTS)
            .unwrap_or(keys::NUMLIGHTS_DEFAULT),
    );
    let notices = serial_lookup_notices(
        &path,
        configured,
        names::SUBTYPE_SHIFT_LIGHTS,
        messages::MSG_SHIFTLIGHTS_INIT.to_string(),
    );
    let baud = serial_baud(configured);
    let opened = ports.open_serial(&path, baud);
    match accept_serial(notices, opened, &path, baud) {
        AcceptedSerial::Ready { notices, port } => {
            shiftlights_ready(entry, id, notices, port, lights)
        }
        AcceptedSerial::Rejected(rejected) => *rejected,
    }
}
fn shiftlights_ready(
    entry: &DeviceEntry,
    id: i32,
    notices: Vec<InitNotice>,
    port: SerialPort,
    lights: i32,
) -> Considered {
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(
            entry,
            id,
            Box::new(ShiftLights { port, lights }),
        )),
    }
}
struct SimWind {
    port: SerialPort,
    fanpower: f64,
}

impl DeviceAdapter for SimWind {
    fn tick(&mut self, frame: &Telemetry, _now_ns: u64) -> Vec<InitNotice> {
        let fanpower = self.fanpower;
        let report = serial::simwind_report(frame.velocity(), fanpower);
        let mph = i32::from(report[serial::SIMWIND_BYTE_SPEED]);
        let fan = i32::from(report[serial::SIMWIND_BYTE_FAN]);
        let mut notices = vec![
            notice(Level::Trace, messages::simwind_speed_message(mph)),
            notice(Level::Trace, messages::simwind_fan_message(fan, fanpower)),
            notice(
                Level::Trace,
                messages::arduino_copy_message(serial::SIMWIND_PACKET_LEN),
            ),
        ];
        notices.extend(self.port.write(&report));
        notices
    }

    fn serial_port(&self) -> Option<&SerialPort> {
        Some(&self.port)
    }

    fn close(&mut self, notices: &mut Vec<InitNotice>) {
        self.port.close(notices);
    }
}

fn simwind_entry(entry: &DeviceEntry) -> bool {
    if entry_kind(entry) != DeviceKind::Serial {
        return false;
    }
    let kind = entry.get_str(keys::KEY_TYPE).unwrap_or("");
    names::lookup(names::SERIAL_TYPES, kind) == Some(names::SUBTYPE_SIM_WIND)
}
fn consider_simwind(
    entry: &DeviceEntry,
    slot: i32,
    id: i32,
    disable_audio: bool,
    ports: &mut PortFactory<'_>,
) -> Considered {
    if let Some(skip) = device_skip(entry, disable_audio) {
        return skipped(Vec::new(), skip, slot);
    }
    let path = device_port(entry);
    let configured = entry.get_i64(keys::KEY_BAUD).unwrap_or(keys::BAUD_DEFAULT);
    let fanpower = entry
        .get_f64(keys::KEY_FANPOWER)
        .unwrap_or(keys::FANPOWER_DEFAULT);
    let notices = serial_lookup_notices(
        &path,
        configured,
        names::SUBTYPE_SIM_WIND,
        messages::simwind_init_message(fanpower),
    );
    let baud = serial_baud(configured);
    let opened = ports.open_serial(&path, baud);
    match accept_serial(notices, opened, &path, baud) {
        AcceptedSerial::Ready { notices, port } => {
            simwind_ready(entry, id, notices, port, fanpower)
        }
        AcceptedSerial::Rejected(rejected) => *rejected,
    }
}
fn simwind_ready(
    entry: &DeviceEntry,
    id: i32,
    notices: Vec<InitNotice>,
    port: SerialPort,
    fanpower: f64,
) -> Considered {
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(
            entry,
            id,
            Box::new(SimWind { port, fanpower }),
        )),
    }
}
struct ArduinoHaptic {
    port: SerialPort,
    haptic: SerialHaptic,
}

impl DeviceAdapter for ArduinoHaptic {
    fn tick(&mut self, frame: &Telemetry, now_ns: u64) -> Vec<InitNotice> {
        let tick = self.haptic.tick(frame, now_ns);
        let mut notices = serial_haptic_tick_notices(&tick);
        notices.extend(self.port.write(&tick.step.packet));
        notices
    }

    fn release(&mut self, _now_ns: u64) -> Vec<InitNotice> {
        let mut notices = self.port.write(&serial::haptic_stop_packet());
        notices.push(notice(Level::Info, messages::MSG_SERIAL_HAPTIC_ZERO));
        notices
    }

    fn serial_port(&self) -> Option<&SerialPort> {
        Some(&self.port)
    }

    fn close(&mut self, notices: &mut Vec<InitNotice>) {
        self.port.close(notices);
    }

    fn shutdown_order(&self) -> Option<ShutdownOrder> {
        Some(ShutdownOrder::SerialHaptic)
    }
}

fn serial_haptic_entry(entry: &DeviceEntry) -> bool {
    if entry_kind(entry) != DeviceKind::Serial {
        return false;
    }
    let kind = entry.get_str(keys::KEY_TYPE).unwrap_or("");
    names::lookup(names::SERIAL_TYPES, kind) == Some(names::SUBTYPE_SERIAL_HAPTIC)
}
fn consider_serial_haptic(
    entry: &DeviceEntry,
    slot: i32,
    id: i32,
    disable_audio: bool,
    supports_haptics: bool,
    ports: &mut PortFactory<'_>,
) -> Considered {
    if let Some(skip) = device_skip(entry, disable_audio) {
        return skipped(Vec::new(), skip, slot);
    }
    let mut notices = serial_preamble(
        names::SUBTYPE_SERIAL_HAPTIC,
        messages::MSG_SERIAL_HAPTIC_INIT.to_string(),
    );
    if !supports_haptics {
        return serial_rejected(notices, messages::UNSUPPORTED_SIM_FEATURE);
    }
    let effect_id = device_effect(entry).unwrap_or(names::EFFECT_ENGINE);
    notices.extend(csl_haptic_notices(entry, effect_id));
    let path = device_port(entry);
    let configured = entry.get_i64(keys::KEY_BAUD).unwrap_or(keys::BAUD_DEFAULT);
    notices.extend(serial_open_head(&path, configured));
    let baud = serial_baud(configured);
    let haptic = serial_haptic_from(entry, effect_id);
    let opened = ports.open_serial(&path, baud);
    match accept_serial(notices, opened, &path, baud) {
        AcceptedSerial::Ready { notices, port } => {
            serial_haptic_ready(entry, id, notices, port, haptic)
        }
        AcceptedSerial::Rejected(rejected) => *rejected,
    }
}
fn serial_haptic_ready(
    entry: &DeviceEntry,
    id: i32,
    notices: Vec<InitNotice>,
    port: SerialPort,
    haptic: SerialHaptic,
) -> Considered {
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(
            entry,
            id,
            Box::new(ArduinoHaptic { port, haptic }),
        )),
    }
}
fn serial_haptic_from(entry: &DeviceEntry, effect_id: i32) -> SerialHaptic {
    SerialHaptic {
        effect: csl_effect(entry, effect_id),
        effect_id,
        ampfactor: entry
            .get_f64(keys::KEY_AMPFACTOR)
            .unwrap_or(keys::AMPFACTOR_DEFAULT),
        motor: configured_motor(entry),
        state: serial::SerialHapticState::new(),
    }
}
struct SerialHaptic {
    effect: Option<HapticEffect>,
    effect_id: i32,
    ampfactor: f64,
    motor: u32,
    state: serial::SerialHapticState,
}
struct SerialHapticTick {
    step: serial::SerialHapticStep,
    effect_id: i32,
    raw: f64,
    ampfactor: f64,
    traces: Vec<HapticTrace>,
}
impl SerialHaptic {
    fn tick(&mut self, frame: &Telemetry, now_ns: u64) -> SerialHapticTick {
        let played = self.raw_play(frame, now_ns);
        let step = self.state.tick(played.value, self.ampfactor, self.motor);
        SerialHapticTick {
            step,
            effect_id: self.effect_id,
            raw: played.value,
            ampfactor: self.ampfactor,
            traces: played.traces,
        }
    }

    fn raw_play(&mut self, frame: &Telemetry, now_ns: u64) -> HapticPlay {
        let Some(effect) = self.effect.as_mut() else {
            return HapticPlay {
                value: HAPTIC_STATE_IDLE,
                traces: Vec::new(),
            };
        };
        let clock = VirtualClock::from_monotonic_ns(now_ns);
        effect.play_with_clock_traced(frame, &clock)
    }
}
fn serial_haptic_tick_notices(tick: &SerialHapticTick) -> Vec<InitNotice> {
    let mut notices = vec![notice(
        Level::Trace,
        messages::MSG_SERIAL_HAPTIC_UPDATING.to_string(),
    )];
    notices.extend(haptic_notices(&tick.traces));
    for channel in tick.step.channels.into_iter().flatten() {
        notices.push(notice(
            Level::Trace,
            messages::serial_haptic_channel_message(
                tick.effect_id,
                i32::from(channel.speed),
                channel.motor,
                tick.raw,
                tick.ampfactor,
            ),
        ));
    }
    notices.push(notice(
        Level::Trace,
        messages::arduino_copy_message(serial::HAPTIC_PACKET_LEN),
    ));
    notices
}
struct CustomArduino {
    port: SerialPort,
    lua: Option<LuaHost>,
}

impl DeviceAdapter for CustomArduino {
    fn tick(&mut self, frame: &Telemetry, _now_ns: u64) -> Vec<InitNotice> {
        let painted = script_colors(self.lua.as_mut(), frame, ARDUINO_CUSTOM_LED_TOTAL);
        if let Some(detail) = painted.failure.as_deref() {
            eprintln!("{}", messages::lua_call_failed_message(detail));
        }
        let mut notices = lua_led_notices(&painted);
        let Some(message) = painted.message else {
            return notices;
        };
        notices.extend(self.port.write_message(&message));
        notices
    }

    fn close_script(&mut self, _notices: &mut Vec<InitNotice>) {
        self.lua.take();
    }

    fn serial_port(&self) -> Option<&SerialPort> {
        Some(&self.port)
    }

    fn close(&mut self, notices: &mut Vec<InitNotice>) {
        self.port.close(notices);
    }
}

fn arduino_custom_entry(entry: &DeviceEntry) -> bool {
    if entry_kind(entry) != DeviceKind::Serial {
        return false;
    }
    let kind = entry.get_str(keys::KEY_TYPE).unwrap_or("");
    names::lookup(names::SERIAL_TYPES, kind) == Some(names::SUBTYPE_ARDUINO_CUSTOM)
}
fn consider_arduino_custom(
    entry: &DeviceEntry,
    slot: i32,
    id: i32,
    disable_audio: bool,
    ports: &mut PortFactory<'_>,
) -> Considered {
    if let Some(skip) = device_skip(entry, disable_audio) {
        return skipped(Vec::new(), skip, slot);
    }
    let path = device_port(entry);
    let configured = entry.get_i64(keys::KEY_BAUD).unwrap_or(keys::BAUD_DEFAULT);
    let Some(script) = device_script_path(entry) else {
        return arduino_custom_without_script(&path, configured);
    };
    let notices = serial_lookup_notices(
        &path,
        configured,
        names::SUBTYPE_ARDUINO_CUSTOM,
        messages::MSG_ARDUINO_CUSTOM_INIT.to_string(),
    );
    let baud = serial_baud(configured);
    let opened = ports.open_serial(&path, baud);
    let (notices, port) = match accept_serial(notices, opened, &path, baud) {
        AcceptedSerial::Ready { notices, port } => (notices, port),
        AcceptedSerial::Rejected(rejected) => return *rejected,
    };
    load_arduino_script(entry, id, notices, port, script)
}
fn arduino_custom_ready(
    entry: &DeviceEntry,
    id: i32,
    notices: Vec<InitNotice>,
    port: SerialPort,
    host: LuaHost,
) -> Considered {
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(
            entry,
            id,
            Box::new(CustomArduino {
                port,
                lua: Some(host),
            }),
        )),
    }
}
fn arduino_custom_without_script(path: &str, configured: i64) -> Considered {
    let mut notices = serial_preamble(
        names::SUBTYPE_ARDUINO_CUSTOM,
        messages::MSG_ARDUINO_CUSTOM_INIT.to_string(),
    );
    notices.push(notice(Level::Info, messages::MSG_SERIAL_START));
    notices.push(notice(
        Level::Info,
        messages::serial_init_port_message(path, configured),
    ));
    serial_rejected(notices, messages::SERIAL_OPEN_ERROR)
}
fn load_arduino_script(
    entry: &DeviceEntry,
    id: i32,
    mut notices: Vec<InitNotice>,
    port: SerialPort,
    script: PathBuf,
) -> Considered {
    notices.push(notice(Level::Info, messages::MSG_SIMLED_LUA_INIT));
    match LuaHost::load_file(&script, LuaLedMode::Serial) {
        Ok(host) => {
            notices.push(notice(Level::Info, messages::MSG_SIMLED_LUA_OK));
            arduino_custom_ready(entry, id, notices, port, host)
        }
        Err(detail) => {
            eprintln!("{}", messages::lua_load_failed_message(&detail));
            reject_opened_serial(port, notices)
        }
    }
}

pub(super) const SHIFTLIGHTS: Family = Family {
    matches: shiftlights_entry,
    open: |entry, o, ports, _pulse| {
        consider_shiftlights(entry, o.slot, o.id, o.disable_audio, ports)
    },
};

pub(super) const SIMWIND: Family = Family {
    matches: simwind_entry,
    open: |entry, o, ports, _pulse| consider_simwind(entry, o.slot, o.id, o.disable_audio, ports),
};

pub(super) const SERIAL_HAPTIC: Family = Family {
    matches: serial_haptic_entry,
    open: |entry, o, ports, _pulse| {
        consider_serial_haptic(
            entry,
            o.slot,
            o.id,
            o.disable_audio,
            o.supports_haptics,
            ports,
        )
    },
};

pub(super) const ARDUINO_CUSTOM: Family = Family {
    matches: arduino_custom_entry,
    open: |entry, o, ports, _pulse| {
        consider_arduino_custom(entry, o.slot, o.id, o.disable_audio, ports)
    },
};
