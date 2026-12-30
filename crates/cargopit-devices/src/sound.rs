//! Shaker DSP. PCM matches the C capture goldens with noise disabled.
//! Live playback updates a `ShakerVoice` from telemetry and renders the same tone.

use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};

use crate::clock::{Clock, VirtualClock};
use crate::haptic::{
    band_frequency_hz, chassis_is_rolling, HapticEffect, HapticSettings, HapticTrace, TyreId,
    VibrationEffect,
};
use crate::telemetry::Telemetry;

const ORIGIN_US: u64 = 1_000_000;
const TICK_US: u64 = 16_000;
const CLOCK_MONOTONIC: i32 = 1;
const SINK_NAME: &str = "parity-shaker";
const APP_NAME: &str = "Cargopit";
const STREAM_INDEX: u32 = 1;
const SINK_UNMUTED: i32 = 0;
const CHANNELS: usize = 2;
const SHAKER_CHANNEL_MIN: u8 = 1;
const SAMPLE_RATE: f64 = 48_000.0;
const PCM_FRAMES: usize = 48;
const BYTES_PER_SAMPLE: usize = 2;
const HAPTIC_HZ: u32 = 40;
const HAPTIC_AMP: u32 = 100;
const HAPTIC_THRESHOLD: f64 = 0.2;
const HAPTIC_DURATION_S: f64 = 0.10;
const AMPLITUDE_UNITY: u32 = cargopit_config::shaker_trace::COMMAND_AMPLITUDE_UNITY;
const TONE_MIN_HZ: f64 = 32.0;
const TONE_MAX_HZ: f64 = 120.0;
const OUTPUT_LP_HZ: f64 = TONE_MAX_HZ;
const ENGINE_CYLINDERS: f64 = 4.0;
const ENGINE_STROKE_CYCLES: f64 = 2.0;
const SECONDS_PER_MINUTE: f64 = 60.0;
const ENGINE_IDLE_AMP: f64 = 0.20;
const ENGINE_LOAD_WEIGHT: f64 = 0.75;
const ENGINE_RPM_WEIGHT: f64 = 0.12;
const ENGINE_HARMONIC2_GAIN: f64 = 0.0;
const ENGINE_HARMONIC3_GAIN: f64 = 0.0;
const ENGINE_PULSE_DEPTH: f64 = 0.0;
const GEAR_DECAY_K: f64 = 3.0;
const GEAR_DURATION_S: f64 = 0.10;
const GEAR_HIT_LEVEL: f64 = 1.0;
const GEAR_NEUTRAL: u32 = 1;
const ATTACK_S: f64 = 0.008;
const RELEASE_S: f64 = 0.150;
const FREQ_SMOOTH_S: f64 = 0.018;
const AMP_SMOOTH_S: f64 = 0.025;
const SILENCE_GAIN: f64 = 0.001;
const MAX_DRIVE: f64 = 0.40;
const SLIP_PLAY_REF: f64 = 0.35;
const ABS_PLAY_REF: f64 = 0.25;
const ABS_PULSE_ON_S: f64 = 0.050;
const ABS_PULSE_PERIOD_S: f64 = 0.125;
const ABS_PULSE_HZ: f64 = 1.0 / ABS_PULSE_PERIOD_S;
const ABS_PULSE_DUTY: f64 = ABS_PULSE_ON_S / ABS_PULSE_PERIOD_S;
const ABS_PULSE_DEPTH: f64 = 1.0;
const SUSP_PLAY_REF: f64 = 8.0;
const SUSP_GAMMA: f64 = 0.50;
const SUSPENSION_HIT_S: f64 = 0.10;
const SLIP_WOBBLE_HZ: f64 = 4.0;
const SLIP_WOBBLE_DEPTH: f64 = 0.65;
const SLIP_WOBBLE_DUTY: f64 = 0.0;
const HARMONIC2: f64 = 2.0;
const HARMONIC3: f64 = 3.0;
const I16_MAX: f64 = 32_767.0;
const I16_MIN: f64 = -32_768.0;
const NOISE_BIPOLAR_SPAN: f64 = 2.0;
const NOISE_BIPOLAR_OFFSET: f64 = 1.0;
const NOISE_OFF: f64 = 0.0;
const CLOCK_OP: &str = concat!("clock_", "gettime");

