//! Live and captured port handles, with serial sharing scoped to one profile open.

use super::*;

const SERIAL_IO_FAILED: i32 = -1;
pub(super) const SERIAL_OPENFAIL_FALSE: i32 = 0;
pub(super) const SERIAL_PORT_OPEN: i32 = 1;
const SERIAL_SLOT_UNSET: i32 = -1;
const SERIAL_REF_ONE: u32 = 1;
const SERIAL_REF_NONE: u32 = 0;
pub(super) const SERIAL_DEVICE_CAPACITY: usize = 20;
const SIMLED_INPUT_WAIT_ERROR: i32 = -1;
pub(super) const SIMLED_COUNT_UNSET: i32 = 0;
pub(super) const CSL_PROBE_OPEN_FAILED: i32 = 3;
pub(super) const CSL_PROBE_PERMISSION: i32 = 2;
pub(super) const CSL_PROBE_MISSING: i32 = 1;
pub(super) const CSL_PROBE_CAPTURED: i32 = 0;
pub(super) enum HidPort {
    Closed,
    Live(RealHid),
    Captured(Vec<Vec<u8>>),
}
pub(super) enum PortMode<'a> {
    Live {
        now_ns: u64,
    },
    Probe {
        hid: &'a mut dyn FnMut(u16, u16) -> bool,
        serial: &'a mut dyn FnMut(&str) -> bool,
        sysfs: Option<&'a mut dyn FnMut(&str) -> i32>,
        now_ns: u64,
        led_reply: Option<&'a [u8]>,
    },
}
pub(super) enum OpenedHid {
    Missing,
    Ready(HidPort),
}
pub(super) enum SerialPort {
    Closed,
    Shared(Rc<SharedSerial>),
}

enum SharedBody {
    Captured {
        frames: RefCell<Vec<Vec<u8>>>,
        led_reply: Option<Vec<u8>>,
    },
    Live(RefCell<RealSerial>),
}

pub(super) struct SharedSerial {
    id: Cell<i32>,
    path: String,
    baud: u32,
    refs: Cell<u32>,
    body: SharedBody,
}

struct SerialRegistry {
    slots: [Option<Rc<SharedSerial>>; SERIAL_DEVICE_CAPACITY],
}

impl SerialRegistry {
    fn new() -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
        }
    }

    fn find(&self, path: &str) -> Option<Rc<SharedSerial>> {
        self.slots.iter().find_map(|slot| shared_named(slot, path))
    }

    fn has_room(&self) -> bool {
        self.slots.iter().any(slot_is_free)
    }

    fn insert(&mut self, shared: Rc<SharedSerial>) -> bool {
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if !slot_is_free(slot) {
                continue;
            }
            shared.id.set(slot_id(index));
            *slot = Some(shared);
            return true;
        }
        false
    }
}

fn slot_is_free(slot: &Option<Rc<SharedSerial>>) -> bool {
    match slot {
        None => true,
        Some(existing) => existing.refs.get() == SERIAL_REF_NONE,
    }
}

fn shared_named(slot: &Option<Rc<SharedSerial>>, path: &str) -> Option<Rc<SharedSerial>> {
    let shared = slot.as_ref()?;
    if shared.refs.get() == SERIAL_REF_NONE {
        return None;
    }
    if shared.path.eq_ignore_ascii_case(path) {
        return Some(Rc::clone(shared));
    }
    None
}

fn slot_id(index: usize) -> i32 {
    i32::try_from(index).unwrap_or(i32::MAX)
}

fn shared_live(path: &str, baud: u32, port: RealSerial) -> Rc<SharedSerial> {
    Rc::new(SharedSerial {
        id: Cell::new(SERIAL_SLOT_UNSET),
        path: path.to_string(),
        baud,
        refs: Cell::new(SERIAL_REF_ONE),
        body: SharedBody::Live(RefCell::new(port)),
    })
}

fn shared_captured(path: &str, baud: u32, led_reply: Option<Vec<u8>>) -> Rc<SharedSerial> {
    Rc::new(SharedSerial {
        id: Cell::new(SERIAL_SLOT_UNSET),
        path: path.to_string(),
        baud,
        refs: Cell::new(SERIAL_REF_ONE),
        body: SharedBody::Captured {
            frames: RefCell::new(Vec::new()),
            led_reply,
        },
    })
}

