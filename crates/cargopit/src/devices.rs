//! Device scheduling statistics for the play session.

use cargopit_config::config::CargopitConfig;
use cargopit_devices::adapters::{self, OpenedDevices};
use cargopit_devices::telemetry::Telemetry;
use cargopit_devices::transport::{PulseSession, ShakerRequest};
use cargopit_devices::SimDevice;

use crate::{games, log::Level, shaker_trace};

pub use adapters::{
    device_effect, device_kind, device_skip, entry_kind, profile_index, DeviceSkip, InitNotice,
    REVBURNER_PRODUCT_ID, REVBURNER_VENDOR_ID,
};

#[derive(Clone, Default)]
struct Counters {
    updates: u64,
    overruns: u64,
}

pub struct LoadedDevices {
    opened: OpenedDevices,
    counters: Vec<Counters>,
}

pub struct ProfileLoad {
    pub devices: LoadedDevices,
    pub setup_notices: Vec<InitNotice>,
    pub notices: Vec<InitNotice>,
}

impl From<adapters::ProfileLoad> for ProfileLoad {
    fn from(load: adapters::ProfileLoad) -> Self {
        Self {
            devices: LoadedDevices::new(load.devices),
            setup_notices: load.setup_notices,
            notices: load.notices,
        }
    }
}

impl LoadedDevices {
    fn new(opened: OpenedDevices) -> Self {
        let counters = vec![Counters::default(); opened.len()];
        Self { opened, counters }
    }

    pub fn from_config(config: &CargopitConfig, requested_index: i32, disable_audio: bool) -> Self {
        let Some(index) = profile_index(config.profiles.len(), requested_index) else {
            return Self::empty();
        };
        const INITIAL_TIME_NS: u64 = 0;
        open_profile_at(config, index, disable_audio, INITIAL_TIME_NS, true, None).devices
    }

    pub fn empty() -> Self {
        Self::new(OpenedDevices::empty())
    }

    pub fn len(&self) -> usize {
        self.opened.len()
    }

    pub fn is_empty(&self) -> bool {
        self.opened.is_empty()
    }

    pub fn device(&self, index: usize) -> Option<&SimDevice> {
        self.opened.device(index)
    }

    pub fn updates(&self, index: usize) -> u64 {
        self.counters.get(index).map_or(0, |count| count.updates)
    }

    pub fn overruns(&self, index: usize) -> u64 {
        self.counters.get(index).map_or(0, |count| count.overruns)
    }

    pub fn record_overruns(&mut self, index: usize, missed: u64) {
        if let Some(count) = self.counters.get_mut(index) {
            count.overruns = count.overruns.saturating_add(missed);
        }
    }

    pub fn tick(&mut self, index: usize, frame: &Telemetry, now_ns: u64) -> Vec<InitNotice> {
        let Some(count) = self.counters.get_mut(index) else {
            return Vec::new();
        };
        count.updates = count.updates.wrapping_add(1);
        self.opened.tick(index, frame, now_ns)
    }

    pub fn release(&mut self, now_ns: u64) -> Vec<InitNotice> {
        let mut notices: Vec<_> = self
            .counters
            .iter()
            .enumerate()
            .map(|(index, count)| InitNotice {
                level: Level::Info,
                message: games::device_runner_message(
                    i32::try_from(index).unwrap_or(i32::MAX),
                    count.updates,
                    count.overruns,
                ),
            })
            .collect();
        notices.extend(self.opened.release(now_ns));
        notices
    }

    pub fn effect(&self, index: usize) -> Option<i32> {
        self.opened.effect(index)
    }

    pub fn needs_tyre_diameter(&self) -> bool {
        self.opened.needs_tyre_diameter()
    }

    pub fn interval_ms(&self, index: usize) -> u64 {
        self.opened.interval_ms(index)
    }

    pub fn enable_shaker_trace(&self) -> Vec<shaker_trace::Source> {
        (0..self.len())
            .filter_map(|index| {
                let request = self.opened.captured_sound(index)?.clone();
                let voice = self.opened.sound_voice(index)?.clone();
                voice
                    .lock()
                    .unwrap_or_else(|err| err.into_inner())
                    .enable_command_trace();
                Some(shaker_trace::Source { request, voice })
            })
            .collect()
    }

