use super::*;
pub(super) const GRANULARITY_FALLBACK: i64 = 1;
const GRANULARITY_REJECTED: i64 = 3;
const GRANULARITY_MAX: i64 = 4;
const GRANULARITY_MIN: i64 = 0;

struct RevBurner {
    port: HidPort,
    map: TachMap,
}

impl DeviceAdapter for RevBurner {
    fn tick(&mut self, frame: &Telemetry, _now_ns: u64) -> Vec<InitNotice> {
        let Some((sample, size)) = self.tach_sample(frame) else {
            return Vec::new();
        };
        let mut notices = tach_trace_notices(&sample, size);
        let report = usb::revburner_report(sample.pulses());
        self.port.write(&report, &mut notices);
        notices
    }

    fn release(&mut self, _now_ns: u64) -> Vec<InitNotice> {
        let mut notices = Vec::new();
        self.port.write(&usb::revburner_report(0), &mut notices);
        notices
    }

    fn hid_port(&self) -> Option<&HidPort> {
        Some(&self.port)
    }

    fn close(&mut self, _notices: &mut Vec<InitNotice>) {
        self.port.close();
    }

    fn shutdown_order(&self) -> Option<ShutdownOrder> {
        Some(ShutdownOrder::Tachometer)
    }
}

impl RevBurner {
    fn tach_sample(&self, frame: &Telemetry) -> Option<(TachPulses, usize)> {
        let map = &self.map;
        if !map.active {
            return None;
        }
        let sample = usb::lookup_tach_pulses(
            frame.rpms(),
            frame.pulses(),
            map.granularity,
            &map.pulses,
            map.use_pulses,
        )?;
        Some((sample, map.pulses.len()))
    }
}

fn consider_tach(
    entry: &DeviceEntry,
    slot: i32,
    id: i32,
    disable_audio: bool,
    ports: &mut PortFactory<'_>,
    prep: TachPrep,
) -> Considered {
    if let Some(skip) = device_skip(entry, disable_audio) {
        return skipped(prep.notices, skip, slot);
    }
    if !prep.ready {
        return setup_only(prep.notices);
    }
    revburner_attempt(entry, id, ports, prep)
}

fn prepare_tach(entry: &DeviceEntry, use_pulses: bool) -> TachPrep {
    match config_source(entry) {
        ConfigSource::Unset => TachPrep {
            notices: vec![
                notice(Level::Trace, messages::MSG_TACH_CONFIG_NONE),
                notice(Level::Warn, messages::MSG_TACH_CONFIG_REQUIRED),
            ],
            ready: false,
            map: inactive_tach(),
        },
        ConfigSource::NamedNone => TachPrep {
            notices: vec![notice(Level::Warn, messages::MSG_TACH_CONFIG_REQUIRED)],
            ready: false,
            map: inactive_tach(),
        },
        ConfigSource::File(path) => prep_from_file(entry, use_pulses, &path),
    }
}

fn prep_from_file(entry: &DeviceEntry, use_pulses: bool, path: &Path) -> TachPrep {
    let shown = path.display().to_string();
    let mut notices = vec![notice(
        Level::Trace,
        messages::tach_config_load_message(&shown),
    )];
    let (pulses, faults) = load_tach_points(path, &shown);
    notices.extend(faults);
    let (granularity, extra) = read_granularity(entry);
    notices.extend(extra);
    notices.push(notice(
        Level::Info,
        messages::tach_granularity_message(granularity),
    ));
    TachPrep {
        notices,
        ready: true,
        map: TachMap {
            active: true,
            granularity: u32::try_from(granularity).unwrap_or(0),
            use_pulses,
            pulses,
        },
    }
}

fn load_tach_points(path: &Path, shown: &str) -> (Vec<u32>, Vec<InitNotice>) {
    let src = match std::fs::read_to_string(path) {
        Ok(src) => src,
        Err(_) => {
            return (
                Vec::new(),
                vec![notice(Level::Error, messages::tach_xml_read_message(shown))],
            );
        }
    };
    match tach::parse_tach_xml(&src) {
        Ok(points) => (
            points.into_iter().map(|point| point.pulses).collect(),
            Vec::new(),
        ),
        Err(ERR_TACH_XML_EMPTY) => (
            Vec::new(),
            vec![notice(Level::Error, messages::MSG_TACH_XML_EMPTY)],
        ),
        Err(_) => (
            Vec::new(),
            vec![notice(Level::Error, messages::tach_xml_read_message(shown))],
        ),
    }
}