impl Drop for SerialPort {
    fn drop(&mut self) {
        let SerialPort::Shared(shared) = self else {
            return;
        };
        let refs = shared.refs.get();
        if refs == SERIAL_REF_NONE {
            return;
        }
        shared.refs.set(refs.saturating_sub(SERIAL_REF_ONE));
    }
}

fn final_serial_path(port: &SerialPort) -> Option<String> {
    let SerialPort::Shared(shared) = port else {
        return None;
    };
    if shared.refs.get() != SERIAL_REF_ONE {
        return None;
    }
    Some(shared.path.clone())
}

fn write_serial_frames(port: &mut SerialPort, frames: &[Vec<u8>]) -> SerialIo {
    if frames.is_empty() {
        return SerialIo::empty_ok();
    }
    let mut notices = Vec::new();
    let mut ok = true;
    for frame in frames {
        let wrote = write_serial_frame(port, frame);
        notices.extend(wrote.notices);
        ok = wrote.ok;
    }
    SerialIo { ok, notices }
}

fn write_arduino_message(port: &mut SerialPort, message: &str) -> Vec<InitNotice> {
    let copied = i32::try_from(message.len()).unwrap_or(i32::MAX);
    let mut notices = vec![notice(Level::Trace, messages::arduino_copy_message(copied))];
    notices.extend(port.write(message.as_bytes()));
    notices.push(notice(
        Level::Trace,
        messages::arduino_custom_wrote_message(message, copied),
    ));
    notices
}

pub(super) struct SerialIo {
    pub(super) ok: bool,
    pub(super) notices: Vec<InitNotice>,
}

impl SerialIo {
    fn empty_ok() -> Self {
        Self {
            ok: true,
            notices: Vec::new(),
        }
    }

    fn failed() -> Self {
        Self {
            ok: false,
            notices: Vec::new(),
        }
    }
}

pub(super) fn write_serial_frame(port: &mut SerialPort, frame: &[u8]) -> SerialIo {
    let SerialPort::Shared(shared) = port else {
        return SerialIo::failed();
    };
    let mut notices = serial_slot_notices(shared);
    let ok = write_shared_bytes(shared, frame);
    let result = serial_io_result(ok, frame.len());
    notices.push(notice(
        Level::Trace,
        messages::serial_io_result_message(result),
    ));
    SerialIo { ok, notices }
}

fn serial_slot_notices(shared: &SharedSerial) -> Vec<InitNotice> {
    vec![
        notice(
            Level::Trace,
            messages::serial_device_id_message(shared.id.get()),
        ),
        notice(
            Level::Trace,
            messages::serial_port_state_message(
                &shared.path,
                SERIAL_PORT_OPEN,
                SERIAL_OPENFAIL_FALSE,
            ),
        ),
    ]
}

fn serial_wait_event_notices(port: &SerialPort) -> Vec<InitNotice> {
    let SerialPort::Shared(shared) = port else {
        return Vec::new();
    };
    vec![
        notice(
            Level::Trace,
            messages::serial_device_id_message(shared.id.get()),
        ),
        notice(Level::Debug, messages::MSG_SET_EVENT_ON_PORT),
    ]
}

fn write_shared_bytes(shared: &SharedSerial, frame: &[u8]) -> bool {
    match &shared.body {
        SharedBody::Live(port) => port.borrow_mut().write(frame).is_ok(),
        SharedBody::Captured { frames, .. } => {
            frames.borrow_mut().push(frame.to_vec());
            true
        }
    }
}

fn serial_io_result(ok: bool, size: usize) -> i32 {
    if !ok {
        return SERIAL_IO_FAILED;
    }
    i32::try_from(size).unwrap_or(i32::MAX)
}