pub type SharedShaker = Arc<Mutex<ShakerVoice>>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoundTick {
    Engine(SoundEngineTick),
    Gear(SoundGearTick),
    Continuous(SoundToneTick),
    Abs(SoundAbsTick),
    Suspension(SoundToneTick),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SoundPlay {
    pub tick: Option<SoundTick>,
    pub traces: Vec<HapticTrace>,
}

fn silent_sound() -> SoundPlay {
    SoundPlay {
        tick: None,
        traces: Vec::new(),
    }
}

fn sound_tick(tick: SoundTick) -> SoundPlay {
    SoundPlay {
        tick: Some(tick),
        traces: Vec::new(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundEngineTick {
    pub rpm: u32,
    pub firing_hz: f64,
    pub tone_hz: f64,
    pub throttle: f64,
    pub amplitude: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundGearTick {
    pub frequency: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundToneTick {
    pub level: f64,
    pub frequency: f64,
    pub amplitude: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundAbsTick {
    pub level: f64,
    pub frequency: f64,
    pub amplitude: u32,
    pub pulse_hz: f64,
}

pub struct ShakerVoice {
    tone: Tone,
    channels: usize,
    peaks: Option<cargopit_config::shaker_trace::Peaks>,
    connected: bool,
    #[cfg(test)]
    renders: u64,
}

impl ShakerVoice {
    pub fn new(settings: HapticSettings, channels: u8, noise_hz: f64) -> Self {
        let channels = usize::from(channels.max(SHAKER_CHANNEL_MIN));
        let mut tone = Tone::from_settings(settings);
        tone.noise = noise_hz;
        Self {
            tone,
            channels,
            peaks: None,
            connected: false,
            #[cfg(test)]
            renders: 0,
        }
    }

    /// Number of interleaved output channels produced by this voice.
    pub fn channels(&self) -> u8 {
        self.channels as u8
    }

    #[cfg(test)]
    pub(crate) fn renders(&self) -> u64 {
        self.renders
    }

    pub fn update(&mut self, frame: &Telemetry, clock: &impl Clock) -> Option<SoundTick> {
        self.update_traced(frame, clock).tick
    }

    pub fn update_traced(&mut self, frame: &Telemetry, clock: &impl Clock) -> SoundPlay {
        let played = self.tone.update(frame, clock);
        if let Some(peaks) = self.peaks.as_mut() {
            peaks.record(
                cargopit_config::shaker_trace::current_slot(),
                self.tone.curr_frequency,
                self.tone.curr_amplitude,
            );
        }
        played
    }

    pub fn enable_command_trace(&mut self) {
        self.peaks = Some(cargopit_config::shaker_trace::Peaks::default());
    }

    pub fn command_trace(&self, slot: u64) -> Vec<cargopit_config::shaker_trace::Point> {
        self.peaks
            .as_ref()
            .map_or_else(Vec::new, |peaks| peaks.points(slot))
    }

    pub(crate) fn set_connected(&mut self, connected: bool) {
        self.connected = connected;
    }

    pub fn connected(&self) -> bool {
        self.connected
    }

    /// True after the command has ended and the rendered release has faded.
    pub fn is_silent(&self) -> bool {
        self.tone.curr_frequency <= 0.0 && self.tone.play_gain <= SILENCE_GAIN
    }

    pub fn render(&mut self, nbytes: usize) -> Vec<u8> {
        #[cfg(test)]
        {
            self.renders = self.renders.saturating_add(1);
        }
        self.tone.render_bytes(nbytes, self.channels)
    }
}

pub const SOUND_DEVICES: &[&str] = &[
    "sound_engine",
    "sound_gear",
    "sound_slip",
    "sound_lock",
    "sound_abs",
    "sound_suspension",
];

struct Log {
    tick: Cell<u32>,
    lines: RefCell<String>,
    clock: RefCell<VirtualClock>,
}

struct Trace<'a> {
    log: &'a Log,
}

struct Coeff {
    rate: f64,
    attack: f64,
    release: f64,
    freq: f64,
    amp: f64,
}

struct Tone {
    effect: VibrationEffect,
    frequency: u32,
    frequency_max: u32,
    duration: f64,
    haptic: HapticEffect,
    curr_duration: f64,
    phase: f64,
    curr_amplitude: u32,
    curr_frequency: f64,
    play_frequency: f64,
    play_gain: f64,
    play_amplitude: f64,
    harmonic2_gain: f64,
    harmonic3_gain: f64,
    pulse_hz: f64,
    pulse_phase: f64,
    pulse_depth: f64,
    pulse_duty: f64,
    lp1: f64,
    lp2: f64,
    last_gear: u32,
    suspension_held: bool,
    noise: f64,
}

impl Log {
    fn new() -> Self {
        let mut clock = VirtualClock::new();
        clock.advance_us(ORIGIN_US);
        Self {
            tick: Cell::new(0),
            lines: RefCell::new(String::new()),
            clock: RefCell::new(clock),
        }
    }

    fn text(&self) -> String {
        self.lines.borrow().clone()
    }

    fn set_tick(&self, tick: u32) {
        self.tick.set(tick);
    }

    fn advance_tick(&self) {
        self.clock.borrow_mut().advance_us(TICK_US);
    }

    fn op(&self, name: &str, detail: &str) {
        let ms = self.clock.borrow().monotonic_ms();
        let line = format!("tick {} t_ms {ms} {name} {detail}\n", self.tick.get());
        self.lines.borrow_mut().push_str(&line);
    }

    fn bytes(&self, data: &[u8]) {
        let mut hex = String::with_capacity(data.len() * 2);
        for byte in data {
            hex.push_str(&format!("{byte:02x}"));
        }
        self.op("pa_stream_write", &hex);
    }

    fn open(&self, stream: &str, sink: &str) {
        self.op("pa_threaded_mainloop_new", "");
        self.op("pa_context_new", APP_NAME);
        self.op("pa_threaded_mainloop_start", "");
        self.op("pa_context_connect", "");
        self.op("pa_stream_new", stream);
        self.op("pa_stream_connect_playback", sink);
        self.op(
            "pa_context_set_sink_input_mute",
            &format!("index={STREAM_INDEX} mute={SINK_UNMUTED}"),
        );
    }

    fn close(&self) {
        self.op("pa_stream_disconnect", "");
        self.op("pa_context_unref", "");
        self.op("pa_threaded_mainloop_free", "");
    }
}

impl Clock for Trace<'_> {
    fn monotonic_ms(&self) -> u64 {
        self.log.clock.borrow().monotonic_ms()
    }

    fn monotonic_us(&self) -> u64 {
        self.log.clock.borrow().monotonic_us()
    }

    fn monotonic_ns(&self) -> u64 {
        let ns = self.log.clock.borrow().monotonic_ns();
        self.log
            .op(CLOCK_OP, &format!("clk={CLOCK_MONOTONIC} ns={ns}"));
        ns
    }

    fn wall_ms(&self) -> u64 {
        self.log.clock.borrow().wall_ms()
    }
}

pub fn capture_sound(name: &str, frames: &[Telemetry]) -> Option<String> {
    let effect = effect_for(name)?;
    let log = Log::new();
    log.open(stream_name(effect), SINK_NAME);
    let mut tone = Tone::from_settings(capture_settings(effect));
    let clock = Trace { log: &log };
    for (index, frame) in frames.iter().enumerate() {
        log.set_tick(index as u32);
        tone.update(frame, &clock);
        log.bytes(&tone.render());
        log.advance_tick();
    }
    log.close();
    Some(log.text())
}

fn effect_for(name: &str) -> Option<VibrationEffect> {
    match name {
        "sound_engine" => Some(VibrationEffect::EngineRpm),
        "sound_gear" => Some(VibrationEffect::GearShift),
        "sound_slip" => Some(VibrationEffect::TyreSlip),
        "sound_lock" => Some(VibrationEffect::TyreLock),
        "sound_abs" => Some(VibrationEffect::AbsBrakes),
        "sound_suspension" => Some(VibrationEffect::Suspension),
        _ => None,
    }
}

fn stream_name(effect: VibrationEffect) -> &'static str {
    match effect {
        VibrationEffect::EngineRpm => "Engine",
        VibrationEffect::GearShift => "Gear",
        VibrationEffect::AbsBrakes => "ABS",
        VibrationEffect::TyreSlip => "TyreSlip",
        VibrationEffect::TyreLock => "TyreLock",
        VibrationEffect::Suspension => "Suspension",
    }
}

fn capture_settings(effect: VibrationEffect) -> HapticSettings {
    HapticSettings {
        effect,
        tyre: TyreId::AllFour,
        frequency: HAPTIC_HZ,
        amplitude: HAPTIC_AMP,
        threshold: HAPTIC_THRESHOLD,
        duration: HAPTIC_DURATION_S,
        ..HapticSettings::default()
    }
}

impl Tone {
    fn from_settings(settings: HapticSettings) -> Self {
        let effect = settings.effect;
        let duration = if effect == VibrationEffect::GearShift {
            if settings.duration > 0.0 {
                settings.duration
            } else {
                GEAR_DURATION_S
            }
        } else {
            0.0
        };
        Self {
            effect,
            frequency: settings.frequency,
            frequency_max: settings.frequency_max,
            duration,
            haptic: HapticEffect::new(&settings),
            curr_duration: 0.0,
            phase: 0.0,
            curr_amplitude: 0,
            curr_frequency: 0.0,
            play_frequency: 0.0,
            play_gain: 0.0,
            play_amplitude: 0.0,
            harmonic2_gain: 0.0,
            harmonic3_gain: 0.0,
            pulse_hz: 0.0,
            pulse_phase: 0.0,
            pulse_depth: 0.0,
            pulse_duty: 0.0,
            lp1: 0.0,
            lp2: 0.0,
            last_gear: GEAR_NEUTRAL,
            suspension_held: false,
            noise: NOISE_OFF,
        }
    }

    fn update(&mut self, frame: &Telemetry, clock: &impl Clock) -> SoundPlay {
        match self.effect {
            VibrationEffect::EngineRpm => match self.update_engine(frame) {
                Some(tick) => sound_tick(tick),
                None => silent_sound(),
            },
            VibrationEffect::GearShift => match self.update_gear(frame) {
                Some(tick) => sound_tick(tick),
                None => silent_sound(),
            },
            VibrationEffect::TyreSlip => self.update_slip(frame, clock),
            VibrationEffect::TyreLock => self.update_continuous(frame, clock, SLIP_PLAY_REF),
            VibrationEffect::AbsBrakes => self.update_abs(frame, clock),
            VibrationEffect::Suspension => self.update_suspension(frame, clock),
        }
    }

    fn update_engine(&mut self, frame: &Telemetry) -> Option<SoundTick> {
        let rpm = engine_play_rpm(frame);
        if rpm == 0 || frame.maxrpm() == 0 {
            self.silence_engine();
            return None;
        }
        let amp = engine_amp_frac(frame.gas(), rpm, frame.maxrpm());
        self.duration = 0.0;
        self.curr_frequency = engine_tone_hz(
            rpm,
            frame.idlerpm(),
            frame.maxrpm(),
            f64::from(self.frequency),
            f64::from(self.frequency_max),
        );
        self.curr_amplitude = self.haptic.modulated_sound_amplitude(amp, AMPLITUDE_UNITY);
        self.harmonic2_gain = ENGINE_HARMONIC2_GAIN;
        self.harmonic3_gain = ENGINE_HARMONIC3_GAIN;
        self.pulse_depth = ENGINE_PULSE_DEPTH;
        self.pulse_hz = 0.0;
        Some(SoundTick::Engine(SoundEngineTick {
            rpm,
            firing_hz: engine_firing_hz(rpm),
            tone_hz: self.curr_frequency,
            throttle: frame.gas(),
            amplitude: self.curr_amplitude,
        }))
    }

    fn silence_engine(&mut self) {
        self.curr_frequency = 0.0;
        self.curr_amplitude = 0;
        self.pulse_hz = 0.0;
    }

    fn update_gear(&mut self, frame: &Telemetry) -> Option<SoundTick> {
        if self.last_gear == frame.gear() {
            return None;
        }
        self.last_gear = frame.gear();
        let frequency = f64::from(self.frequency);
        let amplitude = self
            .haptic
            .modulated_sound_amplitude(GEAR_HIT_LEVEL, AMPLITUDE_UNITY);
        self.begin_decay(frequency, amplitude, self.duration);
        Some(SoundTick::Gear(SoundGearTick { frequency }))
    }

    fn update_slip(&mut self, frame: &Telemetry, clock: &impl Clock) -> SoundPlay {
        let played = self.update_continuous(frame, clock, SLIP_PLAY_REF);
        if played.tick.is_none() {
            self.clear_wobble();
            return played;
        }
        self.pulse_hz = SLIP_WOBBLE_HZ;
        self.pulse_depth = SLIP_WOBBLE_DEPTH;
        self.pulse_duty = SLIP_WOBBLE_DUTY;
        played
    }

    fn update_continuous(
        &mut self,
        frame: &Telemetry,
        clock: &impl Clock,
        play_ref: f64,
    ) -> SoundPlay {
        let played = self.haptic.play_with_clock_traced(frame, clock);
        let Some(level) = play_level(played.value, play_ref) else {
            self.curr_frequency = 0.0;
            self.curr_amplitude = 0;
            self.curr_duration = 0.0;
            return SoundPlay {
                tick: None,
                traces: played.traces,
            };
        };
        self.duration = 0.0;
        self.apply_continuous_tone(level);
        SoundPlay {
            tick: Some(SoundTick::Continuous(SoundToneTick {
                level,
                frequency: self.curr_frequency,
                amplitude: self.curr_amplitude,
            })),
            traces: played.traces,
        }
    }

    fn apply_continuous_tone(&mut self, level: f64) {
        self.curr_frequency = self.haptic.modulated_frequency_hz(level);
        self.curr_amplitude = self
            .haptic
            .modulated_sound_amplitude(level, AMPLITUDE_UNITY);
    }

    fn update_abs(&mut self, frame: &Telemetry, clock: &impl Clock) -> SoundPlay {
        let played = self.haptic.play_with_clock_traced(frame, clock);
        let Some(level) = play_level(played.value, ABS_PLAY_REF) else {
            self.curr_frequency = 0.0;
            self.curr_amplitude = 0;
            self.curr_duration = 0.0;
            self.pulse_hz = 0.0;
            self.pulse_depth = 0.0;
            self.pulse_duty = 0.0;
            return SoundPlay {
                tick: None,
                traces: played.traces,
            };
        };
        self.duration = 0.0;
        self.apply_continuous_tone(level);
        self.pulse_hz = ABS_PULSE_HZ;
        self.pulse_depth = ABS_PULSE_DEPTH;
        self.pulse_duty = ABS_PULSE_DUTY;
        SoundPlay {
            tick: Some(SoundTick::Abs(SoundAbsTick {
                level,
                frequency: self.curr_frequency,
                amplitude: self.curr_amplitude,
                pulse_hz: self.pulse_hz,
            })),
            traces: played.traces,
        }
    }

    fn update_suspension(&mut self, frame: &Telemetry, clock: &impl Clock) -> SoundPlay {
        if !chassis_is_rolling(frame) {
            self.suspension_held = false;
            self.stop_decay();
            return silent_sound();
        }
        let played = self.haptic.play_with_clock_traced(frame, clock);
        let Some(level) = suspension_level(played.value) else {
            self.suspension_held = false;
            return SoundPlay {
                tick: None,
                traces: played.traces,
            };
        };
        if self.suspension_held {
            return SoundPlay {
                tick: None,
                traces: played.traces,
            };
        }
        self.suspension_held = true;
        let frequency = self.band_hz(level);
        let amplitude = amplitude_from_level(level);
        self.begin_decay(frequency, amplitude, SUSPENSION_HIT_S);
        SoundPlay {
            tick: Some(SoundTick::Suspension(SoundToneTick {
                level,
                frequency,
                amplitude,
            })),
            traces: played.traces,
        }
    }

    fn render(&mut self) -> Vec<u8> {
        self.render_bytes(PCM_FRAMES * BYTES_PER_SAMPLE * CHANNELS, CHANNELS)
    }

    fn render_bytes(&mut self, nbytes: usize, channels: usize) -> Vec<u8> {
        if nbytes == 0 || channels == 0 {
            return vec![0u8; nbytes];
        }
        let bytes_per_frame = BYTES_PER_SAMPLE * channels;
        let frames = nbytes / bytes_per_frame;
        let mut bytes = vec![0u8; nbytes];
        let coeff = coeffs();
        let gear = self.effect == VibrationEffect::GearShift;
        for index in 0..frames {
            let fade = self.amplitude_scale(gear);
            let sample = self.sine_frame(fade, &coeff);
            let start = index * bytes_per_frame;
            for channel in 0..channels {
                let offset = start + channel * BYTES_PER_SAMPLE;
                let end = offset + BYTES_PER_SAMPLE;
                bytes[offset..end].copy_from_slice(&sample.to_le_bytes());
            }
            self.advance_decay(&coeff);
        }
        bytes
    }

    fn amplitude_scale(&self, gear: bool) -> f64 {
        if gear || self.duration > 0.0 {
            if self.curr_frequency <= 0.0 {
                return 0.0;
            }
            return gear_envelope(self.curr_duration, self.duration);
        }
        1.0
    }

    fn begin_decay(&mut self, frequency: f64, amplitude: u32, duration: f64) {
        self.duration = duration;
        self.curr_frequency = frequency;
        self.curr_amplitude = amplitude;
        self.curr_duration = 0.0;
        self.phase = 0.0;
        self.play_frequency = frequency;
        self.play_amplitude = f64::from(amplitude);
        self.play_gain = 1.0;
    }

    fn stop_decay(&mut self) {
        self.duration = 0.0;
        self.curr_duration = 0.0;
        self.curr_frequency = 0.0;
        self.curr_amplitude = 0;
        self.play_frequency = 0.0;
        self.play_amplitude = 0.0;
        self.play_gain = 0.0;
    }

    fn clear_wobble(&mut self) {
        self.pulse_hz = 0.0;
        self.pulse_depth = 0.0;
        self.pulse_duty = 0.0;
    }

    fn band_hz(&self, level: f64) -> f64 {
        band_frequency_hz(self.frequency, self.frequency_max, level)
    }

    fn advance_decay(&mut self, coeff: &Coeff) {
        if self.duration <= 0.0 || self.curr_frequency <= 0.0 {
            return;
        }
        self.curr_duration += 1.0 / coeff.rate;
        if self.curr_duration >= self.duration {
            self.curr_duration = 0.0;
            self.curr_frequency = 0.0;
            self.curr_amplitude = 0;
        }
    }

    fn sine_frame(&mut self, amplitude_scale: f64, coeff: &Coeff) -> i16 {
        let audible = self.curr_frequency > 0.0 && self.curr_amplitude > 0 && amplitude_scale > 0.0;
        let target = if audible { 1.0 } else { 0.0 };
        let gain_coeff = if audible { coeff.attack } else { coeff.release };
        self.play_gain += (target - self.play_gain) * gain_coeff;
        self.play_gain = clamp_unit(self.play_gain);
        self.smooth(audible, coeff);
        if self.play_gain <= SILENCE_GAIN {
            self.reset_lowpass();
            if !audible {
                self.play_frequency = 0.0;
                self.play_amplitude = 0.0;
            }
            return 0;
        }
        self.play_frequency = clamp_hz(self.play_frequency);
        if self.play_frequency <= 0.0 {
            self.reset_lowpass();
            return 0;
        }
        let mut drive =
            (self.play_amplitude / f64::from(AMPLITUDE_UNITY)) * amplitude_scale * self.play_gain;
        drive = drive.clamp(0.0, MAX_DRIVE);
        let mut sample = drive * self.harmonic_wave() * self.firing_envelope();
        sample = self.lowpass(sample, coeff.rate);
        let stepped = clamp_hz(apply_noise(self.play_frequency, self.noise));
        advance_cycle(&mut self.phase, stepped, coeff.rate);
        advance_cycle(&mut self.pulse_phase, self.pulse_hz, coeff.rate);
        clamp_i16(sample * I16_MAX)
    }

    fn smooth(&mut self, audible: bool, coeff: &Coeff) {
        if !audible {
            return;
        }
        if self.play_frequency <= 0.0 {
            self.play_frequency = self.curr_frequency;
        } else {
            self.play_frequency += (self.curr_frequency - self.play_frequency) * coeff.freq;
        }
        let target = f64::from(self.curr_amplitude);
        if self.play_amplitude <= 0.0 {
            self.play_amplitude = target;
        } else {
            self.play_amplitude += (target - self.play_amplitude) * coeff.amp;
        }
    }

    fn harmonic_wave(&self) -> f64 {
        let h2 = harmonic_gain(self.play_frequency, HARMONIC2, self.harmonic2_gain);
        let h3 = harmonic_gain(self.play_frequency, HARMONIC3, self.harmonic3_gain);
        let fund = (std::f64::consts::TAU * self.phase).sin();
        let second = h2 * (std::f64::consts::TAU * HARMONIC2 * self.phase).sin();
        let third = h3 * (std::f64::consts::TAU * HARMONIC3 * self.phase).sin();
        let norm = 1.0 + h2 + h3;
        if norm <= 0.0 {
            return 0.0;
        }
        (fund + second + third) / norm
    }

    fn firing_envelope(&self) -> f64 {
        if self.pulse_hz <= 0.0 || self.pulse_depth <= 0.0 {
            return 1.0;
        }
        let trough = (1.0 - self.pulse_depth).max(0.0);
        if self.pulse_duty <= 0.0 {
            let lift = 0.5 * ((std::f64::consts::TAU * self.pulse_phase).sin() + 1.0);
            return trough + (1.0 - trough) * lift;
        }
        let phase = self.pulse_phase - self.pulse_phase.floor();
        if phase < self.pulse_duty {
            return 1.0;
        }
        trough
    }

    fn lowpass(&mut self, sample: f64, rate: f64) -> f64 {
        let alpha = lowpass_alpha(OUTPUT_LP_HZ, rate);
        let first = lowpass_pole(sample, &mut self.lp1, alpha);
        lowpass_pole(first, &mut self.lp2, alpha)
    }

    fn reset_lowpass(&mut self) {
        self.lp1 = 0.0;
        self.lp2 = 0.0;
    }
}

fn coeffs() -> Coeff {
    Coeff {
        rate: SAMPLE_RATE,
        attack: 1.0 - (-1.0 / (SAMPLE_RATE * ATTACK_S)).exp(),
        release: 1.0 - (-1.0 / (SAMPLE_RATE * RELEASE_S)).exp(),
        freq: 1.0 - (-1.0 / (SAMPLE_RATE * FREQ_SMOOTH_S)).exp(),
        amp: 1.0 - (-1.0 / (SAMPLE_RATE * AMP_SMOOTH_S)).exp(),
    }
}

fn clamp_unit(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

fn suspension_level(play: f64) -> Option<f64> {
    play_level(play, SUSP_PLAY_REF).map(|level| level.powf(SUSP_GAMMA))
}

fn play_level(play: f64, play_ref: f64) -> Option<f64> {
    if play <= 0.0 || play_ref <= 0.0 {
        return None;
    }
    Some(clamp_unit(play / play_ref))
}

fn apply_noise(base: f64, noise: f64) -> f64 {
    if noise <= NOISE_OFF {
        return base;
    }
    offset_frequency(base, noise, noise_unit())
}

fn offset_frequency(base: f64, noise: f64, unit: f64) -> f64 {
    base + unit * noise
}

fn noise_unit() -> f64 {
    let draw = unsafe { libc::rand() };
    f64::from(draw) / f64::from(libc::RAND_MAX) * NOISE_BIPOLAR_SPAN - NOISE_BIPOLAR_OFFSET
}

fn clamp_hz(hz: f64) -> f64 {
    if hz <= 0.0 {
        return 0.0;
    }
    hz.min(TONE_MAX_HZ)
}

fn amplitude_from_level(level: f64) -> u32 {
    let scaled = f64::from(AMPLITUDE_UNITY) * clamp_unit(level);
    lrint_u32(scaled)
}

fn lrint_u32(value: f64) -> u32 {
    if value < 0.0 {
        return 0;
    }
    value.round_ties_even() as u32
}

fn engine_amp_frac(throttle: f64, rpm: u32, maxrpm: u32) -> f64 {
    let load = clamp_unit(throttle);
    let rpm_term = if maxrpm == 0 {
        0.0
    } else {
        clamp_unit(f64::from(rpm) / f64::from(maxrpm))
    };
    clamp_unit(ENGINE_IDLE_AMP + ENGINE_LOAD_WEIGHT * load + ENGINE_RPM_WEIGHT * rpm_term)
}

fn engine_firing_hz(rpm: u32) -> f64 {
    if rpm == 0 {
        return 0.0;
    }
    f64::from(rpm) * ENGINE_CYLINDERS / (SECONDS_PER_MINUTE * ENGINE_STROKE_CYCLES)
}

fn engine_rpm_frac(rpm: u32, idle: u32, maxrpm: u32) -> f64 {
    if rpm == 0 || maxrpm == 0 {
        return 0.0;
    }
    let idle = f64::from(idle);
    let maxr = f64::from(maxrpm);
    let rpm = f64::from(rpm);
    if idle <= 0.0 || idle >= maxr {
        return clamp_unit(rpm / maxr);
    }
    clamp_unit((rpm - idle) / (maxr - idle))
}

fn engine_band_min(configured: f64) -> f64 {
    if configured < TONE_MIN_HZ || configured >= TONE_MAX_HZ {
        return TONE_MIN_HZ;
    }
    configured
}

fn engine_band_max(configured: f64, band_min: f64) -> f64 {
    if configured <= band_min || configured > TONE_MAX_HZ {
        return TONE_MAX_HZ;
    }
    configured
}

fn engine_idle_hz(idle: u32, band_min: f64, band_max: f64) -> f64 {
    let hz = engine_firing_hz(idle);
    if hz < band_min || hz >= band_max {
        return band_min;
    }
    hz
}

fn engine_tone_hz(rpm: u32, idle: u32, maxrpm: u32, min_hz: f64, max_hz: f64) -> f64 {
    let band_min = engine_band_min(min_hz);
    let band_max = engine_band_max(max_hz, band_min);
    let idle_hz = engine_idle_hz(idle, band_min, band_max);
    let frac = engine_rpm_frac(rpm, idle, maxrpm);
    idle_hz + (band_max - idle_hz) * frac
}

fn engine_play_rpm(frame: &Telemetry) -> u32 {
    if frame.maxrpm() == 0 {
        return 0;
    }
    if frame.rpms() > 0 {
        if frame.idlerpm() > 0 && frame.rpms() < frame.idlerpm() {
            return frame.idlerpm();
        }
        return frame.rpms();
    }
    if frame.gear() == GEAR_NEUTRAL && frame.idlerpm() > 0 {
        return frame.idlerpm();
    }
    0
}

fn gear_envelope(elapsed: f64, duration: f64) -> f64 {
    if duration <= 0.0 {
        return 0.0;
    }
    let t = (elapsed / duration).clamp(0.0, 1.0);
    (-GEAR_DECAY_K * t).exp()
}

fn harmonic_gain(fundamental: f64, order: f64, requested: f64) -> f64 {
    if fundamental <= 0.0 || requested <= 0.0 || order <= 0.0 {
        return 0.0;
    }
    if fundamental * order > TONE_MAX_HZ {
        return 0.0;
    }
    requested
}

fn lowpass_alpha(cutoff: f64, rate: f64) -> f64 {
    if cutoff <= 0.0 || rate <= cutoff {
        return 1.0;
    }
    (1.0 - (-std::f64::consts::TAU * cutoff / rate).exp()).clamp(0.0, 1.0)
}

fn lowpass_pole(sample: f64, state: &mut f64, alpha: f64) -> f64 {
    *state += alpha * (sample - *state);
    *state
}

fn advance_cycle(phase: &mut f64, hz: f64, rate: f64) {
    if hz <= 0.0 || rate <= 0.0 {
        return;
    }
    *phase = wrap_cycle(*phase + hz / rate);
}

fn wrap_cycle(mut phase: f64) -> f64 {
    if !(0.0..1.0).contains(&phase) {
        phase -= phase.floor();
    }
    phase
}

fn clamp_i16(sample: f64) -> i16 {
    if sample > I16_MAX {
        return i16::MAX;
    }
    if sample < I16_MIN {
        return i16::MIN;
    }
    sample.round_ties_even() as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGINE_RPM: u32 = 3_000;
    const ENGINE_IDLE: u32 = 800;
    const ENGINE_MAX: u32 = 7_000;
    const ENGINE_THROTTLE: f64 = 1.0;
    const ENGINE_CHANNELS: u8 = 2;
    const RENDER_BYTES: usize = PCM_FRAMES * BYTES_PER_SAMPLE * CHANNELS;

    #[test]
    fn engine_update_renders_samples() {
        let mut voice = engine_voice();
        let silent = voice.render(RENDER_BYTES);
        assert!(silent.iter().all(|byte| *byte == 0));
        let frame = engine_frame();
        let step = voice.update(&frame, &VirtualClock::new()).expect("tick");
        let SoundTick::Engine(tick) = step else {
            panic!("engine tick");
        };
        assert_eq!(tick.rpm, ENGINE_RPM);
        assert_eq!(tick.firing_hz, engine_firing_hz(ENGINE_RPM));
        assert_eq!(tick.throttle, ENGINE_THROTTLE);
        assert!(tick.tone_hz > 0.0);
        assert!(tick.amplitude > 0);
        let played = voice.render(RENDER_BYTES);
        assert!(played.iter().any(|byte| *byte != 0));
    }

    #[test]
    fn engine_tick_is_silent_when_rpm_is_zero() {
        let mut voice = engine_voice();
        let frame = Telemetry::new();
        assert!(voice.update(&frame, &VirtualClock::new()).is_none());
    }

    #[test]
    fn gear_tick_logs_when_the_gear_changes() {
        const SECOND: u32 = 2;
        const THIRD: u32 = 3;
        let mut voice = effect_voice(VibrationEffect::GearShift);
        let mut frame = Telemetry::new();
        frame.set_gear(SECOND);
        let step = voice.update(&frame, &VirtualClock::new()).expect("tick");
        let SoundTick::Gear(tick) = step else {
            panic!("gear tick");
        };
        assert_eq!(tick.frequency, f64::from(HAPTIC_HZ));
        frame.set_gear(SECOND);
        assert!(voice.update(&frame, &VirtualClock::new()).is_none());
        frame.set_gear(THIRD);
        assert!(voice.update(&frame, &VirtualClock::new()).is_some());
    }

    #[test]
    fn gear_voice_reports_silence_only_after_its_release_finishes() {
        const FIRST_GEAR: u32 = 2;
        const TEST_SECONDS: usize = 2;
        let mut voice = effect_voice(VibrationEffect::GearShift);
        assert!(voice.is_silent());
        let mut frame = Telemetry::new();
        frame.set_gear(FIRST_GEAR);
        voice.update(&frame, &VirtualClock::new());
        assert!(!voice.is_silent());
        voice.render(SAMPLE_RATE as usize * TEST_SECONDS * BYTES_PER_SAMPLE * CHANNELS);
        assert!(voice.is_silent());
    }

    #[test]
    fn slip_tick_logs_a_continuous_tone() {
        assert_continuous_tick(VibrationEffect::TyreSlip, slip_frame());
    }

    #[test]
    fn lock_tick_logs_a_continuous_tone() {
        assert_continuous_tick(VibrationEffect::TyreLock, lock_frame());
    }

    #[test]
    fn continuous_frequency_modulation_uses_configured_band() {
        use crate::haptic::Modulation;
        let mut voice = modulated_voice(
            VibrationEffect::TyreSlip,
            Modulation::Frequency,
            HAPTIC_HZ,
            HAPTIC_HZ * 2,
            HAPTIC_AMP,
            HAPTIC_AMP,
        );
        let step = voice
            .update(
                &slip_frame(),
                &VirtualClock::from_monotonic_ns(CLOCK_TICK_NS),
            )
            .expect("tick");
        let SoundTick::Continuous(tick) = step else {
            panic!("continuous tick");
        };
        assert!(tick.frequency > f64::from(HAPTIC_HZ));
        assert!(tick.frequency <= f64::from(HAPTIC_HZ * 2));
    }

    #[test]
    fn continuous_amplify_modulation_scales_amplitude() {
        use crate::haptic::Modulation;
        const AMP_MIN: u32 = 50;
        const AMP_MAX: u32 = 100;
        let mut voice = modulated_voice(
            VibrationEffect::TyreSlip,
            Modulation::Amplify,
            HAPTIC_HZ,
            HAPTIC_HZ,
            AMP_MIN,
            AMP_MAX,
        );
        let step = voice
            .update(
                &slip_frame(),
                &VirtualClock::from_monotonic_ns(CLOCK_TICK_NS),
            )
            .expect("tick");
        let SoundTick::Continuous(tick) = step else {
            panic!("continuous tick");
        };
        assert!(tick.amplitude >= AMP_MIN);
        assert!(tick.amplitude <= AMP_MAX);
        assert_eq!(tick.frequency, f64::from(HAPTIC_HZ));
    }

    #[test]
    fn engine_amplify_modulation_scales_amplitude() {
        use crate::haptic::Modulation;
        const AMP_MIN: u32 = 40;
        const AMP_MAX: u32 = 100;
        const PARTIAL_THROTTLE: f64 = 0.5;
        let mut none = modulated_voice(
            VibrationEffect::EngineRpm,
            Modulation::None,
            HAPTIC_HZ,
            HAPTIC_HZ,
            AMP_MIN,
            AMP_MAX,
        );
        let mut amplify = modulated_voice(
            VibrationEffect::EngineRpm,
            Modulation::Amplify,
            HAPTIC_HZ,
            HAPTIC_HZ,
            AMP_MIN,
            AMP_MAX,
        );
        let mut frame = engine_frame();
        frame.set_gas(PARTIAL_THROTTLE);
        let SoundTick::Engine(base) = none
            .update(&frame, &VirtualClock::new())
            .expect("engine tick")
        else {
            panic!("engine tick");
        };
        let SoundTick::Engine(scaled) = amplify
            .update(&frame, &VirtualClock::new())
            .expect("engine tick")
        else {
            panic!("engine tick");
        };
        assert!(scaled.amplitude > base.amplitude);
        assert!(scaled.amplitude >= AMP_MIN);
        assert!(scaled.amplitude <= AMP_MAX);
    }

    fn modulated_voice(
        effect: VibrationEffect,
        modulation: crate::haptic::Modulation,
        frequency: u32,
        frequency_max: u32,
        amplitude: u32,
        amplitude_max: u32,
    ) -> ShakerVoice {
        ShakerVoice::new(
            HapticSettings {
                effect,
                tyre: TyreId::AllFour,
                modulation,
                frequency,
                frequency_max,
                amplitude,
                amplitude_max,
                threshold: HAPTIC_THRESHOLD,
                ..HapticSettings::default()
            },
            ENGINE_CHANNELS,
            NOISE_OFF,
        )
    }

    fn assert_continuous_tick(effect: VibrationEffect, frame: Telemetry) {
        let mut voice = effect_voice(effect);
        let step = voice
            .update(&frame, &VirtualClock::from_monotonic_ns(CLOCK_TICK_NS))
            .expect("tick");
        let SoundTick::Continuous(tick) = step else {
            panic!("continuous tick");
        };
        assert!(tick.level > 0.0);
        assert_eq!(tick.frequency, f64::from(HAPTIC_HZ));
        assert!(tick.amplitude > 0);
    }

    #[test]
    fn abs_tick_logs_the_pulse() {
        let mut voice = effect_voice(VibrationEffect::AbsBrakes);
        let first = abs_frame(ABS_LOCK);
        let _ = voice.update(&first, &VirtualClock::from_monotonic_ns(CLOCK_TICK_NS));
        let second = abs_frame(ABS_LOCK_MORE);
        let step = voice
            .update(&second, &VirtualClock::from_monotonic_ns(CLOCK_NEXT_NS))
            .expect("tick");
        let SoundTick::Abs(tick) = step else {
            panic!("abs tick");
        };
        assert!(tick.level > 0.0);
        assert_eq!(tick.frequency, f64::from(HAPTIC_HZ));
        assert_eq!(tick.pulse_hz, ABS_PULSE_HZ);
    }

    #[test]
    fn slip_wobbles_while_lock_stays_steady() {
        let mut slip = effect_voice(VibrationEffect::TyreSlip);
        slip.update(
            &slip_frame(),
            &VirtualClock::from_monotonic_ns(CLOCK_TICK_NS),
        )
        .expect("slip");
        assert_eq!(slip.tone.pulse_hz, SLIP_WOBBLE_HZ);
        assert_eq!(slip.tone.pulse_depth, SLIP_WOBBLE_DEPTH);
        assert_eq!(slip.tone.pulse_duty, SLIP_WOBBLE_DUTY);
        let mut lock = effect_voice(VibrationEffect::TyreLock);
        lock.update(
            &lock_frame(),
            &VirtualClock::from_monotonic_ns(CLOCK_TICK_NS),
        )
        .expect("lock");
        assert_eq!(lock.tone.pulse_hz, NOISE_OFF);
        assert_eq!(lock.tone.pulse_depth, NOISE_OFF);
        let high = WOBBLE_HIGH_PHASE;
        let low = WOBBLE_LOW_PHASE;
        let slip_ratio = window_ratio(&mut slip, high, low);
        let lock_ratio = window_ratio(&mut lock, high, low);
        assert!(slip_ratio > LOCK_WOBBLE_RATIO_MAX);
        assert!(lock_ratio < LOCK_WOBBLE_RATIO_MAX);
    }

    #[test]
    fn slip_wobble_clears_when_the_tyre_grips() {
        let mut slip = effect_voice(VibrationEffect::TyreSlip);
        slip.update(
            &slip_frame(),
            &VirtualClock::from_monotonic_ns(CLOCK_TICK_NS),
        )
        .expect("slip");
        assert!(slip
            .update(
                &Telemetry::new(),
                &VirtualClock::from_monotonic_ns(CLOCK_NEXT_NS)
            )
            .is_none());
        assert_eq!(slip.tone.pulse_hz, NOISE_OFF);
        assert_eq!(slip.tone.pulse_depth, NOISE_OFF);
    }

    #[test]
    fn suspension_hit_fades_after_the_spike() {
        let mut voice = effect_voice(VibrationEffect::Suspension);
        assert!(voice
            .update(
                &suspension_frame(SUSP_BASE),
                &VirtualClock::from_monotonic_ns(CLOCK_TICK_NS)
            )
            .is_none());
        voice
            .update(
                &suspension_frame(SUSP_SPIKE),
                &VirtualClock::from_monotonic_ns(CLOCK_NEXT_NS),
            )
            .expect("hit");
        assert_eq!(voice.tone.duration, SUSPENSION_HIT_S);
        let early = voice.render(RENDER_BYTES);
        assert!(early.iter().any(|byte| *byte != 0));
        let settle_s = SUSPENSION_HIT_S + RELEASE_S;
        let nbytes = (SAMPLE_RATE * settle_s) as usize * BYTES_PER_SAMPLE * CHANNELS;
        let _ = voice.render(nbytes);
        let tail = voice.render(RENDER_BYTES);
        assert!(tail.iter().all(|byte| *byte == 0));
    }

    #[test]
    fn suspension_does_not_retrigger_while_the_spike_holds() {
        const HELD_S: f64 = 0.04;
        let mut voice = effect_voice(VibrationEffect::Suspension);
        assert!(voice
            .update(
                &suspension_frame(SUSP_BASE),
                &VirtualClock::from_monotonic_ns(CLOCK_TICK_NS)
            )
            .is_none());
        voice
            .update(
                &suspension_frame(SUSP_SPIKE),
                &VirtualClock::from_monotonic_ns(CLOCK_NEXT_NS),
            )
            .expect("hit");
        voice.tone.curr_duration = HELD_S;
        let third_ns = CLOCK_NEXT_NS + CLOCK_TICK_NS;
        assert!(voice
            .update(
                &suspension_frame(SUSP_SPIKE),
                &VirtualClock::from_monotonic_ns(third_ns)
            )
            .is_none());
        assert_eq!(voice.tone.curr_duration, HELD_S);
        assert!(voice.tone.suspension_held);
    }

    #[test]
    fn suspension_tick_logs_after_a_spike() {
        let mut voice = effect_voice(VibrationEffect::Suspension);
        let first = suspension_frame(SUSP_BASE);
        assert!(voice
            .update(&first, &VirtualClock::from_monotonic_ns(CLOCK_TICK_NS))
            .is_none());
        let second = suspension_frame(SUSP_SPIKE);
        let step = voice
            .update(&second, &VirtualClock::from_monotonic_ns(CLOCK_NEXT_NS))
            .expect("tick");
        let SoundTick::Suspension(tick) = step else {
            panic!("suspension tick");
        };
        assert!(tick.level > 0.0);
        assert!(tick.frequency >= f64::from(HAPTIC_HZ));
        assert!(tick.amplitude > 0);
    }

    fn engine_voice() -> ShakerVoice {
        effect_voice(VibrationEffect::EngineRpm)
    }

    fn effect_voice(effect: VibrationEffect) -> ShakerVoice {
        ShakerVoice::new(capture_settings(effect), ENGINE_CHANNELS, NOISE_OFF)
    }

    fn engine_frame() -> Telemetry {
        let mut frame = Telemetry::new();
        frame.set_rpms(ENGINE_RPM);
        frame.set_idlerpm(ENGINE_IDLE);
        frame.set_maxrpm(ENGINE_MAX);
        frame.set_gas(ENGINE_THROTTLE);
        frame
    }

    fn slip_frame() -> Telemetry {
        moving_frame(SLIP_GAS, SLIP_BRAKE, SLIP_SPIN)
    }

    fn lock_frame() -> Telemetry {
        moving_frame(LOCK_GAS, LOCK_BRAKE, LOCK_SLIP)
    }

    fn abs_frame(lock: f64) -> Telemetry {
        moving_frame(ABS_GAS, ABS_BRAKE, lock)
    }

    fn suspension_frame(velocity: f64) -> Telemetry {
        let mut frame = moving_frame(LOCK_GAS, SLIP_BRAKE, STATIONARY_SLIP);
        frame.set_susp_velocity(WHEEL_FRONT_LEFT, velocity);
        frame
    }

    fn window_ratio(voice: &mut ShakerVoice, high_phase: f64, low_phase: f64) -> f64 {
        let period = (SAMPLE_RATE / SLIP_WOBBLE_HZ) as usize;
        let carrier = (SAMPLE_RATE / f64::from(HAPTIC_HZ)) as usize;
        let high_at = (high_phase * period as f64) as usize;
        let low_at = (low_phase * period as f64) as usize;
        let end = low_at + carrier;
        let bytes = voice.render(end * BYTES_PER_SAMPLE * CHANNELS);
        let high = slice_rms(&bytes, high_at, carrier);
        let low = slice_rms(&bytes, low_at, carrier);
        if low <= 0.0 {
            return 0.0;
        }
        high / low
    }

    fn slice_rms(bytes: &[u8], start_frame: usize, frames: usize) -> f64 {
        let frame_bytes = BYTES_PER_SAMPLE * CHANNELS;
        let start = start_frame * frame_bytes;
        let end = (start_frame + frames) * frame_bytes;
        if end > bytes.len() {
            return 0.0;
        }
        let mut energy = 0.0;
        let mut count = 0.0;
        let (samples, _) = bytes[start..end].as_chunks::<BYTES_PER_SAMPLE>();
        for sample in samples {
            let value = f64::from(i16::from_le_bytes(*sample));
            energy += value * value;
            count += 1.0;
        }
        if count <= 0.0 {
            return 0.0;
        }
        (energy / count).sqrt()
    }

    fn moving_frame(gas: f64, brake: f64, slip: f64) -> Telemetry {
        let mut frame = Telemetry::new();
        frame.set_velocity(MOVING_SPEED);
        frame.set_y_velocity(MOVING_Y);
        frame.set_gas(gas);
        frame.set_brake(brake);
        frame.set_tyre_slip(WHEEL_FRONT_LEFT, slip);
        frame
    }

    const WOBBLE_HIGH_PHASE: f64 = 0.25;
    const WOBBLE_LOW_PHASE: f64 = 0.75;
    const LOCK_WOBBLE_RATIO_MAX: f64 = 1.25;
    const CLOCK_TICK_NS: u64 = 16_000_000;
    const CLOCK_NEXT_NS: u64 = CLOCK_TICK_NS + CLOCK_TICK_NS;
    const MOVING_SPEED: u32 = 80;
    const MOVING_Y: f64 = 1.0;
    const SLIP_GAS: f64 = 0.2;
    const SLIP_BRAKE: f64 = 0.0;
    const SLIP_SPIN: f64 = -0.4;
    const LOCK_GAS: f64 = 0.0;
    const LOCK_BRAKE: f64 = 0.2;
    const LOCK_SLIP: f64 = 0.4;
    const ABS_GAS: f64 = 0.0;
    const ABS_BRAKE: f64 = 0.2;
    const ABS_LOCK: f64 = 0.4;
    const ABS_LOCK_MORE: f64 = 0.8;
    const STATIONARY_SLIP: f64 = 0.0;
    const SUSP_BASE: f64 = 0.2;
    const SUSP_SPIKE: f64 = 5.0;
    const WHEEL_FRONT_LEFT: usize = 0;

    #[test]
    fn noise_offsets_frequency_the_way_c_does() {
        const BASE_HZ: f64 = 40.0;
        const NOISE_HZ: f64 = 10.0;
        const UNIT_HIGH: f64 = 1.0;
        const UNIT_LOW: f64 = -1.0;
        assert_eq!(apply_noise(BASE_HZ, NOISE_OFF), BASE_HZ);
        assert_eq!(
            offset_frequency(BASE_HZ, NOISE_HZ, UNIT_HIGH),
            BASE_HZ + NOISE_HZ
        );
        assert_eq!(
            offset_frequency(BASE_HZ, NOISE_HZ, UNIT_LOW),
            BASE_HZ - NOISE_HZ
        );
    }
}