fn read_granularity(entry: &DeviceEntry) -> (i64, Vec<InitNotice>) {
    let raw = entry
        .get_i64(keys::KEY_GRANULARITY)
        .unwrap_or(GRANULARITY_MIN);
    if !(GRANULARITY_MIN..=GRANULARITY_MAX).contains(&raw) || raw == GRANULARITY_REJECTED {
        return (
            GRANULARITY_FALLBACK,
            vec![notice(Level::Debug, messages::MSG_TACH_GRANULARITY_INVALID)],
        );
    }
    (raw, Vec::new())
}

fn revburner_attempt(
    entry: &DeviceEntry,
    id: i32,
    ports: &mut PortFactory<'_>,
    prep: TachPrep,
) -> Considered {
    let mut notices = vec![
        notice(Level::Info, messages::MSG_INIT_USB),
        notice(Level::Info, messages::MSG_INIT_TACH),
        notice(Level::Info, messages::MSG_INIT_REVBURNER),
    ];
    match open_revburner(ports) {
        OpenedHid::Missing => {
            notices.push(notice(Level::Error, messages::MSG_REVBURNER_MISSING));
            notices.push(notice(
                Level::Warn,
                messages::usb_init_error_message(messages::ERROR_UNKNOWN),
            ));
            notices.push(notice(
                Level::Warn,
                messages::could_not_initialize_message(CLASS_USB),
            ));
            Considered {
                setup_notices: prep.notices,
                notices,
                opened: None,
            }
        }
        OpenedHid::Ready(port) => Considered {
            setup_notices: prep.notices,
            notices,
            opened: Some(build_device(
                entry,
                id,
                Box::new(RevBurner {
                    port,
                    map: prep.map,
                }),
            )),
        },
    }
}

fn open_revburner(ports: &mut PortFactory<'_>) -> OpenedHid {
    ports.open_hid(REVBURNER_VENDOR_ID, REVBURNER_PRODUCT_ID)
}

fn usb_uses_revburner(entry: &DeviceEntry) -> bool {
    if entry_kind(entry) != DeviceKind::Usb {
        return false;
    }
    let subtype = entry.get_str(keys::KEY_TYPE).unwrap_or("");
    !matches!(
        names::lookup(names::USB_TYPES, subtype),
        Some(names::SUBTYPE_USB_WHEEL | names::SUBTYPE_USB_HAPTIC)
    )
}
fn tach_trace_notices(sample: &TachPulses, size: usize) -> Vec<InitNotice> {
    let mut notices = Vec::new();
    match sample {
        TachPulses::Frame(_) => {}
        TachPulses::Idle(_) => {
            notices.push(notice(Level::Trace, messages::MSG_TACH_GETTING_PULSES));
        }
        TachPulses::Indexed { element, .. } => {
            notices.push(notice(Level::Trace, messages::MSG_TACH_GETTING_PULSES));
            let size = i32::try_from(size).unwrap_or(i32::MAX);
            notices.push(notice(
                Level::Trace,
                messages::tach_settings_size_message(size),
            ));
            let element = i32::try_from(*element).unwrap_or(i32::MAX);
            notices.push(notice(
                Level::Trace,
                messages::tach_element_message(element),
            ));
        }
    }
    notices.push(notice(
        Level::Trace,
        messages::tach_pulses_message(sample.pulses()),
    ));
    notices
}
struct TachMap {
    active: bool,
    granularity: u32,
    use_pulses: bool,
    pulses: Vec<u32>,
}
struct TachPrep {
    notices: Vec<InitNotice>,
    ready: bool,
    map: TachMap,
}

pub(super) const REVBURNER: Family = Family {
    matches: usb_uses_revburner,
    open: |entry, o, ports, _pulse| {
        consider_tach(
            entry,
            o.slot,
            o.id,
            o.disable_audio,
            ports,
            prepare_tach(entry, o.use_pulses),
        )
    },
};

fn inactive_tach() -> TachMap {
    TachMap {
        active: false,
        granularity: 0,
        use_pulses: false,
        pulses: Vec::new(),
    }
}