fn open_hid(attempt: &mut PortMode<'_>, vendor: u16, product: u16) -> OpenedHid {
    match attempt {
        PortMode::Live { .. } => match RealHid::open(vendor, product) {
            Ok(hid) => OpenedHid::Ready(HidPort::Live(hid)),
            Err(_) => OpenedHid::Missing,
        },
        PortMode::Probe { hid, .. } => {
            if hid(vendor, product) {
                return OpenedHid::Ready(HidPort::Captured(Vec::new()));
            }
            OpenedHid::Missing
        }
    }
}
enum CslAttach {
    Captured,
    Missing,
    Permission,
    OpenFailed,
}
pub(super) enum CslOpen {
    Ready(CslFile),
    Missing,
    Permission,
    OpenFailed,
}
pub(super) enum CslFile {
    Closed,
    Captured { frames: Vec<Vec<u8>> },
    Live { file: std::fs::File },
}
pub(super) enum OpenedSerial {
    Missing,
    Exhausted,
    Fresh(SerialPort),
    Shared(SerialPort),
}

pub(super) enum AcceptedSerial {
    Ready {
        notices: Vec<InitNotice>,
        port: SerialPort,
    },
    Rejected(Box<Considered>),
}

pub(super) fn accept_serial(
    mut notices: Vec<InitNotice>,
    opened: OpenedSerial,
    path: &str,
    baud: u32,
) -> AcceptedSerial {
    match opened {
        OpenedSerial::Missing => {
            notices.extend(serial_create_notices(path));
            AcceptedSerial::Rejected(Box::new(serial_open_failed(notices)))
        }
        OpenedSerial::Exhausted => AcceptedSerial::Rejected(Box::new(serial_slots_full(notices))),
        OpenedSerial::Shared(port) => {
            notices.push(notice(Level::Debug, messages::serial_found_message(path)));
            AcceptedSerial::Ready { notices, port }
        }
        OpenedSerial::Fresh(port) => {
            notices.extend(serial_create_notices(path));
            notices.extend(moza_ready_notices(baud));
            AcceptedSerial::Ready { notices, port }
        }
    }
}

fn serial_slots_full(mut notices: Vec<InitNotice>) -> Considered {
    notices.push(notice(Level::Debug, messages::MSG_SERIAL_NO_EXISTING));
    notices.push(notice(Level::Error, messages::MSG_SERIAL_NO_SLOTS));
    serial_rejected(notices, messages::SERIAL_OPEN_ERROR)
}

fn open_serial(
    registry: &mut SerialRegistry,
    attempt: &mut PortMode<'_>,
    path: &str,
    baud: u32,
) -> OpenedSerial {
    if path.is_empty() {
        return OpenedSerial::Missing;
    }
    if let Some(existing) = registry.find(path) {
        let next = existing.refs.get().saturating_add(SERIAL_REF_ONE);
        existing.refs.set(next);
        return OpenedSerial::Shared(SerialPort::Shared(existing));
    }
    open_new_serial(registry, attempt, path, baud)
}

fn open_new_serial(
    registry: &mut SerialRegistry,
    attempt: &mut PortMode<'_>,
    path: &str,
    baud: u32,
) -> OpenedSerial {
    if !registry.has_room() {
        return OpenedSerial::Exhausted;
    }
    let shared = match create_shared(attempt, path, baud) {
        None => return OpenedSerial::Missing,
        Some(shared) => shared,
    };
    if !registry.insert(Rc::clone(&shared)) {
        return OpenedSerial::Exhausted;
    }
    OpenedSerial::Fresh(SerialPort::Shared(shared))
}

fn create_shared(attempt: &mut PortMode<'_>, path: &str, baud: u32) -> Option<Rc<SharedSerial>> {
    match attempt {
        PortMode::Live { .. } => match RealSerial::open(path, baud) {
            Ok(port) => Some(shared_live(path, baud, port)),
            Err(_) => None,
        },
        PortMode::Probe {
            serial, led_reply, ..
        } => {
            if !serial(path) {
                return None;
            }
            Some(shared_captured(
                path,
                baud,
                led_reply.map(|bytes| bytes.to_vec()),
            ))
        }
    }
}

fn attempt_now(attempt: &PortMode<'_>) -> u64 {
    match attempt {
        PortMode::Live { now_ns } | PortMode::Probe { now_ns, .. } => *now_ns,
    }
}

