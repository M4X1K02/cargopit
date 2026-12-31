use super::*;

use super::lua::*;
struct SimLedAdapter {
    port: SerialPort,
    settings: SimLed,
}

impl DeviceAdapter for SimLedAdapter {
    fn tick(&mut self, frame: &Telemetry, _now_ns: u64) -> Vec<InitNotice> {
        let settings = self.settings;
        let Some(report) = serial::simled_report(
            frame.rpms(),
            frame.maxrpm(),
            settings.total,
            settings.startled,
            settings.endled,
        ) else {
            return Vec::new();
        };
        let mut notices = vec![notice(
            Level::Trace,
            messages::shiftlights_lit_message(report.lit),
        )];
        notices.extend(self.port.write(&report.bytes));
        notices
    }
    fn release(&mut self, _now_ns: u64) -> Vec<InitNotice> {
        let Some(packet) = serial::simled_blank(self.settings.total) else {
            return Vec::new();
        };
        self.port.write(&packet)
    }

    fn serial_port(&self) -> Option<&SerialPort> {
        Some(&self.port)
    }

    fn close(&mut self, notices: &mut Vec<InitNotice>) {
        self.port.close(notices);
    }

    fn shutdown_order(&self) -> Option<ShutdownOrder> {
        Some(ShutdownOrder::SimLed)
    }
}

fn simled_entry(entry: &DeviceEntry) -> bool {
    if entry_kind(entry) != DeviceKind::Serial || simled_script(entry) {
        return false;
    }
    let kind = entry.get_str(keys::KEY_TYPE).unwrap_or("");
    names::lookup(names::SERIAL_TYPES, kind) == Some(names::SUBTYPE_SIMLED)
}
fn consider_simled(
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
    let simled = SimLed {
        total: config_i32(
            entry
                .get_i64(keys::KEY_NUMLEDS)
                .unwrap_or(keys::NUMLEDS_DEFAULT),
        ),
        startled: config_i32(
            entry
                .get_i64(keys::KEY_STARTLED)
                .unwrap_or(keys::STARTLED_DEFAULT),
        ),
        endled: config_i32(
            entry
                .get_i64(keys::KEY_ENDLED)
                .unwrap_or(keys::ENDLED_DEFAULT),
        ),
    };
    let notices = serial_lookup_notices(
        &path,
        configured,
        names::SUBTYPE_SIMLED,
        messages::MSG_SIMLED_INIT.to_string(),
    );
    let baud = serial_baud(configured);
    let opened = ports.open_serial(&path, baud);
    match accept_serial(notices, opened, &path, baud) {
        AcceptedSerial::Ready { notices, port } => simled_ready(entry, id, notices, port, simled),
        AcceptedSerial::Rejected(rejected) => *rejected,
    }
}
fn simled_ready(
    entry: &DeviceEntry,
    id: i32,
    notices: Vec<InitNotice>,
    port: SerialPort,
    simled: SimLed,
) -> Considered {
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(
            entry,
            id,
            Box::new(SimLedAdapter {
                port,
                settings: simled,
            }),
        )),
    }
}
#[derive(Clone, Copy)]
struct SimLed {
    total: i32,
    startled: i32,
    endled: i32,
}
fn simled_script(entry: &DeviceEntry) -> bool {
    let Some(path) = entry.get_str(keys::KEY_CONFIG) else {
        return false;
    };
    !path.is_empty() && !path.eq_ignore_ascii_case(keys::CONFIG_VALUE_NONE)
}
struct CustomSimLed {
    port: SerialPort,
    total: i32,
    lua: Option<LuaHost>,
}

