use super::*;
pub(super) const C5_RELEASE_VELOCITY: u32 = 0;
pub(super) const C5_RELEASE_GEAR: u32 = 0;
pub(super) const C5_RELEASE_RPM: u32 = 0;
pub(super) const G29_RELEASE_RPM: u32 = 0;

use super::lua::*;
struct G29 {
    port: HidPort,
}

impl DeviceAdapter for G29 {
    fn tick(&mut self, frame: &Telemetry, _now_ns: u64) -> Vec<InitNotice> {
        let rpm = frame.rpms();
        let maxrpm = frame.maxrpm();
        let report = usb::g29_report(rpm, maxrpm);
        let rpm_i = i32::try_from(rpm).unwrap_or(i32::MAX);
        let mut notices = vec![notice(
            Level::Trace,
            messages::g29_write_message(&report, rpm_i),
        )];
        self.port.write(&report, &mut notices);
        notices
    }

    fn release(&mut self, now_ns: u64) -> Vec<InitNotice> {
        let mut blank = Telemetry::new();
        blank.set_rpms(G29_RELEASE_RPM);
        blank.set_maxrpm(G29_RELEASE_RPM);
        self.tick(&blank, now_ns)
    }

    fn hid_port(&self) -> Option<&HidPort> {
        Some(&self.port)
    }

    fn close(&mut self, _notices: &mut Vec<InitNotice>) {
        self.port.close();
    }

    fn usb_wheel_or_pedal(&self) -> bool {
        true
    }

    fn shutdown_order(&self) -> Option<ShutdownOrder> {
        Some(ShutdownOrder::G29)
    }
}

fn g29_entry(entry: &DeviceEntry) -> bool {
    usb_wheel_hardware(entry, names::HARDWARE_LOGITECH_G29)
}
fn consider_g29(
    entry: &DeviceEntry,
    slot: i32,
    id: i32,
    disable_audio: bool,
    ports: &mut PortFactory<'_>,
) -> Considered {
    if let Some(skip) = device_skip(entry, disable_audio) {
        return skipped(Vec::new(), skip, slot);
    }
    let notices = vec![
        notice(Level::Info, messages::MSG_INIT_USB),
        notice(Level::Info, messages::MSG_INIT_WHEEL),
        notice(Level::Info, messages::MSG_G29_ATTEMPT),
        notice(Level::Info, messages::MSG_G29_INIT),
    ];
    match ports.open_hid(usb::G29_VID, usb::G29_PID) {
        OpenedHid::Missing => wheel_missing(notices, messages::MSG_G29_MISSING),
        OpenedHid::Ready(port) => g29_ready(entry, id, notices, port),
    }
}
fn g29_ready(
    entry: &DeviceEntry,
    id: i32,
    mut notices: Vec<InitNotice>,
    port: HidPort,
) -> Considered {
    notices.push(notice(Level::Debug, messages::MSG_G29_FOUND));
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(entry, id, Box::new(G29 { port }))),
    }
}
struct CammusC5 {
    port: HidPort,
}

impl DeviceAdapter for CammusC5 {
    fn tick(&mut self, frame: &Telemetry, _now_ns: u64) -> Vec<InitNotice> {
        let report = usb::c5_report(frame.rpms(), frame.maxrpm(), frame.gear(), frame.velocity());
        let mut notices = vec![notice(
            Level::Trace,
            messages::c5_write_message(
                &report,
                telemetry_i32(frame.rpms()),
                telemetry_i32(frame.velocity()),
                telemetry_i32(frame.gear()),
            ),
        )];
        self.port.write(&report, &mut notices);
        notices
    }

    fn release(&mut self, now_ns: u64) -> Vec<InitNotice> {
        let mut blank = Telemetry::new();
        blank.set_rpms(C5_RELEASE_RPM);
        blank.set_maxrpm(C5_RELEASE_RPM);
        blank.set_gear(C5_RELEASE_GEAR);
        blank.set_velocity(C5_RELEASE_VELOCITY);
        self.tick(&blank, now_ns)
    }

    fn hid_port(&self) -> Option<&HidPort> {
        Some(&self.port)
    }

    fn close(&mut self, _notices: &mut Vec<InitNotice>) {
        self.port.close();
    }

    fn usb_wheel_or_pedal(&self) -> bool {
        true
    }

    fn shutdown_order(&self) -> Option<ShutdownOrder> {
        Some(ShutdownOrder::CammusC5)
    }
}