fn share_notices(port: &mut SerialPort) -> Vec<InitNotice> {
    let SerialPort::Shared(shared) = port else {
        return Vec::new();
    };
    let SharedBody::Live(serial) = &shared.body else {
        return Vec::new();
    };
    serial
        .borrow_mut()
        .share()
        .into_iter()
        .map(share_notice)
        .collect()
}
fn share_notice(warning: ShareWarning) -> InitNotice {
    let message = match warning {
        ShareWarning::NativeHandle => messages::MSG_SHARE_HANDLE,
        ShareWarning::Exclusive => messages::MSG_SHARE_EXCLUSIVE,
        ShareWarning::Hupcl => messages::MSG_SHARE_HUPCL,
    };
    notice(Level::Warn, message)
}
pub(super) enum FeatureWrite {
    Wrote(usize),
    Failed,
    Closed,
}
pub(super) fn feature_port(
    port: &mut HidPort,
    report: &[u8],
    notices: &mut Vec<InitNotice>,
) -> bool {
    matches!(feature_write(port, report, notices), FeatureWrite::Wrote(_))
}
pub(super) fn feature_write(
    port: &mut HidPort,
    report: &[u8],
    notices: &mut Vec<InitNotice>,
) -> FeatureWrite {
    match port {
        HidPort::Live(hid) => match hid.send_feature(report) {
            Ok(len) => FeatureWrite::Wrote(len),
            Err(_) => FeatureWrite::Failed,
        },
        HidPort::Captured(log) => {
            log.push(report.to_vec());
            FeatureWrite::Wrote(report.len())
        }
        HidPort::Closed => {
            notices.push(notice(Level::Debug, messages::MSG_REVBURNER_NO_HANDLE));
            FeatureWrite::Closed
        }
    }
}
fn write_port(port: &mut HidPort, report: &[u8], notices: &mut Vec<InitNotice>) {
    match port {
        HidPort::Live(hid) => {
            let _ = hid.write(report);
        }
        HidPort::Captured(log) => log.push(report.to_vec()),
        HidPort::Closed => notices.push(notice(Level::Debug, messages::MSG_REVBURNER_NO_HANDLE)),
    }
}
pub(super) struct SimLedQuery {
    pub(super) notices: Vec<InitNotice>,
    pub(super) count: Option<i32>,
}

impl SimLedQuery {
    fn ready(notices: Vec<InitNotice>, count: i32) -> Self {
        Self {
            notices,
            count: Some(count),
        }
    }

    fn rejected(notices: Vec<InitNotice>) -> Self {
        Self {
            notices,
            count: None,
        }
    }
}

fn query_simled_count(port: &mut SerialPort) -> SimLedQuery {
    if serial_is_live(port) {
        return query_live_simled(port);
    }
    query_captured_simled(port)
}

fn serial_is_live(port: &SerialPort) -> bool {
    let SerialPort::Shared(shared) = port else {
        return false;
    };
    matches!(shared.body, SharedBody::Live(_))
}

fn query_captured_simled(port: &mut SerialPort) -> SimLedQuery {
    let reply = captured_led_reply(port);
    let mut notices = Vec::new();
    for _attempt in 0..serial::SIMLED_QUERY_ATTEMPTS {
        record_count_attempt(&mut notices);
        send_simled_count_query(port, &mut notices);
        if let Some(done) = count_from_reply(&reply, &mut notices) {
            return done;
        }
    }
    SimLedQuery::ready(notices, SIMLED_COUNT_UNSET)
}

fn query_live_simled(port: &mut SerialPort) -> SimLedQuery {
    let mut notices = Vec::new();
    for _attempt in 0..serial::SIMLED_QUERY_ATTEMPTS {
        record_count_attempt(&mut notices);
        send_simled_count_query(port, &mut notices);
        if let Some(done) = live_count_step(port, &mut notices) {
            return done;
        }
    }
    SimLedQuery::ready(notices, SIMLED_COUNT_UNSET)
}

