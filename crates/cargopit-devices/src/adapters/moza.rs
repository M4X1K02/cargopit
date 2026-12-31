use super::*;

struct MozaNew {
    port: SerialPort,
    wheel: MozaNewWheel,
}

impl DeviceAdapter for MozaNew {
    fn tick(&mut self, frame: &Telemetry, now_ns: u64) -> Vec<InitNotice> {
        let step = self.wheel.tick(frame, now_ns);
        let mut notices = moza_step_notices(&step);
        let wrote = self.port.write_frames(&step.frames);
        notices.extend(wrote.notices);
        if step.rpm_sent && !wrote.ok {
            self.wheel.disarm();
            notices.push(notice(Level::Warn, messages::MSG_MOZA_RPM_FAILED));
        }
        notices
    }

    fn release(&mut self, now_ns: u64) -> Vec<InitNotice> {
        self.tick(&Telemetry::new(), now_ns)
    }

    fn serial_port(&self) -> Option<&SerialPort> {
        Some(&self.port)
    }

    fn close(&mut self, notices: &mut Vec<InitNotice>) {
        self.port.close(notices);
    }

    fn shutdown_order(&self) -> Option<ShutdownOrder> {
        Some(ShutdownOrder::Moza)
    }
}

fn moza_new_entry(entry: &DeviceEntry) -> bool {
    serial_wheel_hardware(entry, names::HARDWARE_MOZA_NEW)
}
fn consider_moza(
    entry: &DeviceEntry,
    slot: i32,
    id: i32,
    disable_audio: bool,
    ports: &mut PortFactory<'_>,
) -> Considered {
    if let Some(skip) = device_skip(entry, disable_audio) {
        return skipped(Vec::new(), skip, slot);
    }
    open_moza_new(entry, id, ports)
}
fn finish_moza(
    entry: &DeviceEntry,
    id: i32,
    path: String,
    mut port: SerialPort,
    mut notices: Vec<InitNotice>,
    now_ns: u64,
) -> Considered {
    notices.extend(port.allow_sharing());
    let mut wheel = MozaNewWheel::new();
    let step = wheel.prepare(now_ns);
    let wrote = port.write_frames(&step.frames);
    notices.extend(wrote.notices);
    if wheel.armed() && wrote.ok {
        notices.push(notice(Level::Info, messages::moza_opened_message(&path)));
    } else {
        wheel.disarm();
        notices.push(notice(Level::Warn, messages::moza_arm_retry_message(&path)));
    }
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(entry, id, Box::new(MozaNew { port, wheel }))),
    }
}
fn open_moza_new(entry: &DeviceEntry, id: i32, ports: &mut PortFactory<'_>) -> Considered {
    let path = device_port(entry);
    let configured = entry.get_i64(keys::KEY_BAUD).unwrap_or(keys::BAUD_DEFAULT);
    let baud = serial::moza_r9_open_baud(configured);
    let notices = moza_lookup_notices(&path, configured);
    let opened = ports.open_serial(&path, baud);
    match accept_serial(notices, opened, &path, baud) {
        AcceptedSerial::Ready { notices, port } => {
            finish_moza(entry, id, path, port, notices, ports.now_ns())
        }
        AcceptedSerial::Rejected(rejected) => *rejected,
    }
}
fn moza_step_notices(step: &crate::serial::MozaNewStep) -> Vec<InitNotice> {
    let mut notices = Vec::new();
    if step.arm_failed {
        notices.push(notice(Level::Warn, messages::MSG_MOZA_ARM_FAILED));
    }
    if step.just_armed {
        notices.push(notice(Level::Info, messages::MSG_MOZA_ARMED));
    }
    if step.rpm_failed {
        notices.push(notice(Level::Warn, messages::MSG_MOZA_RPM_FAILED));
    }
    notices
}
struct MozaR5 {
    port: SerialPort,
}

impl DeviceAdapter for MozaR5 {
    fn tick(&mut self, frame: &Telemetry, _now_ns: u64) -> Vec<InitNotice> {
        let report = serial::moza_r5_report(frame.rpms(), frame.maxrpm());
        let mut notices = vec![
            notice(
                Level::Debug,
                messages::moza_r5_copy_message(serial::MOZA_R5_PACKET_LEN),
            ),
            notice(
                Level::Trace,
                messages::moza_r5_write_message(&report.bytes, report.rpm, report.maxrpm),
            ),
        ];
        notices.extend(self.port.write(&report.bytes));
        notices
    }

    fn serial_port(&self) -> Option<&SerialPort> {
        Some(&self.port)
    }

    fn close(&mut self, notices: &mut Vec<InitNotice>) {
        self.port.close(notices);
    }
}

