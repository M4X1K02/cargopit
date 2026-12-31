use super::*;
use crate::sound;

struct SoundAdapter {
    request: Option<ShakerRequest>,
    voice: Option<SharedShaker>,
}

impl DeviceAdapter for SoundAdapter {
    fn tick(&mut self, frame: &Telemetry, now_ns: u64) -> Vec<InitNotice> {
        let Some(voice) = &self.voice else {
            return Vec::new();
        };
        let mut voice = voice.lock().unwrap_or_else(|poison| poison.into_inner());
        let played = voice.update_traced(frame, &VirtualClock::from_monotonic_ns(now_ns));
        let mut notices = haptic_notices(&played.traces);
        if let Some(step) = played.tick {
            notices.push(notice(Level::Trace, sound_tick_message(&step)));
        }
        notices
    }

    fn sound_request(&self) -> Option<&ShakerRequest> {
        self.request.as_ref()
    }

    fn sound_voice(&self) -> Option<&SharedShaker> {
        self.voice.as_ref()
    }
}

fn consider_sound(
    entry: &DeviceEntry,
    slot: i32,
    id: i32,
    disable_audio: bool,
    supports_haptics: bool,
    pulse: Option<&mut PulseSession>,
) -> Considered {
    if let Some(skip) = device_skip(entry, disable_audio) {
        return skipped(Vec::new(), skip, slot);
    }
    let Some(effect) = device_effect(entry) else {
        return consider_closed(entry, slot, disable_audio);
    };
    finish_sound(entry, id, effect, supports_haptics, pulse)
}
fn finish_sound(
    entry: &DeviceEntry,
    id: i32,
    effect: i32,
    supports_haptics: bool,
    pulse: Option<&mut PulseSession>,
) -> Considered {
    let opened = sound_host::open_sound(entry, effect, &sound_sink(entry), supports_haptics);
    let ready = opened.ready;
    let request = opened.request.clone();
    let voice = opened.voice.clone();
    let mut notices = sound_notices(opened);
    if !ready {
        notices.push(notice(
            Level::Warn,
            messages::could_not_initialize_message(CLASS_SOUND),
        ));
        return unopened(notices);
    }
    let adapter = SoundAdapter { request, voice };
    if !link_prepared_sound(pulse, &adapter, &mut notices) {
        return unopened(notices);
    }
    Considered {
        setup_notices: Vec::new(),
        notices,
        opened: Some(build_device(entry, id, Box::new(adapter))),
    }
}
fn link_prepared_sound(
    pulse: Option<&mut PulseSession>,
    adapter: &SoundAdapter,
    notices: &mut Vec<InitNotice>,
) -> bool {
    const MSG_WAITING_FOR_SINK: &str = "Sound device will retry its configured sink";
    let Some(session) = pulse else {
        return true;
    };
    let Some(request) = adapter.request.as_ref() else {
        return true;
    };
    if let Err(err) = session.connect_shaker(request, adapter.voice.clone()) {
        notices.push(notice(
            Level::Error,
            messages::sound_connect_error(&request.node, &request.sink, &err),
        ));
        if session.sink_retry_enabled() && !request.sink.trim().is_empty() {
            session.queue_shaker(request.clone(), adapter.voice.clone());
            notices.push(notice(Level::Warn, MSG_WAITING_FOR_SINK));
            return true;
        }
        notices.push(notice(
            Level::Warn,
            messages::could_not_initialize_message(CLASS_SOUND),
        ));
        return false;
    }
    true
}
fn sound_entry(entry: &DeviceEntry) -> bool {
    entry_kind(entry) == DeviceKind::Sound && device_effect(entry).is_some()
}
fn sound_notices(opened: sound_host::SoundOpen) -> Vec<InitNotice> {
    opened
        .notices
        .into_iter()
        .map(|(level, message)| notice(level, message))
        .collect()
}
fn sound_sink(entry: &DeviceEntry) -> String {
    entry
        .get_str(keys::KEY_DEVID)
        .map(str::trim)
        .filter(|sink| !sink.is_empty())
        .unwrap_or("")
        .to_string()
}
pub(super) fn sound_tick_message(step: &sound::SoundTick) -> String {
    match step {
        sound::SoundTick::Engine(tick) => messages::engine_rumble_message(
            tick.rpm,
            tick.firing_hz,
            tick.tone_hz,
            tick.throttle,
            tick.amplitude,
        ),
        sound::SoundTick::Gear(tick) => messages::gear_frequency_message(tick.frequency),
        sound::SoundTick::Continuous(tick) => {
            messages::continuous_tone_message(tick.level, tick.frequency, tick.amplitude)
        }
        sound::SoundTick::Abs(tick) => messages::abs_vibration_message(
            tick.level,
            tick.frequency,
            tick.amplitude,
            tick.pulse_hz,
        ),
        sound::SoundTick::Suspension(tick) => {
            messages::suspension_vibration_message(tick.level, tick.frequency, tick.amplitude)
        }
    }
}

pub(super) const SOUND: Family = Family {
    matches: sound_entry,
    open: |entry, o, _ports, pulse| {
        consider_sound(
            entry,
            o.slot,
            o.id,
            o.disable_audio,
            o.supports_haptics,
            pulse,
        )
    },
};