fn live_count_step(port: &mut SerialPort, notices: &mut Vec<InitNotice>) -> Option<SimLedQuery> {
    match read_live_reply(port) {
        LiveReply::Waiting => None,
        LiveReply::Failed => {
            notices.push(notice(
                Level::Error,
                messages::simled_count_wait_message(SIMLED_INPUT_WAIT_ERROR),
            ));
            Some(SimLedQuery::rejected(std::mem::take(notices)))
        }
        LiveReply::Bytes(bytes) => count_from_reply(&bytes, notices),
    }
}

fn count_from_reply(reply: &[u8], notices: &mut Vec<InitNotice>) -> Option<SimLedQuery> {
    match serial::parse_simled_count(reply) {
        serial::SimLedCount::Waiting => None,
        serial::SimLedCount::Invalid => {
            notices.push(notice(
                Level::Error,
                messages::simled_count_invalid_message(&serial::simled_count_text(reply)),
            ));
            Some(SimLedQuery::rejected(std::mem::take(notices)))
        }
        serial::SimLedCount::Count(count) => {
            Some(SimLedQuery::ready(std::mem::take(notices), count))
        }
    }
}

fn record_count_attempt(notices: &mut Vec<InitNotice>) {
    notices.push(notice(Level::Info, messages::MSG_SIMLED_COUNT_ATTEMPT));
    notices.push(notice(Level::Debug, messages::MSG_SIMLED_COUNT_SEND));
}

fn send_simled_count_query(port: &mut SerialPort, notices: &mut Vec<InitNotice>) {
    notices.extend(serial_wait_event_notices(port));
    notices.extend(write_serial_frame(port, &serial::simled_count_query()).notices);
    notices.extend(serial_wait_event_notices(port));
}

fn captured_led_reply(port: &SerialPort) -> Vec<u8> {
    let SerialPort::Shared(shared) = port else {
        return Vec::new();
    };
    match &shared.body {
        SharedBody::Captured { led_reply, .. } => led_reply
            .clone()
            .unwrap_or_else(|| serial::SIMLED_COUNT_REPLY.to_vec()),
        SharedBody::Live(_) => Vec::new(),
    }
}

enum LiveReply {
    Waiting,
    Failed,
    Bytes(Vec<u8>),
}

fn read_live_reply(port: &mut SerialPort) -> LiveReply {
    let SerialPort::Shared(shared) = port else {
        return LiveReply::Failed;
    };
    let SharedBody::Live(serial) = &shared.body else {
        return LiveReply::Failed;
    };
    read_count_bytes(&mut serial.borrow_mut())
}

fn read_count_bytes(port: &mut RealSerial) -> LiveReply {
    let mut buf = vec![0; serial::SIMLED_READ_CAP];
    let first = match port.read_with_timeout(&mut buf, u64::from(serial::SIMLED_QUERY_WAIT_MS)) {
        Ok(read) => read,
        Err(_) => return LiveReply::Failed,
    };
    if first == 0 {
        return LiveReply::Waiting;
    }
    let mut got = buf[..first].to_vec();
    if got.len() >= serial::SIMLED_READ_CAP {
        return LiveReply::Bytes(got);
    }
    let mut more = vec![0; serial::SIMLED_READ_CAP - got.len()];
    let extra = match port.read_with_timeout(&mut more, serial::SIMLED_READ_TIMEOUT_MS) {
        Ok(read) => read,
        Err(_) => return LiveReply::Failed,
    };
    got.extend_from_slice(&more[..extra]);
    LiveReply::Bytes(got)
}

