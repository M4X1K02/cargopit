use super::*;

struct Csl {
    pedal: CslPedal,
}

impl DeviceAdapter for Csl {
    fn tick(&mut self, frame: &Telemetry, now_ns: u64) -> Vec<InitNotice> {
        let pedal = &mut self.pedal;
        let clock = VirtualClock::from_monotonic_ns(now_ns);
        let Some(played) = haptic_play_traced(&mut pedal.effect, frame, &clock) else {
            return Vec::new();
        };
        let notices = haptic_notices(&played.traces);
        if played.value == pedal.state {
            return notices;
        }
        let Some(kind) = pedal.effect.as_ref().map(HapticEffect::effect) else {
            return notices;
        };
        let text = usb::csl_rumble_text(kind, played.value);
        pedal.file.write(text.as_bytes());
        pedal.state = played.value;
        notices
    }

    fn captured_sysfs(&self) -> Option<&[Vec<u8>]> {
        self.pedal.file.captured()
    }

    fn close_sysfs(&mut self) {
        self.pedal.file.close();
    }

    fn usb_wheel_or_pedal(&self) -> bool {
        true
    }
}

fn csl_entry(entry: &DeviceEntry) -> bool {
    usb_wheel_hardware(entry, names::HARDWARE_CSL_ELITE)
}
fn consider_csl(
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
    let effect = device_effect(entry);
    let mut notices = Vec::new();
    if !supports_haptics {
        notices.push(notice(Level::Info, messages::MSG_USB_NO_HAPTICS));
    }
    let arm = supports_haptics && effect.is_some();
    if arm {
        if let Some(effect_id) = effect {
            notices.extend(csl_haptic_notices(entry, effect_id));
        }
    }
    notices.extend([
        notice(Level::Info, messages::MSG_INIT_USB),
        notice(Level::Info, messages::MSG_INIT_WHEEL),
        notice(Level::Info, messages::MSG_CSL_ATTEMPT),
        notice(Level::Info, messages::MSG_CSL_INIT),
    ]);
    let armed = effect
        .filter(|_| arm)
        .and_then(|effect_id| csl_effect(entry, effect_id));
    match ports.open_csl() {
        CslOpen::Missing => csl_failed(notices, messages::MSG_CSL_MISSING, messages::ERROR_UNKNOWN),
        CslOpen::Permission => csl_failed(
            notices,
            messages::MSG_CSL_PERMISSION,
            messages::USB_INIT_CSL_PERMISSION,
        ),
        CslOpen::OpenFailed => csl_failed(notices, messages::MSG_CSL_OPEN, messages::ERROR_UNKNOWN),
        CslOpen::Ready(file) => csl_ready(entry, id, notices, file, armed),
    }
}
fn csl_ready(
    entry: &DeviceEntry,
    id: i32,
    mut notices: Vec<InitNotice>,
    file: CslFile,
    effect: Option<HapticEffect>,
) -> Considered {
    notices.push(notice(Level::Debug, messages::MSG_CSL_FOUND));
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(
            entry,
            id,
            Box::new(Csl {
                pedal: CslPedal {
                    file,
                    effect,
                    state: HAPTIC_STATE_IDLE,
                },
            }),
        )),
    }
}
struct CslPedal {
    file: CslFile,
    effect: Option<HapticEffect>,
    state: f64,
}

fn csl_failed(mut notices: Vec<InitNotice>, message: &str, code: i32) -> Considered {
    notices.push(notice(Level::Error, message));
    usb_not_initialized(notices, code)
}
pub(super) fn csl_duration(entry: &DeviceEntry, effect: i32) -> f64 {
    if let Some(value) = entry.get_f64(keys::KEY_DURATION) {
        return value;
    }
    if effect == names::EFFECT_GEAR {
        return GEAR_DURATION_DEFAULT_S;
    }
    HAPTIC_DURATION_UNSET
}
pub(super) fn csl_vibration_phrase(effect: i32) -> Option<&'static str> {
    match effect {
        names::EFFECT_ENGINE => Some(messages::VIBRATION_ENGINE),
        names::EFFECT_GEAR => Some(messages::VIBRATION_GEAR),
        names::EFFECT_TYRE_SLIP => Some(messages::VIBRATION_SLIP),
        names::EFFECT_TYRE_LOCK => Some(messages::VIBRATION_LOCK),
        names::EFFECT_ABS => Some(messages::VIBRATION_ABS),
        names::EFFECT_SUSPENSION => Some(messages::VIBRATION_SUSPENSION),
        _ => None,
    }
}
struct P1000 {
    port: HidPort,
    pedal: P1000Pedal,
}