impl DeviceAdapter for CustomSimLed {
    fn tick(&mut self, frame: &Telemetry, _now_ns: u64) -> Vec<InitNotice> {
        let total = self.total;
        if total < serial::LED_FIRST {
            return Vec::new();
        }
        let Some(count) = usize::try_from(total).ok() else {
            return Vec::new();
        };
        self.write_custom_leds(frame, total, count)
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

impl CustomSimLed {
    fn write_custom_leds(
        &mut self,
        frame: &Telemetry,
        total: i32,
        count: usize,
    ) -> Vec<InitNotice> {
        let painted = script_colors(self.lua.as_mut(), frame, i64::from(total));
        if let Some(detail) = painted.failure.as_deref() {
            eprintln!("{}", messages::lua_call_failed_message(detail));
        }
        let packet = serial::simled_packet(count, &painted.leds);
        let copied = i32::try_from(packet.len()).unwrap_or(i32::MAX);
        let mut notices = lua_led_notices(&painted);
        notices.push(notice(Level::Trace, messages::arduino_copy_message(copied)));
        notices.extend(self.port.write(&packet));
        notices.push(notice(
            Level::Trace,
            messages::simled_custom_wrote_message(copied),
        ));
        notices
    }
}

fn simled_custom_entry(entry: &DeviceEntry) -> bool {
    if entry_kind(entry) != DeviceKind::Serial || !simled_script(entry) {
        return false;
    }
    let kind = entry.get_str(keys::KEY_TYPE).unwrap_or("");
    names::lookup(names::SERIAL_TYPES, kind) == Some(names::SUBTYPE_SIMLED)
}
fn consider_simled_custom(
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
    let notices = serial_lookup_notices(
        &path,
        configured,
        names::SUBTYPE_SIMLED,
        messages::MSG_SIMLED_CUSTOM_INIT.to_string(),
    );
    let baud = serial_baud(configured);
    let opened = ports.open_serial(&path, baud);
    let (mut notices, mut port) = match accept_serial(notices, opened, &path, baud) {
        AcceptedSerial::Ready { notices, port } => (notices, port),
        AcceptedSerial::Rejected(rejected) => return *rejected,
    };
    let query = port.query_simled_count();
    notices.extend(query.notices);
    let Some(count) = query.count else {
        return reject_simled_count(port, notices);
    };
    notices.push(notice(Level::Info, messages::simled_count_message(count)));
    load_simled_script(entry, id, notices, port, count)
}
fn simled_custom_ready(
    entry: &DeviceEntry,
    id: i32,
    notices: Vec<InitNotice>,
    port: SerialPort,
    count: i32,
    host: LuaHost,
) -> Considered {
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(
            entry,
            id,
            Box::new(CustomSimLed {
                port,
                total: count,
                lua: Some(host),
            }),
        )),
    }
}
fn reject_simled_count(port: SerialPort, mut notices: Vec<InitNotice>) -> Considered {
    notices.push(notice(
        Level::Info,
        messages::simled_count_message(SIMLED_COUNT_UNSET),
    ));
    reject_opened_serial(port, notices)
}
fn load_simled_script(
    entry: &DeviceEntry,
    id: i32,
    mut notices: Vec<InitNotice>,
    port: SerialPort,
    count: i32,
) -> Considered {
    let Some(script) = device_script_path(entry) else {
        return reject_opened_serial(port, notices);
    };
    notices.push(notice(Level::Info, messages::MSG_SIMLED_LUA_INIT));
    match LuaHost::load_file(&script, LuaLedMode::Serial) {
        Ok(host) => {
            notices.push(notice(Level::Info, messages::MSG_SIMLED_LUA_OK));
            simled_custom_ready(entry, id, notices, port, count, host)
        }
        Err(detail) => {
            eprintln!("{}", messages::lua_load_failed_message(&detail));
            reject_opened_serial(port, notices)
        }
    }
}

pub(super) const SIMLED_CUSTOM: Family = Family {
    matches: simled_custom_entry,
    open: |entry, o, ports, _pulse| {
        consider_simled_custom(entry, o.slot, o.id, o.disable_audio, ports)
    },
};

pub(super) const SIMLED: Family = Family {
    matches: simled_entry,
    open: |entry, o, ports, _pulse| consider_simled(entry, o.slot, o.id, o.disable_audio, ports),
};