fn attach_csl(attempt: &mut PortMode<'_>) -> CslOpen {
    match attempt {
        PortMode::Live { .. } => match usb::locate_csl_pedals() {
            usb::CslLocate::Missing => CslOpen::Missing,
            usb::CslLocate::Permission => CslOpen::Permission,
            usb::CslLocate::Found(path) => open_csl_file(&path),
        },
        PortMode::Probe { sysfs, .. } => {
            let Some(probe) = sysfs else {
                return CslOpen::Missing;
            };
            match csl_attach(probe(usb::CSL_SYSFS_GLOB)) {
                CslAttach::Captured => CslOpen::Ready(CslFile::Captured { frames: Vec::new() }),
                CslAttach::Missing => CslOpen::Missing,
                CslAttach::Permission => CslOpen::Permission,
                CslAttach::OpenFailed => CslOpen::OpenFailed,
            }
        }
    }
}
fn csl_attach(code: i32) -> CslAttach {
    match code {
        CSL_PROBE_CAPTURED => CslAttach::Captured,
        CSL_PROBE_PERMISSION => CslAttach::Permission,
        CSL_PROBE_OPEN_FAILED => CslAttach::OpenFailed,
        CSL_PROBE_MISSING => CslAttach::Missing,
        _ => CslAttach::Missing,
    }
}
fn open_csl_file(path: &str) -> CslOpen {
    if path.is_empty() {
        return CslOpen::Missing;
    }
    match FileOptions::new().write(true).open(path) {
        Ok(file) => CslOpen::Ready(CslFile::Live { file }),
        Err(_) => CslOpen::OpenFailed,
    }
}
fn write_csl_bytes(file: &mut CslFile, bytes: &[u8]) {
    match file {
        CslFile::Captured { frames } => frames.push(bytes.to_vec()),
        CslFile::Live { file } => {
            let _ = file.write_all(bytes);
            let _ = file.flush();
        }
        CslFile::Closed => {}
    }
}
fn close_csl_file(file: &mut CslFile) {
    if let CslFile::Live { file } = file {
        let _ = file.flush();
    }
    if matches!(file, CslFile::Live { .. }) {
        *file = CslFile::Closed;
    }
}
pub(super) fn reject_opened_serial(port: SerialPort, mut notices: Vec<InitNotice>) -> Considered {
    if let Some(path) = final_serial_path(&port) {
        notices.push(notice(Level::Debug, messages::serial_free_message(&path)));
    }
    drop(port);
    serial_rejected(notices, messages::SERIAL_OPEN_ERROR)
}
pub(super) fn serial_baud(configured: i64) -> u32 {
    u32::try_from(configured).unwrap_or(0)
}
pub(super) fn config_i32(value: i64) -> i32 {
    i32::try_from(value).unwrap_or(if value < 0 { i32::MIN } else { i32::MAX })
}
pub(super) fn serial_open_failed(mut notices: Vec<InitNotice>) -> Considered {
    notices.push(notice(Level::Error, messages::MSG_SERIAL_OPEN_ERROR));
    serial_rejected(notices, messages::SERIAL_OPEN_ERROR)
}
pub(super) fn serial_rejected(mut notices: Vec<InitNotice>, code: i32) -> Considered {
    notices.push(notice(
        Level::Warn,
        messages::serial_init_error_message(code),
    ));
    notices.push(notice(
        Level::Warn,
        messages::could_not_initialize_message(CLASS_SERIAL),
    ));
    unopened(notices)
}
pub(super) fn serial_lookup_notices(
    path: &str,
    configured: i64,
    subtype: i32,
    init: String,
) -> Vec<InitNotice> {
    let mut notices = serial_preamble(subtype, init);
    notices.extend(serial_open_head(path, configured));
    notices
}
pub(super) fn serial_preamble(subtype: i32, init: String) -> Vec<InitNotice> {
    vec![
        notice(Level::Trace, messages::serial_subtype_message(subtype)),
        notice(Level::Info, init),
    ]
}
pub(super) fn serial_open_head(path: &str, configured: i64) -> Vec<InitNotice> {
    vec![
        notice(Level::Info, messages::MSG_SERIAL_START),
        notice(
            Level::Info,
            messages::serial_init_port_message(path, configured),
        ),
        notice(Level::Info, messages::serial_looking_message(path)),
    ]
}
fn serial_create_notices(path: &str) -> Vec<InitNotice> {
    vec![
        notice(Level::Debug, messages::MSG_SERIAL_NO_EXISTING),
        notice(Level::Info, messages::MSG_SERIAL_OPENING),
        notice(
            Level::Debug,
            messages::serial_looking_for_port_message(path),
        ),
    ]
}
pub(super) fn moza_lookup_notices(path: &str, configured: i64) -> Vec<InitNotice> {
    let mut notices = serial_preamble(
        names::SUBTYPE_SERIAL_WHEEL,
        messages::MSG_MOZA_NEW_INIT.to_string(),
    );
    notices.extend(serial_open_head(path, configured));
    notices
}
fn moza_ready_notices(baud: u32) -> Vec<InitNotice> {
    vec![
        notice(Level::Debug, messages::MSG_SERIAL_PORT_OPENED),
        notice(Level::Debug, messages::serial_baud_message(baud)),
        notice(Level::Debug, messages::MSG_SERIAL_SETUP_OK),
    ]
}