impl DeviceAdapter for P1000 {
    fn tick(&mut self, frame: &Telemetry, now_ns: u64) -> Vec<InitNotice> {
        let Some((reports, traces)) = self.p1000_changes(frame, now_ns) else {
            return Vec::new();
        };
        let mut notices = haptic_notices(&traces);
        if reports.is_empty() {
            return notices;
        }
        let port = &mut self.port;
        for report in &reports {
            let _ = record_p1000(port, report, &mut notices);
        }
        notices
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

impl P1000 {
    fn p1000_changes(
        &mut self,
        frame: &Telemetry,
        now_ns: u64,
    ) -> Option<(Vec<[u8; usb::P1000_LEN]>, Vec<HapticTrace>)> {
        let pedal = &mut self.pedal;
        let clock = VirtualClock::from_monotonic_ns(now_ns);
        let played = haptic_play_traced(&mut pedal.effect, frame, &clock)?;
        if played.value == pedal.state {
            return Some((Vec::new(), played.traces));
        }
        let kind = pedal.effect.as_ref()?.effect();
        let reports = usb::p1000_reports(kind, played.value);
        pedal.state = played.value;
        Some((reports, played.traces))
    }
}

fn p1000_entry(entry: &DeviceEntry) -> bool {
    usb_wheel_hardware(entry, names::HARDWARE_SIMAGIC_P1000)
}
fn consider_p1000(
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
    let effect = device_effect(entry);
    let mut notices = Vec::new();
    if !supports_haptics {
        notices.push(notice(Level::Info, messages::MSG_USB_NO_HAPTICS));
    }
    let arm = supports_haptics && effect.is_some();
    if let Some(effect_id) = effect.filter(|_| arm) {
        notices.extend(csl_haptic_notices(entry, effect_id));
    }
    notices.extend([
        notice(Level::Info, messages::MSG_INIT_USB),
        notice(Level::Info, messages::MSG_INIT_WHEEL),
        notice(Level::Info, messages::p1000_init_message()),
    ]);
    let armed = effect
        .filter(|_| arm)
        .and_then(|effect_id| csl_effect(entry, effect_id));
    match ports.open_hid(usb::P1000_VID, usb::P1000_PID) {
        OpenedHid::Missing => {
            notices.push(notice(Level::Error, messages::p1000_missing_message()));
            usb_not_initialized(notices, messages::ERROR_UNKNOWN)
        }
        OpenedHid::Ready(port) => finish_p1000(entry, id, notices, port, armed),
    }
}
fn p1000_ready(
    entry: &DeviceEntry,
    id: i32,
    notices: Vec<InitNotice>,
    port: HidPort,
    effect: Option<HapticEffect>,
) -> Considered {
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(
            entry,
            id,
            Box::new(P1000 {
                port,
                pedal: P1000Pedal {
                    effect,
                    state: HAPTIC_STATE_IDLE,
                },
            }),
        )),
    }
}
struct P1000Pedal {
    effect: Option<HapticEffect>,
    state: f64,
}
fn finish_p1000(
    entry: &DeviceEntry,
    id: i32,
    mut notices: Vec<InitNotice>,
    mut port: HidPort,
    effect: Option<HapticEffect>,
) -> Considered {
    let init = usb::p1000_init_report();
    let code = record_p1000(&mut port, &init, &mut notices);
    notices.push(notice(
        Level::Debug,
        messages::p1000_init_result_message(code),
    ));
    if code != usb::P1000_REPORT_OK {
        notices.push(notice(Level::Warn, messages::p1000_problem_message()));
        notices.push(notice(Level::Debug, messages::p1000_found_message()));
        drop(port);
        return usb_not_initialized(notices, messages::ERROR_UNKNOWN);
    }
    notices.push(notice(Level::Debug, messages::p1000_found_message()));
    p1000_ready(entry, id, notices, port, effect)
}
fn record_p1000(port: &mut HidPort, report: &[u8], notices: &mut Vec<InitNotice>) -> i32 {
    let wrote = feature_write(port, report, notices);
    if matches!(wrote, FeatureWrite::Closed) {
        return usb::P1000_REPORT_FAILED;
    }
    let nbytes = i32::try_from(usb::P1000_LEN).unwrap_or(i32::MAX);
    notices.push(notice(Level::Debug, messages::p1000_sent_message(nbytes)));
    notices.push(notice(Level::Trace, messages::p1000_bytes_message(report)));
    if matches!(wrote, FeatureWrite::Wrote(len) if len == usb::P1000_LEN) {
        return usb::P1000_REPORT_OK;
    }
    usb::P1000_REPORT_FAILED
}
struct SimNet {
    port: HidPort,
    pedal: SimNetPedal,
}