fn moza_r5_entry(entry: &DeviceEntry) -> bool {
    serial_wheel_hardware(entry, names::HARDWARE_MOZA_R5)
}
fn consider_moza_r5(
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
        names::SUBTYPE_SERIAL_WHEEL,
        messages::MSG_MOZA_R5_INIT.to_string(),
    );
    let baud = serial_baud(configured);
    let opened = ports.open_serial(&path, baud);
    match accept_serial(notices, opened, &path, baud) {
        AcceptedSerial::Ready { notices, port } => moza_r5_ready(entry, id, notices, port),
        AcceptedSerial::Rejected(rejected) => *rejected,
    }
}
fn moza_r5_ready(
    entry: &DeviceEntry,
    id: i32,
    mut notices: Vec<InitNotice>,
    mut port: SerialPort,
) -> Considered {
    notices.extend(port.allow_sharing());
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(entry, id, Box::new(MozaR5 { port }))),
    }
}
struct MozaKs {
    port: SerialPort,
    wheel: MozaKsWheel,
}

impl DeviceAdapter for MozaKs {
    fn tick(&mut self, frame: &Telemetry, _now_ns: u64) -> Vec<InitNotice> {
        let Some(step) = self.wheel.tick(frame) else {
            return Vec::new();
        };
        self.write_ks_step(&step)
    }

    fn serial_port(&self) -> Option<&SerialPort> {
        Some(&self.port)
    }

    fn close(&mut self, notices: &mut Vec<InitNotice>) {
        self.port.close(notices);
    }
}

impl MozaKs {
    fn write_ks_step(&mut self, step: &serial::MozaKsTick) -> Vec<InitNotice> {
        let port = &mut self.port;
        let mut notices = Vec::new();
        if let Some(colors) = step.flag_colors {
            for packet in colors {
                notices.extend(write_serial_frame(port, &packet).notices);
            }
        }
        notices.extend(write_serial_frame(port, &step.mask).notices);
        notices.extend([
            notice(
                Level::Debug,
                messages::moza_r5_copy_message(serial::MOZA_KS_MASK_LEN),
            ),
            notice(
                Level::Trace,
                messages::moza_r5_write_message(&step.mask, step.rpm, step.maxrpm),
            ),
        ]);
        notices
    }
}

fn moza_ks_entry(entry: &DeviceEntry) -> bool {
    serial_wheel_hardware(entry, names::HARDWARE_MOZA_KS_PRO)
}
fn consider_moza_ks(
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
        names::SUBTYPE_SERIAL_WHEEL,
        messages::MSG_MOZA_NEW_INIT.to_string(),
    );
    let baud = serial_baud(configured);
    let opened = ports.open_serial(&path, baud);
    match accept_serial(notices, opened, &path, baud) {
        AcceptedSerial::Ready { notices, port } => finish_moza_ks(entry, id, notices, port),
        AcceptedSerial::Rejected(rejected) => *rejected,
    }
}
fn moza_ks_ready(
    entry: &DeviceEntry,
    id: i32,
    notices: Vec<InitNotice>,
    port: SerialPort,
) -> Considered {
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(
            entry,
            id,
            Box::new(MozaKs {
                port,
                wheel: MozaKsWheel::new(),
            }),
        )),
    }
}
fn finish_moza_ks(
    entry: &DeviceEntry,
    id: i32,
    mut notices: Vec<InitNotice>,
    mut port: SerialPort,
) -> Considered {
    if !write_ks_init(&mut port, &mut notices) {
        return reject_opened_serial(port, notices);
    }
    notices.extend(port.allow_sharing());
    moza_ks_ready(entry, id, notices, port)
}
fn write_ks_init(port: &mut SerialPort, notices: &mut Vec<InitNotice>) -> bool {
    for packet in serial::moza_ks_init_colors() {
        let wrote = write_serial_frame(port, &packet);
        notices.extend(wrote.notices);
        if !wrote.ok {
            return false;
        }
    }
    true
}
fn serial_wheel_hardware(entry: &DeviceEntry, hardware: i32) -> bool {
    if entry_kind(entry) != DeviceKind::Serial {
        return false;
    }
    let kind = entry.get_str(keys::KEY_TYPE).unwrap_or("");
    if names::lookup(names::SERIAL_TYPES, kind) != Some(names::SUBTYPE_SERIAL_WHEEL) {
        return false;
    }
    let configured = entry.get_str(keys::KEY_SUBTYPE).unwrap_or("");
    names::lookup(names::HARDWARE, configured) == Some(hardware)
}

pub(super) const MOZA: Family = Family {
    matches: moza_new_entry,
    open: |entry, o, ports, _pulse| consider_moza(entry, o.slot, o.id, o.disable_audio, ports),
};

pub(super) const MOZA_R5: Family = Family {
    matches: moza_r5_entry,
    open: |entry, o, ports, _pulse| consider_moza_r5(entry, o.slot, o.id, o.disable_audio, ports),
};

pub(super) const MOZA_KS: Family = Family {
    matches: moza_ks_entry,
    open: |entry, o, ports, _pulse| consider_moza_ks(entry, o.slot, o.id, o.disable_audio, ports),
};