fn c5_entry(entry: &DeviceEntry) -> bool {
    usb_wheel_hardware(entry, names::HARDWARE_CAMMUS_C5)
}
fn consider_c5(
    entry: &DeviceEntry,
    slot: i32,
    id: i32,
    disable_audio: bool,
    ports: &mut PortFactory<'_>,
) -> Considered {
    if let Some(skip) = device_skip(entry, disable_audio) {
        return skipped(Vec::new(), skip, slot);
    }
    let notices = vec![
        notice(Level::Info, messages::MSG_INIT_USB),
        notice(Level::Info, messages::MSG_INIT_WHEEL),
        notice(Level::Info, messages::MSG_C5_ATTEMPT),
        notice(Level::Info, messages::MSG_C5_INIT),
    ];
    match ports.open_hid(usb::C5_VID, usb::C5_PID) {
        OpenedHid::Missing => wheel_missing(notices, messages::MSG_C5_MISSING),
        OpenedHid::Ready(port) => c5_ready(entry, id, notices, port),
    }
}
fn c5_ready(
    entry: &DeviceEntry,
    id: i32,
    mut notices: Vec<InitNotice>,
    port: HidPort,
) -> Considered {
    notices.push(notice(Level::Debug, messages::MSG_C5_FOUND));
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(entry, id, Box::new(CammusC5 { port }))),
    }
}
struct CammusC12 {
    port: HidPort,
    lua: Option<LuaHost>,
}

impl DeviceAdapter for CammusC12 {
    fn tick(&mut self, frame: &Telemetry, _now_ns: u64) -> Vec<InitNotice> {
        if self.lua.is_some() {
            return self.write_c12_lua(frame);
        }
        let report = usb::c12_report(frame.rpms(), frame.maxrpm(), frame.gear(), frame.velocity());
        let mut notices = vec![notice(
            Level::Trace,
            messages::c12_write_message(
                &report,
                telemetry_i32(frame.rpms()),
                telemetry_i32(frame.velocity()),
                telemetry_i32(frame.gear()),
            ),
        )];
        self.port.write(&report, &mut notices);
        notices
    }

    fn close_script(&mut self, notices: &mut Vec<InitNotice>) {
        if self.lua.take().is_some() {
            notices.push(notice(Level::Trace, messages::MSG_C12_LUA_CLOSE));
        }
    }

    fn hid_port(&self) -> Option<&HidPort> {
        Some(&self.port)
    }

    fn close(&mut self, _notices: &mut Vec<InitNotice>) {
        self.port.close();
    }

    fn usb_wheel_or_pedal(&self) -> bool {
        true
    }
}

impl CammusC12 {
    fn write_c12_lua(&mut self, frame: &Telemetry) -> Vec<InitNotice> {
        let painted = script_colors(self.lua.as_mut(), frame, usb::C12_LED_TOTAL);
        if let Some(detail) = painted.failure.as_deref() {
            eprintln!("{}", messages::lua_call_failed_message(detail));
        }
        let mut notices = lua_led_notices(&painted);
        for report in usb::c12_led_reports(&painted.leds) {
            notices.push(notice(Level::Trace, messages::c12_led_message(&report)));
            self.port.write(&report, &mut notices);
        }
        notices
    }
}

fn c12_entry(entry: &DeviceEntry) -> bool {
    usb_wheel_hardware(entry, names::HARDWARE_CAMMUS_C12)
}
fn consider_c12(
    entry: &DeviceEntry,
    slot: i32,
    id: i32,
    disable_audio: bool,
    ports: &mut PortFactory<'_>,
) -> Considered {
    let (setup, lua_path) = lua_config(entry);
    if let Some(skip) = device_skip(entry, disable_audio) {
        return skipped(setup, skip, slot);
    }
    let notices = vec![
        notice(Level::Info, messages::MSG_INIT_USB),
        notice(Level::Info, messages::MSG_INIT_WHEEL),
        notice(Level::Info, messages::MSG_C12_ATTEMPT),
        notice(Level::Info, messages::MSG_C12_INIT),
    ];
    let opened = match ports.open_hid(usb::C12_VID, usb::C12_PID) {
        OpenedHid::Missing => wheel_missing(notices, messages::MSG_C12_MISSING),
        OpenedHid::Ready(port) => finish_c12(entry, id, notices, port, lua_path),
    };
    attach_setup(opened, setup)
}
fn finish_c12(
    entry: &DeviceEntry,
    id: i32,
    mut notices: Vec<InitNotice>,
    port: HidPort,
    lua_path: Option<PathBuf>,
) -> Considered {
    notices.push(notice(Level::Debug, messages::MSG_C12_FOUND));
    let lua = match lua_path {
        None => None,
        Some(path) => match load_usb_script(&path, messages::MSG_C12_LUA, &mut notices) {
            Some(host) => Some(host),
            None => return usb_not_initialized(notices, messages::USB_INIT_LUA_FAILED),
        },
    };
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(entry, id, Box::new(CammusC12 { port, lua }))),
    }
}
struct GtNeo {
    port: HidPort,
    lua: Option<LuaHost>,
}