    pub fn captured_sound(&self, index: usize) -> Option<&ShakerRequest> {
        self.opened.captured_sound(index)
    }

    pub fn rendered_sound(&self, index: usize, nbytes: usize) -> Option<Vec<u8>> {
        self.opened.rendered_sound(index, nbytes)
    }

    pub fn hid_handles(&self) -> usize {
        self.opened.hid_handles()
    }

    pub fn captured_reports(&self, index: usize) -> Option<&[Vec<u8>]> {
        self.opened.captured_reports(index)
    }

    pub fn captured_sysfs(&self, index: usize) -> Option<&[Vec<u8>]> {
        self.opened.captured_sysfs(index)
    }

    pub fn captured_serial(&self, index: usize) -> Option<Vec<Vec<u8>>> {
        self.opened.captured_serial(index)
    }

    pub fn opened_serial_baud(&self, index: usize) -> Option<u32> {
        self.opened.opened_serial_baud(index)
    }
}

pub fn open_profile_at(
    config: &CargopitConfig,
    index: usize,
    disable_audio: bool,
    now_ns: u64,
    supports_haptics: bool,
    pulse: Option<&mut PulseSession>,
) -> ProfileLoad {
    adapters::open_profile_at(
        config,
        index,
        disable_audio,
        now_ns,
        supports_haptics,
        pulse,
    )
    .into()
}

pub fn open_profile_probed<F>(
    config: &CargopitConfig,
    index: usize,
    disable_audio: bool,
    use_pulses: bool,
    probe: F,
) -> ProfileLoad
where
    F: FnMut(u16, u16) -> bool,
{
    adapters::open_profile_probed(config, index, disable_audio, use_pulses, probe).into()
}