impl DeviceAdapter for SimNet {
    fn tick(&mut self, frame: &Telemetry, now_ns: u64) -> Vec<InitNotice> {
        let Some((report, traces)) = self.simnet_changes(frame, now_ns) else {
            return Vec::new();
        };
        let mut notices = haptic_notices(&traces);
        let Some(report) = report else {
            return notices;
        };
        let port = &mut self.port;
        if port.is_closed() {
            notices.push(notice(Level::Debug, messages::MSG_REVBURNER_NO_HANDLE));
            return notices;
        }
        notices.push(notice(
            Level::Trace,
            messages::simnet_write_message(&report),
        ));
        port.write(&report, &mut notices);
        notices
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

impl SimNet {
    fn simnet_changes(
        &mut self,
        frame: &Telemetry,
        now_ns: u64,
    ) -> Option<(Option<[u8; usb::SIMNET_LEN]>, Vec<HapticTrace>)> {
        let pedal = &mut self.pedal;
        let clock = VirtualClock::from_monotonic_ns(now_ns);
        let played = haptic_play_traced(&mut pedal.effect, frame, &clock)?;
        if played.value == pedal.state {
            return Some((None, played.traces));
        }
        let effect = pedal.effect.as_ref()?;
        let level = played.value;
        let report = usb::simnet_report(
            effect.motor_position(),
            u32_from_play_hz(effect.modulated_frequency_hz(level)),
            effect.modulated_device_amplitude(level),
            played.value > 0.0,
        );
        pedal.state = played.value;
        Some((Some(report), played.traces))
    }
}

fn simnet_entry(entry: &DeviceEntry) -> bool {
    usb_wheel_hardware(entry, names::HARDWARE_SIMNET)
}
fn consider_simnet(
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
    let effect = device_effect(entry);
    let mut notices = Vec::new();
    if !supports_haptics {
        notices.push(notice(Level::Info, messages::MSG_USB_NO_HAPTICS));
    }
    let arm = supports_haptics && effect.is_some();
    if let Some(effect_id) = effect.filter(|_| arm) {
        notices.extend(csl_haptic_notices(entry, effect_id));
    }
    notices.extend([
        notice(Level::Info, messages::MSG_INIT_USB),
        notice(Level::Info, messages::MSG_INIT_WHEEL),
        notice(Level::Info, messages::MSG_SIMNET_INIT),
    ]);
    let armed = effect
        .filter(|_| arm)
        .and_then(|effect_id| csl_effect(entry, effect_id));
    match ports.open_hid(usb::SIMNET_VID, usb::SIMNET_PID) {
        OpenedHid::Missing => {
            notices.push(notice(Level::Error, messages::MSG_SIMNET_MISSING));
            usb_not_initialized(notices, messages::ERROR_UNKNOWN)
        }
        OpenedHid::Ready(port) => finish_simnet(entry, id, notices, port, armed),
    }
}
fn simnet_ready(
    entry: &DeviceEntry,
    id: i32,
    notices: Vec<InitNotice>,
    port: HidPort,
    effect: Option<HapticEffect>,
) -> Considered {
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(
            entry,
            id,
            Box::new(SimNet {
                port,
                pedal: SimNetPedal {
                    effect,
                    state: HAPTIC_STATE_IDLE,
                },
            }),
        )),
    }
}
struct SimNetPedal {
    effect: Option<HapticEffect>,
    state: f64,
}
fn finish_simnet(
    entry: &DeviceEntry,
    id: i32,
    mut notices: Vec<InitNotice>,
    port: HidPort,
    effect: Option<HapticEffect>,
) -> Considered {
    notices.push(notice(
        Level::Debug,
        messages::simnet_found_message(port.handle_code()),
    ));
    simnet_ready(entry, id, notices, port, effect)
}

pub(super) const CSL: Family = Family {
    matches: csl_entry,
    open: |entry, o, ports, _pulse| {
        consider_csl(
            entry,
            o.slot,
            o.id,
            o.disable_audio,
            o.supports_haptics,
            ports,
        )
    },
};

pub(super) const P1000: Family = Family {
    matches: p1000_entry,
    open: |entry, o, ports, _pulse| {
        consider_p1000(
            entry,
            o.slot,
            o.id,
            o.disable_audio,
            o.supports_haptics,
            ports,
        )
    },
};

pub(super) const SIMNET: Family = Family {
    matches: simnet_entry,
    open: |entry, o, ports, _pulse| {
        consider_simnet(
            entry,
            o.slot,
            o.id,
            o.disable_audio,
            o.supports_haptics,
            ports,
        )
    },
};