impl HidPort {
    pub(super) fn write(&mut self, report: &[u8], notices: &mut Vec<InitNotice>) {
        write_port(self, report, notices);
    }

    pub(super) fn is_live(&self) -> bool {
        matches!(self, Self::Live(_))
    }

    pub(super) fn is_closed(&self) -> bool {
        matches!(self, Self::Closed)
    }

    pub(super) fn handle_code(&self) -> i32 {
        match self {
            Self::Live(hid) => hid.handle_code(),
            Self::Captured(_) | Self::Closed => messages::SIMNET_CAPTURED_HANDLE,
        }
    }

    pub(super) fn captured(&self) -> Option<&[Vec<u8>]> {
        match self {
            Self::Captured(log) => Some(log),
            _ => None,
        }
    }

    pub(super) fn close(&mut self) {
        if self.is_live() {
            *self = Self::Closed;
        }
    }
}

impl SerialPort {
    pub(super) fn write(&mut self, frame: &[u8]) -> Vec<InitNotice> {
        write_serial_frame(self, frame).notices
    }

    pub(super) fn write_frames(&mut self, frames: &[Vec<u8>]) -> SerialIo {
        write_serial_frames(self, frames)
    }

    pub(super) fn write_message(&mut self, message: &str) -> Vec<InitNotice> {
        write_arduino_message(self, message)
    }

    pub(super) fn allow_sharing(&mut self) -> Vec<InitNotice> {
        share_notices(self)
    }

    pub(super) fn query_simled_count(&mut self) -> SimLedQuery {
        query_simled_count(self)
    }

    pub(super) fn captured(&self) -> Option<Vec<Vec<u8>>> {
        let Self::Shared(shared) = self else {
            return None;
        };
        let SharedBody::Captured { frames, .. } = &shared.body else {
            return None;
        };
        Some(frames.borrow().clone())
    }

    pub(super) fn baud(&self) -> Option<u32> {
        match self {
            Self::Shared(shared) => Some(shared.baud),
            Self::Closed => None,
        }
    }

    pub(super) fn close(&mut self, notices: &mut Vec<InitNotice>) {
        if let Some(path) = final_serial_path(self) {
            notices.push(notice(Level::Debug, messages::serial_free_message(&path)));
        }
        *self = Self::Closed;
    }
}

impl CslFile {
    pub(super) fn captured(&self) -> Option<&[Vec<u8>]> {
        match self {
            Self::Captured { frames } => Some(frames),
            _ => None,
        }
    }

    pub(super) fn write(&mut self, bytes: &[u8]) {
        write_csl_bytes(self, bytes);
    }

    pub(super) fn close(&mut self) {
        close_csl_file(self);
    }
}

pub(super) struct PortFactory<'a> {
    mode: PortMode<'a>,
    serial: SerialRegistry,
}

impl<'a> PortFactory<'a> {
    pub(super) fn open_hid(&mut self, vendor: u16, product: u16) -> OpenedHid {
        open_hid(&mut self.mode, vendor, product)
    }

    pub(super) fn open_csl(&mut self) -> CslOpen {
        attach_csl(&mut self.mode)
    }

    pub(super) fn open_serial(&mut self, path: &str, baud: u32) -> OpenedSerial {
        open_serial(&mut self.serial, &mut self.mode, path, baud)
    }

    pub(super) fn now_ns(&self) -> u64 {
        attempt_now(&self.mode)
    }

    pub(super) fn new(mode: PortMode<'a>) -> Self {
        Self {
            mode,
            serial: SerialRegistry::new(),
        }
    }
}