pub fn open_profile_ports<H, S>(
    config: &CargopitConfig,
    index: usize,
    disable_audio: bool,
    use_pulses: bool,
    now_ns: u64,
    hid: H,
    serial: S,
) -> ProfileLoad
where
    H: FnMut(u16, u16) -> bool,
    S: FnMut(&str) -> bool,
{
    adapters::open_profile_ports(
        config,
        index,
        disable_audio,
        use_pulses,
        now_ns,
        hid,
        serial,
    )
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cargopit_config::config::{CargopitConfig, DeviceEntry, SimProfile};
    use cargopit_config::{keys, names};
    use cargopit_devices::telemetry::Telemetry;

    #[test]
    fn release_reports_scheduler_counts_before_device_notices() {
        let config = single_device_profile(revburner_entry());
        let mut loaded = open_profile_probed(&config, 0, false, false, |_, _| true).devices;
        assert_eq!(loaded.len(), 1);
        let _ = loaded.tick(0, &Telemetry::new(), PROBE_OPEN_NS);
        const MISSED_TICKS: u64 = 3;
        loaded.record_overruns(0, MISSED_TICKS);
        assert_eq!(loaded.updates(0), 1);
        assert_eq!(loaded.overruns(0), MISSED_TICKS);
        let released = loaded.release(PROBE_OPEN_NS);
        assert_eq!(
            released[0].message,
            games::device_runner_message(0, 1, MISSED_TICKS)
        );
        assert_eq!(released[1].message, games::MSG_USB_DEVICE_FREE);
    }

    fn revburner_entry() -> DeviceEntry {
        let mut entry = DeviceEntry::new();
        entry.set_str(keys::KEY_DEVICE, keys::CLASS_USB);
        entry.set_str(keys::KEY_TYPE, keys::TYPE_TACHOMETER);
        let xml = cargopit_config::paths::source_root()
            .join(keys::CONF_DIRNAME)
            .join(keys::REVBURNER_XML_NAME);
        entry.set_str(keys::KEY_CONFIG, xml.to_str().expect("tach fixture path"));
        entry
    }

    #[test]
    fn sound_device_tests_render_a_shake() {
        const EFFECTS: &[(&str, i32)] = &[
            ("Engine", names::EFFECT_ENGINE),
            ("Gear", names::EFFECT_GEAR),
            ("TyreSlip", names::EFFECT_TYRE_SLIP),
            ("TyreLock", names::EFFECT_TYRE_LOCK),
            ("ABS", names::EFFECT_ABS),
            ("Suspension", names::EFFECT_SUSPENSION),
        ];
        const FOCUSED_DEVICE: Option<u32> = Some(0);
        const WHOLE_PROFILE: Option<u32> = None;
        for (name, effect) in EFFECTS {
            assert!(
                effect_test_shakes(name, *effect, FOCUSED_DEVICE),
                "{name} focused device test rendered silence"
            );
            assert!(
                effect_test_shakes(name, *effect, WHOLE_PROFILE),
                "{name} profile test rendered silence"
            );
        }
    }

    fn effect_test_shakes(name: &str, effect: i32, device_index: Option<u32>) -> bool {
        let loaded = open_haptic_sound(name);
        if loaded.devices.is_empty() {
            return false;
        }
        let subject =
            crate::testmode::TestSubject::haptic(cargopit_devices::DeviceKind::Sound, effect);
        let options = crate::testmode::RunOptions {
            subjects: &[subject],
            device_index,
            trace: false,
            publish: false,
        };
        let mut devices = loaded.devices;
        let mut heard = false;
        let mut tick_index = 0u64;
        let nbytes = sound_render_bytes();
        crate::testmode::run_frames_with_device(
            &options,
            &mut |_| false,
            &mut |_| {},
            &mut |bytes| {
                heard = heard || shake_from_test_frame(&mut devices, bytes, tick_index, nbytes);
                tick_index = tick_index.saturating_add(1);
            },
        );
        heard
    }

    fn shake_from_test_frame(
        devices: &mut LoadedDevices,
        bytes: &[u8],
        tick_index: u64,
        nbytes: usize,
    ) -> bool {
        let Some(buf) = simapi_sys::SimDataBuf::from_bytes(bytes) else {
            return false;
        };
        let frame = Telemetry::from_buf(buf);
        let now_ns = SOUND_TICK_NS.saturating_mul(tick_index.saturating_add(1));
        let _ = devices.tick(0, &frame, now_ns);
        let Some(pcm) = devices.rendered_sound(0, nbytes) else {
            return false;
        };
        pcm.iter().any(|byte| *byte != 0)
    }

    fn sound_render_bytes() -> usize {
        const BYTES_PER_SAMPLE: usize = 2;
        const RENDER_FRAMES: usize = 48;
        let channels = usize::try_from(SOUND_CHANNELS).unwrap_or(0);
        RENDER_FRAMES * BYTES_PER_SAMPLE * channels
    }

    fn open_haptic_sound(effect: &str) -> ProfileLoad {
        open_profile_at(
            &single_device_profile(sound_entry(effect, Some(SOUND_TYRE_ALL))),
            0,
            false,
            PROBE_OPEN_NS,
            true,
            None,
        )
    }
    fn single_device_profile(device: DeviceEntry) -> CargopitConfig {
        CargopitConfig {
            profiles: vec![SimProfile {
                devices: vec![device],
                ..SimProfile::default()
            }],
            extra: Vec::new(),
        }
    }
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
        device.set_int(keys::KEY_PAN, PAN_ALL);
        device.set_int(keys::KEY_FREQUENCY, SOUND_FREQUENCY);
        device.set_int(keys::KEY_NOISE, SOUND_NOISE);
        device.set_float(keys::KEY_DURATION, SOUND_DURATION_S);
        device
    }
    const SOUND_CHANNELS: i64 = 2;
    const SOUND_TICK_NS: u64 = 16_000_000;
    const SOUND_SINK: &str = "alsa_output.usb-test.analog-stereo";
    const SOUND_FPS: i64 = 60;
    const SOUND_VOLUME: i64 = 40;
    const SOUND_OTHER_VOLUME: i64 = 80;
    const SOUND_FREQUENCY: i64 = 50;
    const SOUND_DURATION_S: f64 = 0.1;
    const SOUND_NOISE: i64 = 0;
    const SOUND_TYRE_ALL: &str = "ALL";
    const PROBE_OPEN_NS: u64 = 0;
    const PAN_ALL: i64 = -1;
}