impl DeviceAdapter for GtNeo {
    fn tick(&mut self, frame: &Telemetry, _now_ns: u64) -> Vec<InitNotice> {
        let painted = script_colors(self.lua.as_mut(), frame, usb::GT_NEO_LEDS);
        if let Some(detail) = painted.failure.as_deref() {
            eprintln!("{}", messages::lua_call_failed_message(detail));
        }
        let mut notices = lua_led_notices(&painted);
        notices.extend(self.send_gt_features(&painted.leds));
        notices
    }

    fn close_script(&mut self, _notices: &mut Vec<InitNotice>) {
        self.lua.take();
    }

    fn hid_port(&self) -> Option<&HidPort> {
        Some(&self.port)
    }

    fn close(&mut self, _notices: &mut Vec<InitNotice>) {
        self.port.close();
    }

    fn usb_wheel_or_pedal(&self) -> bool {
        true
    }
}

impl GtNeo {
    fn send_gt_features(&mut self, colors: &[u8]) -> Vec<InitNotice> {
        let mut notices = Vec::new();
        let mut first = true;
        for report in usb::gt_neo_reports(colors) {
            if feature_port(&mut self.port, &report, &mut notices) {
                first = false;
                continue;
            }
            if first {
                eprintln!("{}", messages::MSG_GT_FEATURE_FAILED);
                first = false;
                continue;
            }
            eprintln!("{}", messages::MSG_GT_FEATURE_CHUNK_FAILED);
            break;
        }
        notices
    }
}

fn gt_entry(entry: &DeviceEntry) -> bool {
    usb_wheel_hardware(entry, names::HARDWARE_SIMAGIC_GT_NEO)
}
fn consider_gt(
    entry: &DeviceEntry,
    slot: i32,
    id: i32,
    disable_audio: bool,
    ports: &mut PortFactory<'_>,
) -> Considered {
    let (setup, lua_path) = lua_config(entry);
    if let Some(skip) = device_skip(entry, disable_audio) {
        return skipped(setup, skip, slot);
    }
    let mut notices = vec![
        notice(Level::Info, messages::MSG_INIT_USB),
        notice(Level::Info, messages::MSG_INIT_WHEEL),
        notice(Level::Info, messages::MSG_GT_ATTEMPT),
    ];
    let Some(path) = lua_path else {
        notices.push(notice(Level::Error, messages::MSG_GT_NEEDS_CONFIG));
        return attach_setup(
            usb_not_initialized(notices, messages::USB_INIT_LUA_FAILED),
            setup,
        );
    };
    notices.push(notice(Level::Info, messages::MSG_GT_INIT));
    let opened = match ports.open_hid(usb::GT_NEO_VID, usb::GT_NEO_PID) {
        OpenedHid::Missing => wheel_missing(notices, messages::MSG_GT_MISSING),
        OpenedHid::Ready(port) => finish_gt(entry, id, notices, port, path),
    };
    attach_setup(opened, setup)
}
fn finish_gt(
    entry: &DeviceEntry,
    id: i32,
    mut notices: Vec<InitNotice>,
    port: HidPort,
    path: PathBuf,
) -> Considered {
    notices.push(notice(Level::Debug, messages::MSG_GT_FOUND));
    let Some(lua) = load_usb_script(&path, messages::MSG_GT_LUA, &mut notices) else {
        return usb_not_initialized(notices, messages::USB_INIT_LUA_FAILED);
    };
    let lua = Some(lua);
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(entry, id, Box::new(GtNeo { port, lua }))),
    }
}

pub(super) const G29: Family = Family {
    matches: g29_entry,
    open: |entry, o, ports, _pulse| consider_g29(entry, o.slot, o.id, o.disable_audio, ports),
};

pub(super) const C5: Family = Family {
    matches: c5_entry,
    open: |entry, o, ports, _pulse| consider_c5(entry, o.slot, o.id, o.disable_audio, ports),
};

pub(super) const C12: Family = Family {
    matches: c12_entry,
    open: |entry, o, ports, _pulse| consider_c12(entry, o.slot, o.id, o.disable_audio, ports),
};

pub(super) const GT: Family = Family {
    matches: gt_entry,
    open: |entry, o, ports, _pulse| consider_gt(entry, o.slot, o.id, o.disable_audio, ports),
};

fn load_usb_script(path: &Path, message: &str, notices: &mut Vec<InitNotice>) -> Option<LuaHost> {
    notices.push(notice(Level::Trace, message));
    match LuaHost::load_file(path, LuaLedMode::Usb) {
        Ok(host) => Some(host),
        Err(detail) => {
            notices.push(notice(Level::Error, messages::MSG_C12_LUA_ISSUE));
            eprintln!("{}", messages::lua_load_failed_message(&detail));
            None
        }
    }
}
